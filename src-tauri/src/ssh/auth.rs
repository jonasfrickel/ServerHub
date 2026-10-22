//! Authentication methods. New methods (e.g. ssh-agent / hardware keys, see
//! docs/ROADMAP.md) implement [`AuthMethod`] without touching the pool.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use russh::client::Handle;
use russh::keys::agent::{AgentIdentity, client::AgentClient};
use russh::keys::{PrivateKey, PrivateKeyWithHashAlg, PublicKey};

use super::client::ClientHandler;
use crate::error::{AppError, AppResult};
use crate::secrets::SecretString;

#[async_trait]
pub trait AuthMethod: Send + Sync {
    /// Short name for logs/audit ("password", "publickey").
    fn kind(&self) -> &'static str;
    fn timeout(&self) -> Duration {
        super::connection::CONNECT_TIMEOUT
    }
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

pub struct AgentAuth {
    pub public_key: Option<PublicKey>,
    pub socket_path: Option<PathBuf>,
}

fn select_agent_key(
    identities: Vec<AgentIdentity>,
    selected: Option<&PublicKey>,
) -> AppResult<PublicKey> {
    let keys: Vec<PublicKey> = identities
        .into_iter()
        .filter_map(|identity| match identity {
            AgentIdentity::PublicKey { key, .. } => Some(key),
            AgentIdentity::Certificate { .. } => None,
        })
        .collect();
    if let Some(selected) = selected {
        return keys
            .into_iter()
            .find(|key| key.key_data() == selected.key_data())
            .ok_or_else(|| {
                AppError::InvalidInput(
                    "The selected public key is not loaded in the SSH agent.".into(),
                )
            });
    }
    match keys.as_slice() {
        [key] => Ok(key.clone()),
        [] => Err(AppError::InvalidInput(
            "The SSH agent has no usable public keys. Load a key with ssh-add.".into(),
        )),
        _ => Err(AppError::InvalidInput(
            "The SSH agent has multiple keys. Select a public key file to avoid repeated login attempts."
                .into(),
        )),
    }
}

#[async_trait]
impl AuthMethod for AgentAuth {
    fn kind(&self) -> &'static str {
        "agent"
    }

    fn timeout(&self) -> Duration {
        Duration::from_secs(60)
    }

    async fn authenticate(&self, handle: &mut Handle<ClientHandler>, user: &str) -> AppResult<()> {
        #[cfg(unix)]
        {
            let mut agent = match &self.socket_path {
                Some(path) => AgentClient::connect_uds(path).await,
                None => AgentClient::connect_env().await,
            }
            .map_err(|_| {
                AppError::InvalidInput(
                    "The SSH agent is unavailable. Check SSH_AUTH_SOCK and load a key with ssh-add."
                        .into(),
                )
            })?;
            let identities = agent.request_identities().await.map_err(|_| {
                AppError::InvalidInput("The SSH agent could not list its public keys.".into())
            })?;
            let key = select_agent_key(identities, self.public_key.as_ref())?;
            let hash = handle.best_supported_rsa_hash().await?.flatten();
            let result = handle
                .authenticate_publickey_with(user, key, hash, &mut agent)
                .await
                .map_err(|_| AppError::Ssh("SSH agent signing failed.".into()))?;
            if result.success() {
                Ok(())
            } else {
                Err(AppError::AuthFailed)
            }
        }
        #[cfg(not(unix))]
        {
            let _ = (handle, user);
            Err(AppError::InvalidInput(
                "SSH agent authentication requires a Unix agent socket.".into(),
            ))
        }
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn public_key(seed: u8) -> PublicKey {
        let pair = russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&[seed; 32]);
        PrivateKey::from(pair).public_key().clone()
    }

    #[test]
    fn agent_selects_only_one_unambiguous_public_key() {
        let first = public_key(1);
        let second = public_key(2);
        assert!(select_agent_key(vec![], None).is_err());
        assert_eq!(
            select_agent_key(vec![first.clone().into()], None).unwrap(),
            first
        );
        assert!(select_agent_key(vec![first.clone().into(), second.clone().into()], None).is_err());
        assert_eq!(
            select_agent_key(
                vec![first.clone().into(), second.clone().into()],
                Some(&second)
            )
            .unwrap(),
            second
        );
        assert!(select_agent_key(vec![first.into()], Some(&second)).is_err());
    }

    #[test]
    fn agent_allows_time_for_hardware_confirmation() {
        let auth = AgentAuth {
            public_key: None,
            socket_path: None,
        };
        assert_eq!(auth.timeout(), Duration::from_secs(60));
    }
}
