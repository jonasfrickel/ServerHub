//! Central error type. Errors crossing IPC have stable kinds and safe messages.

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, thiserror::Error)]
pub enum AppError {
    #[error("configuration invalid: {0}")]
    ConfigInvalid(String),
    #[error("config io: {0}")]
    ConfigIo(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("secret store: {0}")]
    Secret(String),
    #[error("Bitwarden vault is locked")]
    VaultLocked,
    #[error("device authentication required")]
    DeviceAuthRequired,
    #[error("host key unknown for {host}:{port}")]
    HostKeyUnknown {
        host: String,
        port: u16,
        algorithm: String,
        fingerprint: String,
    },
    #[error("host key mismatch for {host}:{port}")]
    HostKeyMismatch {
        host: String,
        port: u16,
        algorithm: String,
        fingerprint: String,
    },
    #[error("authentication failed")]
    AuthFailed,
    #[error("authentication interrupted; retries paused")]
    AuthInterrupted,
    #[error("passphrase required for key")]
    PassphraseRequired,
    #[error("password required")]
    PasswordRequired,
    #[error("connection failed: {0}")]
    Connection(String),
    #[error("ssh: {0}")]
    Ssh(String),
    #[error("sftp: {0}")]
    Sftp(String),
    #[error("database: {0}")]
    Database(String),
    #[error("platform: {0}")]
    Platform(String),
    #[error("file exists: {0}")]
    FileExists(String),
    #[error("cancelled")]
    Cancelled,
    #[error("timeout")]
    Timeout,
    #[error("io: {0}")]
    Io(String),
}

pub type AppResult<T> = Result<T, AppError>;

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error.to_string())
    }
}

impl From<russh::Error> for AppError {
    fn from(error: russh::Error) -> Self {
        Self::Ssh(error.to_string())
    }
}

impl From<russh_sftp::client::error::Error> for AppError {
    fn from(error: russh_sftp::client::error::Error) -> Self {
        Self::Sftp(error.to_string())
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct UserError {
    /// Stable machine-readable kind, used for i18n lookups (`error.<kind>`).
    pub kind: String,
    /// Safe English fallback message.
    pub message: String,
    /// Optional structured details. Never contains secrets.
    pub details: Option<serde_json::Value>,
}

impl From<&AppError> for UserError {
    fn from(error: &AppError) -> Self {
        let (kind, message, details) = match error {
            AppError::ConfigInvalid(message) => ("config_invalid", message.clone(), None),
            AppError::ConfigIo(_) => ("config_io", "The configuration file could not be read or written.".into(), None),
            AppError::NotFound(message) => ("not_found", format!("Not found: {message}"), None),
            AppError::InvalidInput(message) => ("invalid_input", message.clone(), None),
            AppError::Secret(_) => ("secret_store", "The credential store could not be accessed.".into(), None),
            AppError::VaultLocked => ("vault_locked", "Unlock the Bitwarden vault to access saved credentials.".into(), None),
            AppError::DeviceAuthRequired => ("device_auth_required", "Approve credential access with Touch ID or your macOS password.".into(), None),
            AppError::HostKeyUnknown { host, port, algorithm, fingerprint } => (
                "host_key_unknown", format!("The host key of {host}:{port} is not yet trusted."),
                Some(serde_json::json!({"host": host, "port": port, "algorithm": algorithm, "fingerprint": fingerprint})),
            ),
            AppError::HostKeyMismatch { host, port, algorithm, fingerprint } => (
                "host_key_mismatch", format!("WARNING: the host key of {host}:{port} has changed. The connection was blocked."),
                Some(serde_json::json!({"host": host, "port": port, "algorithm": algorithm, "fingerprint": fingerprint})),
            ),
            AppError::AuthFailed => ("auth_failed", "Authentication failed.".into(), None),
            AppError::AuthInterrupted => ("auth_interrupted", "Authentication was interrupted. Retries are paused. Re-enter the SSH secret or save the server settings to try again.".into(), None),
            AppError::PassphraseRequired => ("passphrase_required", "The private key is protected by a passphrase.".into(), None),
            AppError::PasswordRequired => ("password_required", "No password stored for this server.".into(), None),
            AppError::Connection(message) => ("connection", format!("Connection failed: {message}"), None),
            AppError::Ssh(_) => ("ssh", "SSH protocol error.".into(), None),
            AppError::Sftp(_) => ("sftp", "SFTP operation failed.".into(), None),
            AppError::Database(_) => ("database", "Local database error.".into(), None),
            AppError::Platform(message) => ("platform", message.clone(), None),
            AppError::FileExists(_) => ("file_exists", "The target file already exists.".into(), None),
            AppError::Cancelled => ("cancelled", "Cancelled.".into(), None),
            AppError::Timeout => ("timeout", "The operation timed out.".into(), None),
            AppError::Io(_) => ("io", "A file operation failed.".into(), None),
        };
        Self {
            kind: kind.into(),
            message,
            details,
        }
    }
}

impl Serialize for AppError {
    fn serialize<Serializer: serde::Serializer>(
        &self,
        serializer: Serializer,
    ) -> Result<Serializer::Ok, Serializer::Error> {
        tracing::debug!(error = %self, "command error");
        UserError::from(self).serialize(serializer)
    }
}
