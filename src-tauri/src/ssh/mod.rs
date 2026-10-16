//! SSH: connection pool, auth, host keys, PTY, SFTP, ssh-config import.

pub mod auth;
pub mod client;
pub mod connection;
pub mod host_keys;
pub mod pool;
pub mod pty;
pub mod sftp;
pub mod ssh_config;
pub mod watcher;

use auth::{AuthMethod, KeyAuth, PasswordAuth, load_private_key, resolve_key_path};

use crate::error::{AppError, AppResult};
use crate::secrets::{SecretKind, SecretString};
use crate::storage::config::{AuthKind, ServerConfig};

/// Build the auth method for a server. `lookup` returns stored secrets
/// (session cache first, then Keychain).
pub fn build_auth(
    server: &ServerConfig,
    lookup: impl Fn(SecretKind) -> AppResult<Option<SecretString>>,
) -> AppResult<Box<dyn AuthMethod>> {
    match server.auth {
        AuthKind::Password => {
            let password = lookup(SecretKind::Password)?.ok_or(AppError::PasswordRequired)?;
            Ok(Box::new(PasswordAuth { password }))
        }
        AuthKind::Key => {
            let path = server
                .key_path
                .as_deref()
                .ok_or_else(|| AppError::InvalidInput("No key path configured.".into()))?;
            let path = resolve_key_path(path);
            let key = match load_private_key(&path, None) {
                Ok(key) => key,
                Err(AppError::PassphraseRequired) => {
                    let passphrase = lookup(SecretKind::Passphrase)?;
                    let Some(passphrase) = passphrase else {
                        return Err(AppError::PassphraseRequired);
                    };
                    load_private_key(&path, Some(&passphrase))?
                }
                Err(e) => return Err(e),
            };
            Ok(Box::new(KeyAuth::new(key)))
        }
    }
}

/// `ssh` argv for launching an external terminal. All parts were validated by
/// the config validator (no leading `-`, no quotes/control chars). Passwords
/// are never passed.
pub fn external_ssh_argv(
    server: &ServerConfig,
    target: &connection::Target,
) -> AppResult<Vec<String>> {
    use crate::storage::config::{is_safe_path, is_valid_host, is_valid_user};
    if !is_valid_user(&target.user) || !is_valid_host(&target.host) {
        return Err(AppError::InvalidInput("invalid user or host".into()));
    }
    let mut argv = vec!["ssh".to_string()];
    if target.port != 22 {
        argv.push("-p".into());
        argv.push(target.port.to_string());
    }
    if server.auth == AuthKind::Key
        && let Some(k) = server.key_path.as_deref()
    {
        if !is_safe_path(k) {
            return Err(AppError::InvalidInput("invalid key path".into()));
        }
        argv.push("-i".into());
        argv.push(resolve_key_path(k).display().to_string());
    }
    argv.push(format!("{}@{}", target.user, target.host));
    Ok(argv)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_argv() {
        let cfg =
            crate::storage::config::parse(include_str!("../../../config.example.yaml")).unwrap();
        let pi = &cfg.servers[0];
        let t = connection::Target {
            host: "192.168.56.10".into(),
            port: 22,
            user: "jo".into(),
        };
        let argv = external_ssh_argv(pi, &t).unwrap();
        assert_eq!(argv[0], "ssh");
        assert_eq!(argv[1], "-i");
        assert!(argv[2].ends_with("/.ssh/id_ed25519"));
        assert_eq!(argv[3], "jo@192.168.56.10");

        let mut pw = pi.clone();
        pw.auth = AuthKind::Password;
        let t2 = connection::Target {
            port: 2222,
            ..t.clone()
        };
        assert_eq!(
            external_ssh_argv(&pw, &t2).unwrap(),
            vec!["ssh", "-p", "2222", "jo@192.168.56.10"]
        );

        let evil = connection::Target {
            host: "-oProxyCommand=x".into(),
            ..t
        };
        assert!(external_ssh_argv(pi, &evil).is_err());
    }
}
