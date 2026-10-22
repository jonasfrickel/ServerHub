//! A single authenticated SSH connection.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use russh::client::{self, Handle, Msg};
use russh::{Channel, ChannelMsg, Disconnect};

use super::auth::AuthMethod;
use super::client::{ClientHandler, HostKeyOutcome};
use super::host_keys::{HostKeyStore, algorithm, fingerprint};
use crate::error::{AppError, AppResult};

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_EXEC_OUTPUT: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub user: String,
}

#[derive(Debug, Clone, Default)]
pub struct ExecOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_status: Option<u32>,
}

/// Connect error plus the presented host key (for TOFU confirmation).
pub type ConnectError = (AppError, Option<Box<russh::keys::PublicKey>>);

pub struct Connection {
    handle: Handle<ClientHandler>,
    pub target: Target,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("target", &self.target)
            .finish_non_exhaustive()
    }
}

fn client_config() -> client::Config {
    client::Config {
        keepalive_interval: Some(Duration::from_secs(15)),
        keepalive_max: 3,
        inactivity_timeout: None,
        nodelay: true,
        ..Default::default()
    }
}

impl Connection {
    /// Connect, verify the host key and authenticate. On an unknown/changed host
    /// key the returned error carries the presented key so the caller can offer
    /// TOFU confirmation.
    pub async fn connect(
        target: Target,
        store: Arc<HostKeyStore>,
        auth: &dyn AuthMethod,
    ) -> Result<Self, ConnectError> {
        let outcome = Arc::new(Mutex::new(None));
        let handler = ClientHandler {
            host: target.host.clone(),
            port: target.port,
            store,
            outcome: outcome.clone(),
        };
        let connect = client::connect(
            Arc::new(client_config()),
            (target.host.as_str(), target.port),
            handler,
        );
        let res = tokio::time::timeout(CONNECT_TIMEOUT, connect).await;
        let mut handle = match res {
            Err(_) => return Err((AppError::Timeout, None)),
            Ok(Ok(h)) => h,
            Ok(Err(e)) => {
                let out = outcome.lock().take();
                return Err(match out {
                    Some(HostKeyOutcome::Unknown(k)) => (
                        AppError::HostKeyUnknown {
                            host: target.host.clone(),
                            port: target.port,
                            algorithm: algorithm(&k),
                            fingerprint: fingerprint(&k),
                        },
                        Some(Box::new(k)),
                    ),
                    Some(HostKeyOutcome::Mismatch(k)) => (
                        AppError::HostKeyMismatch {
                            host: target.host.clone(),
                            port: target.port,
                            algorithm: algorithm(&k),
                            fingerprint: fingerprint(&k),
                        },
                        Some(Box::new(k)),
                    ),
                    Some(HostKeyOutcome::CertificateRejected(message)) => {
                        (AppError::InvalidInput(message), None)
                    }
                    Some(HostKeyOutcome::Error(m)) => (AppError::Ssh(m), None),
                    _ => (map_connect_error(e), None),
                });
            }
        };
        let auth_res =
            tokio::time::timeout(auth.timeout(), auth.authenticate(&mut handle, &target.user))
                .await
                .unwrap_or(Err(AppError::Timeout));
        if let Err(e) = auth_res {
            let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
            return Err((map_auth_error(e), None));
        }
        tracing::info!(host = %target.host, port = target.port, user = %target.user, method = auth.kind(), "ssh connected");
        Ok(Self { handle, target })
    }

    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    pub async fn open_session(&self) -> AppResult<Channel<Msg>> {
        Ok(self.handle.channel_open_session().await?)
    }

    /// Run a command in a fresh exec channel and collect its output.
    pub async fn exec(&self, command: &str, timeout: Duration) -> AppResult<ExecOutput> {
        let fut = async {
            let mut ch = self.open_session().await?;
            ch.exec(true, command).await?;
            let mut out = ExecOutput::default();
            let (mut so, mut se) = (Vec::new(), Vec::new());
            while let Some(msg) = ch.wait().await {
                match msg {
                    ChannelMsg::Data { data } => {
                        if so.len() < MAX_EXEC_OUTPUT {
                            so.extend_from_slice(&data);
                        }
                    }
                    ChannelMsg::ExtendedData { data, ext: 1 } => {
                        if se.len() < MAX_EXEC_OUTPUT {
                            se.extend_from_slice(&data);
                        }
                    }
                    ChannelMsg::ExitStatus { exit_status } => out.exit_status = Some(exit_status),
                    ChannelMsg::Close => break,
                    _ => {}
                }
            }
            out.stdout = String::from_utf8_lossy(&so).into_owned();
            out.stderr = String::from_utf8_lossy(&se).into_owned();
            Ok::<_, AppError>(out)
        };
        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| AppError::Timeout)?
    }

    pub async fn close(&self) {
        let _ = self
            .handle
            .disconnect(Disconnect::ByApplication, "", "en")
            .await;
    }
}

fn map_connect_error(e: russh::Error) -> AppError {
    match e {
        russh::Error::IO(io) => AppError::Connection(io.to_string()),
        russh::Error::ConnectionTimeout => AppError::Timeout,
        other => AppError::Connection(other.to_string()),
    }
}

fn map_auth_error(error: AppError) -> AppError {
    if matches!(error, AppError::AuthFailed | AppError::InvalidInput(_)) {
        error
    } else {
        tracing::warn!("SSH authentication interrupted: {error}");
        AppError::AuthInterrupted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_authentication_requires_explicit_retry() {
        for error in [
            AppError::Timeout,
            AppError::Ssh("connection closed".into()),
            AppError::Connection("connection reset".into()),
        ] {
            let mapped = map_auth_error(error);
            assert!(matches!(mapped, AppError::AuthInterrupted));
            assert!(crate::ssh::pool::needs_user_action(&mapped));
            assert_eq!(
                crate::error::UserError::from(&mapped).kind,
                "auth_interrupted"
            );
        }
        assert!(matches!(
            map_auth_error(AppError::AuthFailed),
            AppError::AuthFailed
        ));
        assert!(matches!(
            map_auth_error(AppError::InvalidInput("SSH agent unavailable".into())),
            AppError::InvalidInput(_)
        ));
    }
}
