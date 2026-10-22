use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{SecretKind, SecretStore, SecretString};
use crate::error::{AppError, AppResult};

#[derive(Default)]
pub struct DeviceAuth {
    epoch: AtomicU64,
}

impl DeviceAuth {
    pub fn lock(&self) {
        let mut epoch = self.epoch.load(Ordering::SeqCst);
        loop {
            match self.epoch.compare_exchange_weak(
                epoch,
                epoch.wrapping_add(2) & !1,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => break,
                Err(current) => epoch = current,
            }
        }
    }

    pub fn ensure_unlocked(&self) -> AppResult<()> {
        if self.epoch.load(Ordering::SeqCst) & 1 == 1 {
            Ok(())
        } else {
            Err(AppError::DeviceAuthRequired)
        }
    }

    fn grant(&self, epoch: u64) -> bool {
        self.epoch
            .compare_exchange(epoch, epoch | 1, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    pub fn guard(self: &Arc<Self>, store: Arc<dyn SecretStore>) -> Arc<dyn SecretStore> {
        Arc::new(GuardedStore {
            auth: self.clone(),
            store,
        })
    }

    pub async fn authenticate(self: &Arc<Self>, reason: String) -> AppResult<bool> {
        if self.ensure_unlocked().is_ok() {
            return Ok(true);
        }
        let epoch = self.epoch.load(Ordering::SeqCst);
        #[cfg(target_os = "macos")]
        {
            let success = tauri::async_runtime::spawn_blocking(move || {
                unsafe extern "C" {
                    fn serverhub_authenticate_owner(reason: *const std::ffi::c_char) -> i32;
                }
                let reason = std::ffi::CString::new(reason).map_err(|_| AppError::Cancelled)?;
                Ok::<bool, AppError>(unsafe { serverhub_authenticate_owner(reason.as_ptr()) } == 1)
            })
            .await
            .map_err(|_| AppError::Cancelled)??;
            Ok(success && self.grant(epoch))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (reason, epoch);
            Err(AppError::Platform(
                "Device authentication requires macOS.".into(),
            ))
        }
    }
}

struct GuardedStore {
    auth: Arc<DeviceAuth>,
    store: Arc<dyn SecretStore>,
}

impl SecretStore for GuardedStore {
    fn name(&self) -> &'static str {
        self.store.name()
    }
    fn get(&self, id: &str, kind: SecretKind) -> AppResult<Option<SecretString>> {
        self.auth.ensure_unlocked()?;
        let secret = self.store.get(id, kind)?;
        self.auth.ensure_unlocked()?;
        Ok(secret)
    }
    fn set(&self, id: &str, kind: SecretKind, value: &SecretString) -> AppResult<()> {
        self.auth.ensure_unlocked()?;
        self.store.set(id, kind, value)
    }
    fn delete(&self, id: &str, kind: SecretKind) -> AppResult<()> {
        self.auth.ensure_unlocked()?;
        self.store.delete(id, kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_gate_blocks_credentials_and_rejects_stale_approvals() {
        let auth = Arc::new(DeviceAuth::default());
        let store = auth.guard(Arc::new(crate::secrets::MemoryStore::default()));
        let secret = SecretString::new("FAKE-DEVICE-SECRET".into());
        assert!(matches!(
            store.set("pi", SecretKind::Password, &secret),
            Err(AppError::DeviceAuthRequired)
        ));
        assert!(auth.grant(0));
        store.set("pi", SecretKind::Password, &secret).unwrap();
        assert_eq!(
            store
                .get("pi", SecretKind::Password)
                .unwrap()
                .unwrap()
                .expose(),
            "FAKE-DEVICE-SECRET"
        );
        auth.lock();
        assert!(
            !auth.grant(0),
            "an approval started before locking must not reopen access"
        );
        assert!(matches!(
            store.get("pi", SecretKind::Password),
            Err(AppError::DeviceAuthRequired)
        ));
        assert!(store.delete("pi", SecretKind::Password).is_err());
    }
}
