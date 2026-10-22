use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use zeroize::Zeroizing;

use super::{SERVICE, SecretKind, SecretStore, SecretString, account};
use crate::error::{AppError, AppResult};

const CLI_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_OUTPUT: u64 = 8 * 1024 * 1024;

pub struct BitwardenStore {
    executable: RwLock<PathBuf>,
    session: RwLock<Option<SecretString>>,
    operation: Mutex<()>,
}

impl Default for BitwardenStore {
    fn default() -> Self {
        Self::new(PathBuf::from("/opt/homebrew/bin/bw"))
    }
}

#[derive(Deserialize)]
struct Folder {
    id: String,
    name: String,
}

#[derive(Deserialize, Serialize)]
struct Login {
    #[serde(serialize_with = "serialize_password")]
    password: Option<SecretString>,
    #[serde(flatten)]
    fields: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize, Serialize)]
struct Item {
    id: String,
    name: String,
    #[serde(rename = "folderId")]
    folder_id: Option<String>,
    login: Option<Login>,
    #[serde(default, rename = "deletedDate")]
    deleted_date: Option<String>,
    #[serde(flatten)]
    fields: serde_json::Map<String, serde_json::Value>,
}

fn serialize_password<Serializer: serde::Serializer>(
    value: &Option<SecretString>,
    serializer: Serializer,
) -> Result<Serializer::Ok, Serializer::Error> {
    match value {
        Some(password) => serializer.serialize_some(password.expose()),
        None => serializer.serialize_none(),
    }
}

#[derive(Serialize)]
struct SavedLogin<'a> {
    username: Option<&'a str>,
    password: &'a str,
    uris: Vec<&'a str>,
}

#[derive(Serialize)]
struct SavedItem<'a> {
    #[serde(rename = "folderId")]
    folder_id: &'a str,
    name: &'a str,
    r#type: u8,
    login: SavedLogin<'a>,
}

fn failure() -> AppError {
    AppError::Secret("Bitwarden CLI operation failed. Check the CLI login and vault access.".into())
}

fn json<T: DeserializeOwned>(output: &str) -> AppResult<T> {
    serde_json::from_str(output).map_err(|_| failure())
}

fn encoded(value: &impl Serialize) -> AppResult<Zeroizing<Vec<u8>>> {
    let raw = Zeroizing::new(serde_json::to_vec(value).map_err(|_| failure())?);
    Ok(Zeroizing::new(STANDARD.encode(raw.as_slice()).into_bytes()))
}

impl BitwardenStore {
    pub const UNLOCK_SCRIPT: &'static str = "on run argv\ntext returned of (display dialog (item 1 of argv) with title \"ServerHub - Bitwarden\" default answer \"\" with hidden answer buttons {item 2 of argv, item 3 of argv} default button 2 cancel button 1)\nend run";

    pub fn new(executable: PathBuf) -> Self {
        Self {
            executable: RwLock::new(executable),
            session: RwLock::new(None),
            operation: Mutex::new(()),
        }
    }

    pub fn configure(&self, executable: &Path) {
        let _guard = self.operation.lock();
        if *self.executable.read() != executable {
            *self.executable.write() = executable.to_path_buf();
            *self.session.write() = None;
        }
    }

    pub fn lock(&self) {
        let _guard = self.operation.lock();
        *self.session.write() = None;
    }

    pub fn unlock(&self, password: &SecretString) -> AppResult<()> {
        let _guard = self.operation.lock();
        *self.session.write() = None;
        let output = self.run(
            &["unlock", "--raw", "--passwordenv", "SERVERHUB_BW_PASSWORD"],
            None,
            Some(password),
            None,
        )?;
        let token = output.trim();
        if token.is_empty() || token.len() > 8192 || token.chars().any(char::is_whitespace) {
            return Err(failure());
        }
        let session = SecretString::new(token.to_string());
        self.run(&["sync"], Some(&session), None, None)?;
        *self.session.write() = Some(session);
        Ok(())
    }

    fn session(&self) -> AppResult<SecretString> {
        self.session.read().clone().ok_or(AppError::VaultLocked)
    }

    fn run(
        &self,
        args: &[&str],
        session: Option<&SecretString>,
        password: Option<&SecretString>,
        input: Option<Zeroizing<Vec<u8>>>,
    ) -> AppResult<Zeroizing<String>> {
        let mut command = Command::new(&*self.executable.read());
        command
            .args(args)
            .arg("--nointeraction")
            .env(
                "PATH",
                "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
            )
            .env_remove("BW_SESSION")
            .env_remove("SERVERHUB_BW_PASSWORD")
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(session) = session {
            command.env("BW_SESSION", session.expose());
        }
        if let Some(password) = password {
            command.env("SERVERHUB_BW_PASSWORD", password.expose());
        }
        let mut child = command.spawn().map_err(|_| AppError::InvalidInput(
            "Bitwarden CLI could not be started. Install bw and select its absolute path in Settings.".into()
        ))?;
        if let Some(input) = input {
            let mut stdin = child.stdin.take().ok_or_else(failure)?;
            std::thread::spawn(move || {
                let _ = stdin.write_all(&input);
            });
        }
        let stdout = child.stdout.take().ok_or_else(failure)?;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let mut output = Zeroizing::new(Vec::new());
            let result = stdout
                .take(MAX_OUTPUT + 1)
                .read_to_end(&mut output)
                .map(|_| output);
            let _ = sender.send(result);
        });
        let deadline = Instant::now() + CLI_TIMEOUT;
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => return Err(failure()),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(AppError::Timeout);
                }
            }
        }
        let output = receiver
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| AppError::Timeout)?
            .map_err(|_| failure())?;
        if output.len() as u64 > MAX_OUTPUT {
            return Err(failure());
        }
        Ok(Zeroizing::new(
            std::str::from_utf8(&output)
                .map_err(|_| failure())?
                .to_string(),
        ))
    }

    fn folder(&self, session: &SecretString, create: bool) -> AppResult<Option<Folder>> {
        let folders: Vec<Folder> = json(&self.run(
            &["list", "folders", "--search", SERVICE],
            Some(session),
            None,
            None,
        )?)?;
        let mut matching = folders.into_iter().filter(|folder| folder.name == SERVICE);
        let folder = matching.next();
        if matching.next().is_some() {
            return Err(failure());
        }
        if folder.is_none() && create {
            let input = encoded(&serde_json::json!({"name": SERVICE}))?;
            return json(&self.run(&["create", "folder"], Some(session), None, Some(input))?)
                .map(Some);
        }
        Ok(folder)
    }

    fn item(&self, session: &SecretString, folder: &Folder, name: &str) -> AppResult<Option<Item>> {
        if folder.id.is_empty() || folder.id.starts_with('-') {
            return Err(failure());
        }
        let items: Vec<Item> = json(&self.run(
            &["list", "items", "--folderid", &folder.id, "--search", name],
            Some(session),
            None,
            None,
        )?)?;
        let mut matching = items.into_iter().filter(|item| {
            item.name == name
                && item.folder_id.as_deref() == Some(&folder.id)
                && item.deleted_date.is_none()
        });
        let item = matching.next();
        if matching.next().is_some() {
            return Err(failure());
        }
        if item
            .as_ref()
            .is_some_and(|item| item.id.is_empty() || item.id.starts_with('-'))
        {
            return Err(failure());
        }
        Ok(item)
    }
}

impl SecretStore for BitwardenStore {
    fn name(&self) -> &'static str {
        "bitwarden"
    }

    fn get(&self, server_id: &str, kind: SecretKind) -> AppResult<Option<SecretString>> {
        let _guard = self.operation.lock();
        let session = self.session()?;
        self.run(&["sync"], Some(&session), None, None)?;
        let Some(folder) = self.folder(&session, false)? else {
            return Ok(None);
        };
        Ok(self
            .item(&session, &folder, &account(server_id, kind))?
            .and_then(|item| item.login)
            .and_then(|login| login.password))
    }

    fn set(&self, server_id: &str, kind: SecretKind, value: &SecretString) -> AppResult<()> {
        let _guard = self.operation.lock();
        let session = self.session()?;
        self.run(&["sync"], Some(&session), None, None)?;
        let folder = self.folder(&session, true)?.ok_or_else(failure)?;
        let name = account(server_id, kind);
        let existing = self.item(&session, &folder, &name)?;
        match existing {
            Some(mut item) => {
                item.login.as_mut().ok_or_else(failure)?.password = Some(value.clone());
                let input = encoded(&item)?;
                self.run(
                    &["edit", "item", &item.id],
                    Some(&session),
                    None,
                    Some(input),
                )?;
            }
            None => {
                let input = encoded(&SavedItem {
                    folder_id: &folder.id,
                    name: &name,
                    r#type: 1,
                    login: SavedLogin {
                        username: None,
                        password: value.expose(),
                        uris: vec![],
                    },
                })?;
                self.run(&["create", "item"], Some(&session), None, Some(input))?;
            }
        }
        Ok(())
    }

    fn delete(&self, server_id: &str, kind: SecretKind) -> AppResult<()> {
        let _guard = self.operation.lock();
        let session = self.session()?;
        self.run(&["sync"], Some(&session), None, None)?;
        let Some(folder) = self.folder(&session, false)? else {
            return Ok(());
        };
        if let Some(item) = self.item(&session, &folder, &account(server_id, kind))? {
            self.run(&["delete", "item", &item.id], Some(&session), None, None)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn fake_store() -> (tempfile::TempDir, BitwardenStore) {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("fake bw");
        std::fs::write(&executable, include_str!("../../tests/fixtures/fake_bw.sh")).unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let store = BitwardenStore::new(executable);
        (directory, store)
    }

    #[test]
    fn a_locked_vault_never_reads_cli_credentials() {
        let store = BitwardenStore::default();
        let error = store.get("test-server", SecretKind::Password).unwrap_err();
        assert_eq!(crate::error::UserError::from(&error).kind, "vault_locked");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn native_unlock_dialog_script_compiles_without_displaying_it() {
        let directory = tempfile::tempdir().unwrap();
        let result = Command::new("/usr/bin/osacompile")
            .args(["-e", BitwardenStore::UNLOCK_SCRIPT, "-o"])
            .arg(directory.path().join("unlock.scpt"))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    #[test]
    #[cfg(unix)]
    fn cli_secrets_use_environment_and_stdin_never_arguments() {
        let (directory, store) = fake_store();
        store
            .unlock(&SecretString::new("FAKE-MASTER".into()))
            .unwrap();
        assert_eq!(
            store
                .get("test-server", SecretKind::Password)
                .unwrap()
                .unwrap()
                .expose(),
            "FAKE-SSH"
        );
        store
            .set(
                "test-server",
                SecretKind::Password,
                &SecretString::new("FAKE-SSH-NEW".into()),
            )
            .unwrap();
        let input = std::fs::read(directory.path().join("input")).unwrap();
        let payload: serde_json::Value =
            serde_json::from_slice(&STANDARD.decode(input).unwrap()).unwrap();
        assert_eq!(payload["login"]["password"], "FAKE-SSH-NEW");
        assert_eq!(payload["name"], "test-server");
        assert_eq!(payload["folderId"], "folder-id");
        assert_eq!(payload["notes"], "preserve this note");
        assert_eq!(payload["login"]["username"], "keep-user");
        store.delete("test-server", SecretKind::Password).unwrap();
        let commands = std::fs::read_to_string(directory.path().join("commands")).unwrap();
        assert!(commands.contains("edit item item-id"));
        assert!(commands.contains("delete item item-id"));
        assert!(!commands.contains("FAKE-"));
        store.lock();
        assert!(matches!(
            store.get("test-server", SecretKind::Password),
            Err(AppError::VaultLocked)
        ));
    }

    #[test]
    #[cfg(unix)]
    fn exact_accounts_missing_items_and_duplicate_items_are_safe() {
        let (directory, store) = fake_store();
        store
            .unlock(&SecretString::new("FAKE-MASTER".into()))
            .unwrap();
        assert!(store.get("test", SecretKind::Password).unwrap().is_none());
        assert!(
            store
                .get("test-server", SecretKind::Passphrase)
                .unwrap()
                .is_none()
        );
        store
            .set(
                "new-server",
                SecretKind::Password,
                &SecretString::new("FAKE-SSH-NEW".into()),
            )
            .unwrap();
        let commands = std::fs::read_to_string(directory.path().join("commands")).unwrap();
        assert!(commands.contains("create item"));
        std::fs::write(directory.path().join("items.json"), r#"[{"id":"one","name":"test-server","folderId":"folder-id","login":{"password":"FAKE-SSH"}},{"id":"two","name":"test-server","folderId":"folder-id","login":{"password":"FAKE-SSH"}}]"#).unwrap();
        assert!(store.get("test-server", SecretKind::Password).is_err());
        store.configure(&directory.path().join("other-bw"));
        assert!(matches!(
            store.get("test-server", SecretKind::Password),
            Err(AppError::VaultLocked)
        ));
    }
}
