//! russh client handler: host key verification hook.

use std::sync::Arc;

use parking_lot::Mutex;
use russh::client;
use russh::keys::{PublicKey, PublicKeyOrCertificate};

use super::host_keys::{HostKeyStore, Verdict};

/// What happened during host key verification (read after a failed connect).
#[derive(Debug, Clone)]
pub enum HostKeyOutcome {
    Trusted,
    Unknown(PublicKey),
    Mismatch(PublicKey),
    Error(String),
}

pub struct ClientHandler {
    pub host: String,
    pub port: u16,
    pub store: Arc<HostKeyStore>,
    pub outcome: Arc<Mutex<Option<HostKeyOutcome>>>,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = match server_public_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            // Host certificates are not supported yet: verify the embedded key via TOFU.
            PublicKeyOrCertificate::Certificate(cert) => PublicKey::from(cert.public_key().clone()),
        };
        let outcome = match self.store.check(&self.host, self.port, &key) {
            Ok(Verdict::Trusted) => HostKeyOutcome::Trusted,
            Ok(Verdict::Unknown) => HostKeyOutcome::Unknown(key),
            Ok(Verdict::Mismatch) => HostKeyOutcome::Mismatch(key),
            Err(e) => HostKeyOutcome::Error(e.to_string()),
        };
        let ok = matches!(outcome, HostKeyOutcome::Trusted);
        *self.outcome.lock() = Some(outcome);
        Ok(ok)
    }
}
