use std::sync::Arc;

use keyring_core::{CredentialStore, Error as KeyringError};

use super::{SERVICE, SecretKind, SecretStore, SecretString, account};
use crate::error::{AppError, AppResult};

/// macOS login Keychain, service `ServerHub`, account = server id
/// (or `<id>:passphrase`).
pub struct KeychainStore {
    store: Arc<CredentialStore>,
}

impl KeychainStore {
    pub fn new() -> AppResult<Self> {
        let store = apple_native_keyring_store::keychain::Store::new()
            .map_err(|e| AppError::Secret(e.to_string()))?;
        Ok(Self { store })
    }

    fn entry(&self, server_id: &str, kind: SecretKind) -> AppResult<keyring_core::Entry> {
        self.store
            .build(SERVICE, &account(server_id, kind), None)
            .map_err(map_err)
    }
}

fn map_err(e: KeyringError) -> AppError {
    // The error text can contain the account name but never the secret.
    AppError::Secret(e.to_string())
}

impl SecretStore for KeychainStore {
    fn name(&self) -> &'static str {
        "keychain"
    }

    fn get(&self, server_id: &str, kind: SecretKind) -> AppResult<Option<SecretString>> {
        match self.entry(server_id, kind)?.get_password() {
            Ok(pw) => Ok(Some(SecretString::new(pw))),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(e) => Err(map_err(e)),
        }
    }

    fn set(&self, server_id: &str, kind: SecretKind, value: &SecretString) -> AppResult<()> {
        self.entry(server_id, kind)?
            .set_password(value.expose())
            .map_err(map_err)
    }

    fn delete(&self, server_id: &str, kind: SecretKind) -> AppResult<()> {
        match self.entry(server_id, kind)?.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(e) => Err(map_err(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Touches the real login Keychain (may show a macOS prompt). Run with
    /// `cargo test -- --ignored keychain_roundtrip`.
    #[test]
    #[ignore]
    fn keychain_roundtrip() {
        let store = KeychainStore::new().unwrap();
        let id = "serverhub-selftest";
        store.delete(id, SecretKind::Password).unwrap();
        assert!(store.get(id, SecretKind::Password).unwrap().is_none());
        store
            .set(
                id,
                SecretKind::Password,
                &SecretString::new("FAKE-PW".into()),
            )
            .unwrap();
        assert_eq!(
            store
                .get(id, SecretKind::Password)
                .unwrap()
                .unwrap()
                .expose(),
            "FAKE-PW"
        );
        store.delete(id, SecretKind::Password).unwrap();
        assert!(store.get(id, SecretKind::Password).unwrap().is_none());
    }
}
