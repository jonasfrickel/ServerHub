use std::io::Write;
use std::path::Path;

use base64::{Engine, engine::general_purpose::STANDARD};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::storage::config::{self, Config, Settings};

const SHARED_NAME: &str = "serverhub-config.yaml";
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

#[derive(Default)]
pub struct ConfigSync {
    operation: Mutex<()>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SyncStatus {
    Uploaded,
    Unchanged,
    Review,
    Conflict,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ConfigSyncResult {
    pub status: SyncStatus,
    pub path: String,
}

#[derive(Serialize, Deserialize)]
struct Baseline {
    folder: String,
    hash: String,
}

fn portable(config: &Config) -> Config {
    let mut config = config.clone();
    let defaults = Settings::default();
    config.settings.config_sync_dir = None;
    config.settings.secret_provider = defaults.secret_provider;
    config.settings.bitwarden_cli = defaults.bitwarden_cli;
    config.settings.require_device_auth = false;
    config
}

fn hash(config: &Config) -> AppResult<String> {
    Ok(STANDARD.encode(Sha256::digest(
        config::to_yaml(&portable(config))?.as_bytes(),
    )))
}

fn atomic_write(path: &Path, contents: &[u8], replace: bool) -> AppResult<()> {
    let temporary = path.with_file_name(format!(".serverhub-sync-{}.tmp", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| {
        let mut output = options.open(&temporary)?;
        output.write_all(contents)?;
        output.sync_all()?;
        if replace {
            std::fs::rename(&temporary, path)?;
        } else {
            std::fs::hard_link(&temporary, path)?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&temporary);
    result
}

impl ConfigSync {
    pub fn synchronize(&self, config: &Config, data_dir: &Path) -> AppResult<ConfigSyncResult> {
        let _guard = self.operation.lock();
        let folder =
            config.settings.config_sync_dir.as_deref().ok_or_else(|| {
                AppError::InvalidInput("Choose a shared config folder first.".into())
            })?;
        let directory = Path::new(folder);
        if !directory.is_absolute() || !directory.is_dir() {
            return Err(AppError::InvalidInput(
                "Choose an existing shared folder.".into(),
            ));
        }
        let shared_path = directory.join(SHARED_NAME);
        let local_hash = hash(config)?;
        let baseline_path = data_dir.join("config-sync-state.json");
        let baseline: Option<Baseline> = match std::fs::read(&baseline_path) {
            Ok(contents) => Some(
                serde_json::from_slice(&contents)
                    .map_err(|_| AppError::ConfigIo("Invalid local sync state.".into()))?,
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let baseline = baseline.filter(|baseline| baseline.folder == folder);
        let remote_hash = match std::fs::symlink_metadata(&shared_path) {
            Ok(metadata) => {
                if !metadata.is_file()
                    || metadata.file_type().is_symlink()
                    || metadata.len() > MAX_CONFIG_BYTES
                {
                    return Err(AppError::InvalidInput(
                        "The shared config must be a regular YAML file smaller than 1 MiB.".into(),
                    ));
                }
                Some(hash(&config::parse(&std::fs::read_to_string(
                    &shared_path,
                )?)?)?)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let status = match remote_hash.as_deref() {
            Some(remote) if remote == local_hash => SyncStatus::Unchanged,
            Some(remote) => match baseline.as_ref() {
                Some(baseline) if baseline.hash == remote => SyncStatus::Uploaded,
                Some(baseline) if baseline.hash != local_hash => SyncStatus::Conflict,
                _ => SyncStatus::Review,
            },
            None if baseline.is_some() => SyncStatus::Conflict,
            None => SyncStatus::Uploaded,
        };
        if status == SyncStatus::Uploaded {
            let content = config::to_yaml(&portable(config))?;
            atomic_write(&shared_path, content.as_bytes(), remote_hash.is_some())?;
        }
        if matches!(status, SyncStatus::Uploaded | SyncStatus::Unchanged) {
            std::fs::create_dir_all(data_dir)?;
            let state = serde_json::to_vec(&Baseline {
                folder: folder.into(),
                hash: local_hash,
            })
            .map_err(|_| AppError::ConfigIo("Cannot serialize sync state.".into()))?;
            atomic_write(&baseline_path, &state, true)?;
        }
        Ok(ConfigSyncResult {
            status,
            path: shared_path.display().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opt_in_export_and_conflicts_never_overwrite_unreviewed_changes() {
        let root = tempfile::tempdir().unwrap();
        let shared = root.path().join("shared");
        let data = root.path().join("data");
        std::fs::create_dir(&shared).unwrap();
        let sync = ConfigSync::default();
        let mut local = Config::default();
        assert!(sync.synchronize(&local, &data).is_err());
        assert!(!shared.join(SHARED_NAME).exists());
        local.settings.config_sync_dir = Some(shared.display().to_string());
        local.settings.bitwarden_cli = "/private/this-mac/bw".into();
        local.settings.require_device_auth = true;
        assert_eq!(
            sync.synchronize(&local, &data).unwrap().status,
            SyncStatus::Uploaded
        );
        let exported = std::fs::read_to_string(shared.join(SHARED_NAME)).unwrap();
        assert!(!exported.contains("/private/this-mac"));
        assert!(!exported.contains(shared.to_str().unwrap()));
        assert!(!exported.contains("BW_SESSION"));
        assert_eq!(
            sync.synchronize(&local, &data).unwrap().status,
            SyncStatus::Unchanged
        );
        local.settings.language = config::Language::De;
        assert_eq!(
            sync.synchronize(&local, &data).unwrap().status,
            SyncStatus::Uploaded
        );
        let mut remote = portable(&local);
        remote.settings.poll_interval_s = 30;
        config::save(&shared.join(SHARED_NAME), &remote).unwrap();
        assert_eq!(
            sync.synchronize(&local, &data).unwrap().status,
            SyncStatus::Review
        );
        local.settings.history_retention_h = 48;
        assert_eq!(
            sync.synchronize(&local, &data).unwrap().status,
            SyncStatus::Conflict
        );
        assert_eq!(
            config::parse(&std::fs::read_to_string(shared.join(SHARED_NAME)).unwrap()).unwrap(),
            remote
        );
        let mut imported = config::apply_import(&local, &remote, config::ImportMode::Replace);
        imported.settings.config_sync_dir = local.settings.config_sync_dir.clone();
        assert_eq!(
            sync.synchronize(&imported, &data).unwrap().status,
            SyncStatus::Unchanged
        );
    }

    #[test]
    fn a_new_mac_must_review_existing_shared_configuration() {
        let root = tempfile::tempdir().unwrap();
        let mut local = Config::default();
        local.settings.config_sync_dir = Some(root.path().display().to_string());
        let mut remote = Config::default();
        remote.settings.language = config::Language::De;
        config::save(&root.path().join(SHARED_NAME), &remote).unwrap();
        let result = ConfigSync::default()
            .synchronize(&local, &root.path().join("data"))
            .unwrap();
        assert_eq!(result.status, SyncStatus::Review);
        assert_eq!(
            config::parse(&std::fs::read_to_string(&result.path).unwrap()).unwrap(),
            remote
        );
    }

    #[test]
    #[cfg(unix)]
    fn shared_symlinks_are_never_followed() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("unrelated.yaml");
        std::fs::write(&target, "keep this").unwrap();
        std::os::unix::fs::symlink(&target, root.path().join(SHARED_NAME)).unwrap();
        let mut config = Config::default();
        config.settings.config_sync_dir = Some(root.path().display().to_string());
        assert!(
            ConfigSync::default()
                .synchronize(&config, &root.path().join("data"))
                .is_err()
        );
        assert_eq!(std::fs::read_to_string(target).unwrap(), "keep this");
    }
}
