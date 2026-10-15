//! Authentication methods. New methods (e.g. ssh-agent / hardware keys, see
//! docs/ROADMAP.md) implement [`AuthMethod`] without touching the pool.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use russh::client::Handle;
use russh::keys::{PrivateKey, PrivateKeyWithHashAlg};

use super::client::ClientHandler;
use crate::error::{AppError, AppResult};
use crate::secrets::SecretString;

#[async_trait]
pub trait AuthMethod: Send + Sync {
    /// Short name for logs/audit ("password", "publickey").
    fn kind(&self) -> &'static str;
    async fn authenticate(&self, handle: &mut Handle<ClientHandler>, user: &str) -> AppResult<()>;
}

pub struct PasswordAuth {
    pub password: SecretString,
}

#[async_trait]
impl AuthMethod for PasswordAuth {
    fn kind(&self) -> &'static str {
        "password"
    }

    async fn authenticate(&self, handle: &mut Handle<ClientHandler>, user: &str) -> AppResult<()> {
        let res = handle
            .authenticate_password(user, self.password.expose())
            .await?;
        if res.success() {
            Ok(())
        } else {
            Err(AppError::AuthFailed)
        }
    }
}

pub struct KeyAuth {
    key: Arc<PrivateKey>,
}

impl KeyAuth {
    pub fn new(key: PrivateKey) -> Self {
        Self { key: Arc::new(key) }
    }
}

#[async_trait]
impl AuthMethod for KeyAuth {
    fn kind(&self) -> &'static str {
        "publickey"
    }

    async fn authenticate(&self, handle: &mut Handle<ClientHandler>, user: &str) -> AppResult<()> {
        let hash = handle.best_supported_rsa_hash().await?.flatten();
        let res = handle
            .authenticate_publickey(user, PrivateKeyWithHashAlg::new(self.key.clone(), hash))
            .await?;
        if res.success() {
            Ok(())
        } else {
            Err(AppError::AuthFailed)
        }
    }
}

/// Placeholder for ssh-agent based auth (YubiKey, Secure Enclave). See ROADMAP.
#[allow(dead_code)]
pub struct AgentAuth;

/// Load an OpenSSH private key (ed25519, ecdsa, rsa). Returns
/// [`AppError::PassphraseRequired`] if the key is encrypted and no (or a wrong)
/// passphrase was given.
pub fn load_private_key(path: &Path, passphrase: Option<&SecretString>) -> AppResult<PrivateKey> {
    let meta = std::fs::metadata(path)
        .map_err(|_| AppError::InvalidInput(format!("Key file not found: {}", path.display())))?;
    if meta.len() > 64 * 1024 {
        return Err(AppError::InvalidInput("Key file is too large.".into()));
    }
    let text = std::fs::read_to_string(path)?;
    match russh::keys::decode_secret_key(&text, passphrase.map(|p| p.expose())) {
        Ok(k) => Ok(k),
        Err(russh::keys::Error::KeyIsEncrypted) => Err(AppError::PassphraseRequired),
        Err(e) => {
            // A wrong passphrase surfaces as a decryption/format error.
            if passphrase.is_some() && is_encrypted_key(&text) {
                Err(AppError::PassphraseRequired)
            } else {
                Err(AppError::InvalidInput(format!(
                    "The private key could not be read: {e}"
                )))
            }
        }
    }
}

/// Heuristic check whether an OpenSSH/PEM key is passphrase protected.
pub fn is_encrypted_key(text: &str) -> bool {
    if text.contains("ENCRYPTED") {
        return true;
    }
    match russh::keys::ssh_key::PrivateKey::from_openssh(text) {
        Ok(k) => k.is_encrypted(),
        Err(_) => false,
    }
}

pub fn resolve_key_path(p: &str) -> PathBuf {
    crate::storage::config::expand_tilde(p)
}
