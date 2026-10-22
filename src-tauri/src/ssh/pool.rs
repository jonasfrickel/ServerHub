//! Connection pool: one persistent SSH connection per server with keepalive
//! and exponential reconnect backoff (2 s … 5 min). Failures that need user
//! action (auth, unknown/changed host key, missing passphrase) block automatic
//! retries entirely – repeated failed logins would trigger fail2ban.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use russh::keys::PublicKey;

use super::auth::AuthMethod;
use super::connection::{Connection, Target};
use super::host_keys::{HostKeyStore, fingerprint};
use crate::error::{AppError, AppResult};

pub const BACKOFF_MIN: Duration = Duration::from_secs(2);
pub const BACKOFF_MAX: Duration = Duration::from_secs(300);

pub fn backoff(failures: u32) -> Duration {
    let exp = failures.saturating_sub(1).min(16);
    (BACKOFF_MIN * 2u32.pow(exp)).min(BACKOFF_MAX)
}

/// Errors that must not be retried automatically.
pub fn needs_user_action(e: &AppError) -> bool {
    matches!(
        e,
        AppError::AuthFailed
            | AppError::AuthInterrupted
            | AppError::PassphraseRequired
            | AppError::PasswordRequired
            | AppError::VaultLocked
            | AppError::DeviceAuthRequired
            | AppError::HostKeyUnknown { .. }
            | AppError::HostKeyMismatch { .. }
            | AppError::InvalidInput(_)
    )
}

#[derive(Default)]
struct Slot {
    conn: Option<Arc<Connection>>,
    failures: u32,
    next_attempt: Option<Instant>,
    blocked: Option<AppError>,
}

pub struct Pool {
    store: Arc<HostKeyStore>,
    slots: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Slot>>>>,
    pending_keys: Mutex<HashMap<(String, u16), PublicKey>>,
}

impl Pool {
    pub fn new(store: Arc<HostKeyStore>) -> Self {
        Self {
            store,
            slots: Mutex::new(HashMap::new()),
            pending_keys: Mutex::new(HashMap::new()),
        }
    }

    pub fn host_keys(&self) -> &Arc<HostKeyStore> {
        &self.store
    }

    fn slot(&self, id: &str) -> Arc<tokio::sync::Mutex<Slot>> {
        self.slots.lock().entry(id.to_string()).or_default().clone()
    }

    /// Get the live connection for a server, connecting if needed.
    /// `force` bypasses backoff, but never retries rejected credentials.
    pub async fn get<F>(
        &self,
        server_id: &str,
        target: Target,
        force: bool,
        make_auth: F,
    ) -> AppResult<Arc<Connection>>
    where
        F: FnOnce() -> AppResult<Box<dyn AuthMethod>>,
    {
        let slot = self.slot(server_id);
        let mut s = slot.lock().await;
        if let Some(c) = &s.conn {
            let same = c.target.host == target.host
                && c.target.port == target.port
                && c.target.user == target.user;
            if !c.is_closed() && same {
                return Ok(c.clone());
            }
            if let Some(old) = s.conn.take() {
                old.close().await;
            }
        }
        if let Some(e) = &s.blocked
            && (!force || matches!(e, AppError::AuthFailed | AppError::AuthInterrupted))
        {
            return Err(e.clone());
        }
        if !force
            && let Some(t) = s.next_attempt
            && Instant::now() < t
        {
            let secs = (t - Instant::now()).as_secs();
            return Err(AppError::Connection(format!("reconnecting in {secs}s")));
        }

        let result = match make_auth() {
            Ok(auth) => {
                Connection::connect(target.clone(), self.store.clone(), auth.as_ref()).await
            }
            Err(e) => Err((e, None)),
        };
        match result {
            Ok(conn) => {
                let conn = Arc::new(conn);
                s.conn = Some(conn.clone());
                s.failures = 0;
                s.next_attempt = None;
                s.blocked = None;
                Ok(conn)
            }
            Err((e, key)) => {
                if let Some(k) = key {
                    self.pending_keys
                        .lock()
                        .insert((target.host.clone(), target.port), *k);
                }
                s.failures += 1;
                s.next_attempt = Some(Instant::now() + backoff(s.failures));
                if needs_user_action(&e) {
                    s.blocked = Some(e.clone());
                }
                tracing::warn!(
                    server = server_id,
                    failures = s.failures,
                    "ssh connect failed: {e}"
                );
                Err(e)
            }
        }
    }

    /// Drop connection and clear backoff/blocks (after config/secret/host-key changes).
    pub async fn reset(&self, server_id: &str) {
        let slot = self.slot(server_id);
        let mut s = slot.lock().await;
        if let Some(c) = s.conn.take() {
            c.close().await;
        }
        *s = Slot::default();
    }

    pub async fn reset_all(&self) {
        let ids: Vec<String> = self.slots.lock().keys().cloned().collect();
        for id in ids {
            self.reset(&id).await;
        }
    }

    /// Mark a connection as broken so the next `get` reconnects (keeps backoff).
    pub async fn invalidate(&self, server_id: &str) {
        let slot = self.slot(server_id);
        let mut s = slot.lock().await;
        if let Some(c) = s.conn.take() {
            c.close().await;
        }
    }

    pub async fn is_connected(&self, server_id: &str) -> bool {
        let slot = self.slot(server_id);
        let s = slot.lock().await;
        s.conn.as_ref().is_some_and(|c| !c.is_closed())
    }

    /// Trust the pending (just presented) key for host:port, if its fingerprint matches.
    pub fn trust_pending(
        &self,
        host: &str,
        port: u16,
        expected_fingerprint: &str,
    ) -> AppResult<()> {
        let key = self
            .pending_keys
            .lock()
            .get(&(host.to_string(), port))
            .cloned()
            .ok_or_else(|| AppError::NotFound("no pending host key for this host".into()))?;
        if fingerprint(&key) != expected_fingerprint {
            return Err(AppError::InvalidInput(
                "The host key changed while confirming. Please try again.".into(),
            ));
        }
        self.store.trust(host, port, &key)?;
        self.pending_keys.lock().remove(&(host.to_string(), port));
        Ok(())
    }

    pub async fn shutdown(&self) {
        let slots: Vec<_> = self.slots.lock().values().cloned().collect();
        for slot in slots {
            if let Some(c) = slot.lock().await.conn.take() {
                c.close().await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_caps() {
        assert_eq!(backoff(1), Duration::from_secs(2));
        assert_eq!(backoff(2), Duration::from_secs(4));
        assert_eq!(backoff(5), Duration::from_secs(32));
        assert_eq!(backoff(9), Duration::from_secs(300));
        assert_eq!(backoff(100), Duration::from_secs(300));
    }

    #[test]
    fn user_action_errors() {
        assert!(needs_user_action(&AppError::AuthFailed));
        assert!(needs_user_action(&AppError::AuthInterrupted));
        assert!(!needs_user_action(&AppError::Timeout));
        assert!(!needs_user_action(&AppError::Connection("x".into())));
    }

    #[tokio::test]
    async fn forced_connections_do_not_retry_rejected_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let pool = Pool::new(Arc::new(HostKeyStore::new(
            dir.path().join("known_hosts"),
            None,
        )));
        let target = Target {
            host: "127.0.0.1".into(),
            port: 9,
            user: "test".into(),
        };
        for blocked in [AppError::AuthFailed, AppError::AuthInterrupted] {
            pool.reset("test").await;
            let error = pool
                .get("test", target.clone(), false, || Err(blocked.clone()))
                .await
                .unwrap_err();
            assert_eq!(
                crate::error::UserError::from(&error).kind,
                crate::error::UserError::from(&blocked).kind
            );
            for force in [false, true] {
                let error = pool
                    .get("test", target.clone(), force, || {
                        panic!("blocked credentials must never be retried")
                    })
                    .await
                    .unwrap_err();
                assert_eq!(
                    crate::error::UserError::from(&error).kind,
                    crate::error::UserError::from(&blocked).kind
                );
            }
        }
        pool.reset("test").await;
        let error = pool
            .get("test", target.clone(), true, || {
                Err(AppError::PasswordRequired)
            })
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::PasswordRequired));
        let error = pool
            .get("test", target, true, || Err(AppError::Cancelled))
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::Cancelled));
    }
}
