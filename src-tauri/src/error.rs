//! Central error type. Every error that crosses the IPC boundary is mapped to a
//! [`UserError`] with a stable `kind` and a safe, human-readable message. Internal
//! details (paths, library errors) only go to the log.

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
    fn from(e: std::io::Error) -> Self {
        AppError::Io(e.to_string())
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::Database(e.to_string())
    }
}

impl From<russh::Error> for AppError {
    fn from(e: russh::Error) -> Self {
        AppError::Ssh(e.to_string())
    }
}

impl From<russh_sftp::client::error::Error> for AppError {
    fn from(e: russh_sftp::client::error::Error) -> Self {
        AppError::Sftp(e.to_string())
    }
}

/// Error shape sent to the frontend.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct UserError {
    /// Stable machine-readable kind, used for i18n lookups (`error.<kind>`).
    pub kind: String,
    /// Safe English fallback message.
    pub message: String,
    /// Optional structured details (e.g. host key fingerprint). Never contains secrets.
    pub details: Option<serde_json::Value>,
}

impl From<&AppError> for UserError {
    fn from(e: &AppError) -> Self {
        let (kind, message, details) = match e {
            AppError::ConfigInvalid(m) => ("config_invalid", m.clone(), None),
            AppError::ConfigIo(_) => (
                "config_io",
                "The configuration file could not be read or written.".into(),
                None,
            ),
            AppError::NotFound(m) => ("not_found", format!("Not found: {m}"), None),
            AppError::InvalidInput(m) => ("invalid_input", m.clone(), None),
            AppError::Secret(_) => (
                "secret_store",
                "The Keychain could not be accessed.".into(),
                None,
            ),
            AppError::HostKeyUnknown {
                host,
                port,
                algorithm,
                fingerprint,
            } => (
                "host_key_unknown",
                format!("The host key of {host}:{port} is not yet trusted."),
                Some(serde_json::json!({
                    "host": host, "port": port, "algorithm": algorithm, "fingerprint": fingerprint
                })),
            ),
            AppError::HostKeyMismatch {
                host,
                port,
                algorithm,
                fingerprint,
            } => (
                "host_key_mismatch",
                format!(
                    "WARNING: the host key of {host}:{port} has changed. The connection was blocked."
                ),
                Some(serde_json::json!({
                    "host": host, "port": port, "algorithm": algorithm, "fingerprint": fingerprint
                })),
            ),
            AppError::AuthFailed => ("auth_failed", "Authentication failed.".into(), None),
            AppError::PassphraseRequired => (
                "passphrase_required",
                "The private key is protected by a passphrase.".into(),
                None,
            ),
            AppError::PasswordRequired => (
                "password_required",
                "No password stored for this server.".into(),
                None,
            ),
            AppError::Connection(m) => ("connection", format!("Connection failed: {m}"), None),
            AppError::Ssh(_) => ("ssh", "SSH protocol error.".into(), None),
            AppError::Sftp(m) => ("sftp", format!("SFTP error: {m}"), None),
            AppError::Database(_) => ("database", "Local database error.".into(), None),
            AppError::Platform(m) => ("platform", m.clone(), None),
            AppError::FileExists(p) => (
                "file_exists",
                format!("'{p}' already exists."),
                Some(serde_json::json!({ "path": p })),
            ),
            AppError::Cancelled => ("cancelled", "Cancelled.".into(), None),
            AppError::Timeout => ("timeout", "The operation timed out.".into(), None),
            AppError::Io(_) => ("io", "A file operation failed.".into(), None),
        };
        UserError {
            kind: kind.into(),
            message,
            details,
        }
    }
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        tracing::debug!(error = %self, "command error");
        UserError::from(self).serialize(s)
    }
}
