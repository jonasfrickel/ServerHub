use std::collections::HashMap;

use parking_lot::Mutex;

use super::{SecretKind, SecretStore, SecretString, account};
use crate::error::AppResult;

/// In-memory store for tests and non-macOS development. Nothing is persisted.
#[derive(Default)]
pub struct MemoryStore {
    inner: Mutex<HashMap<String, SecretString>>,
}

impl SecretStore for MemoryStore {
    fn name(&self) -> &'static str {
        "memory"
    }

    fn get(&self, server_id: &str, kind: SecretKind) -> AppResult<Option<SecretString>> {
        Ok(self.inner.lock().get(&account(server_id, kind)).cloned())
    }

    fn set(&self, server_id: &str, kind: SecretKind, value: &SecretString) -> AppResult<()> {
        self.inner
            .lock()
            .insert(account(server_id, kind), value.clone());
        Ok(())
    }

    fn delete(&self, server_id: &str, kind: SecretKind) -> AppResult<()> {
        self.inner.lock().remove(&account(server_id, kind));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_delete() {
        let s = MemoryStore::default();
        assert!(!s.has("pi", SecretKind::Password).unwrap());
        s.set("pi", SecretKind::Password, &SecretString::new("pw".into()))
            .unwrap();
        assert!(s.has("pi", SecretKind::Password).unwrap());
        assert!(!s.has("pi", SecretKind::Passphrase).unwrap());
        assert_eq!(
            s.get("pi", SecretKind::Password).unwrap().unwrap().expose(),
            "pw"
        );
        s.delete("pi", SecretKind::Password).unwrap();
        assert!(s.get("pi", SecretKind::Password).unwrap().is_none());
    }
}
