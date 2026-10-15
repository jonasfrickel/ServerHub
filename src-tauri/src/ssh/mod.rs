//! SSH: connection pool, auth, host keys, PTY, SFTP, ssh-config import.

pub mod auth;
pub mod client;
pub mod connection;
pub mod host_keys;
pub mod pool;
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
            let passphrase = lookup(SecretKind::Passphrase)?;
            let key = load_private_key(&path, passphrase.as_ref())?;
            Ok(Box::new(KeyAuth::new(key)))
        }
    }
}
