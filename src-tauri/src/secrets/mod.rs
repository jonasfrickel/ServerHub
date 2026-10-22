//! Secret storage abstraction.
//!
//! Secrets (SSH passwords, key passphrases) are only ever held in
//! [`SecretString`] (zeroized on drop, redacted in Debug/Display) and persisted
//! through a [`SecretStore`]. They never reach config files, logs, SQLite or the
//! frontend.

mod bitwarden;
mod device_auth;
#[cfg(target_os = "macos")]
mod keychain;
mod memory;

pub use bitwarden::BitwardenStore;
pub use device_auth::DeviceAuth;
#[cfg(target_os = "macos")]
pub use keychain::KeychainStore;
pub use memory::MemoryStore;

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use zeroize::Zeroizing;

use crate::error::AppResult;

pub const SERVICE: &str = "ServerHub";

/// A secret string that is wiped from memory on drop and never printed.
#[derive(Clone, Default)]
pub struct SecretString(Zeroizing<String>);

impl SecretString {
    pub fn new(s: String) -> Self {
        Self(Zeroizing::new(s))
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString(***)")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

impl<'de> Deserialize<'de> for SecretString {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d).map(SecretString::new)
    }
}

/// Which secret of a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SecretKind {
    Password,
    Passphrase,
}

/// Keychain account name: `<server_id>` for the password (as required),
/// `<server_id>:passphrase` for a key passphrase.
pub fn account(server_id: &str, kind: SecretKind) -> String {
    match kind {
        SecretKind::Password => server_id.to_string(),
        SecretKind::Passphrase => format!("{server_id}:passphrase"),
    }
}

pub trait SecretStore: Send + Sync {
    fn name(&self) -> &'static str;
    fn get(&self, server_id: &str, kind: SecretKind) -> AppResult<Option<SecretString>>;
    fn set(&self, server_id: &str, kind: SecretKind, value: &SecretString) -> AppResult<()>;
    fn delete(&self, server_id: &str, kind: SecretKind) -> AppResult<()>;
    fn has(&self, server_id: &str, kind: SecretKind) -> AppResult<bool> {
        Ok(self.get(server_id, kind)?.is_some())
    }
}

/// Default secret store for the current platform.
pub fn platform_default() -> AppResult<Box<dyn SecretStore>> {
    // An isolated development profile must never access the real login Keychain.
    // Its credentials are ephemeral; production builds ignore this override.
    if cfg!(debug_assertions) && std::env::var_os("SERVERHUB_HOME").is_some() {
        tracing::info!("isolated development profile: ephemeral in-memory secret store");
        return Ok(Box::new(MemoryStore::default()));
    }
    #[cfg(target_os = "macos")]
    {
        // Fail closed: silently falling back to memory would make a user think
        // a password was saved securely when it was not.
        Ok(Box::new(KeychainStore::new()?))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(Box::new(MemoryStore::default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_string_never_prints() {
        let s = SecretString::new("hunter2".into());
        assert_eq!(format!("{s}"), "***");
        assert_eq!(format!("{s:?}"), "SecretString(***)");
        assert_eq!(s.expose(), "hunter2");
    }

    #[test]
    fn account_names() {
        assert_eq!(account("pi", SecretKind::Password), "pi");
        assert_eq!(account("pi", SecretKind::Passphrase), "pi:passphrase");
    }
}
