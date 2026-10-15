//! Shared application state.

use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::RwLock;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::platform::Platform;
use crate::secrets::{self, SecretKind, SecretStore, SecretString};
use crate::ssh::connection::{Connection, Target};
use crate::ssh::host_keys::HostKeyStore;
use crate::ssh::pool::Pool;
use crate::storage::config::{self, Config, ServerConfig};
use crate::storage::db::Db;
use std::collections::HashMap;

pub mod events {
    pub const CONFIG_UPDATE: &str = "config:update";
}

const APP_DIR: &str = "ServerHub";

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub known_hosts: PathBuf,
    pub database: PathBuf,
}

impl AppPaths {
    pub fn resolve(app: &AppHandle) -> AppResult<Self> {
        // Development/test override: keep everything under one directory.
        if let Some(home) = std::env::var_os("SERVERHUB_HOME").filter(|v| !v.is_empty()) {
            let base = PathBuf::from(home);
            return Ok(Self::from_dirs(
                base.clone(),
                base.clone(),
                base.join("logs"),
            ));
        }
        // `~/Library/Application Support/ServerHub` on macOS, XDG dirs on Linux.
        let p = app.path();
        let config_dir = p
            .config_dir()
            .map_err(|e| AppError::ConfigIo(e.to_string()))?
            .join(APP_DIR);
        let data_dir = p
            .data_dir()
            .map_err(|e| AppError::ConfigIo(e.to_string()))?
            .join(APP_DIR);
        let log_dir = data_dir.join("logs");
        Ok(Self::from_dirs(config_dir, data_dir, log_dir))
    }

    pub fn from_dirs(config_dir: PathBuf, data_dir: PathBuf, log_dir: PathBuf) -> Self {
        Self {
            config_file: config_dir.join("config.yaml"),
            known_hosts: data_dir.join("known_hosts"),
            database: data_dir.join("serverhub.db"),
            data_dir,
            log_dir,
        }
    }
}

pub struct AppState {
    pub paths: AppPaths,
    pub config: RwLock<Config>,
    pub config_error: RwLock<Option<String>>,
    pub secrets: Arc<dyn SecretStore>,
    secret_flags: RwLock<HashMap<String, bool>>,
    /// Passphrases entered with "don't remember" – kept in memory for this run only.
    session_secrets: RwLock<HashMap<String, SecretString>>,
    pub platform: Arc<dyn Platform>,
    pub db: Arc<Db>,
    pub pool: Arc<Pool>,
    pub net_context: RwLock<crate::network_context::NetworkContext>,
    pub terminals: Arc<crate::ssh::pty::TerminalManager>,
    pub sftp: Arc<crate::ssh::sftp::SftpManager>,
}

/// Config + derived info sent to the frontend. Never contains secret values.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ConfigView {
    pub config: Config,
    pub error: Option<String>,
    pub path: String,
    pub secrets: Vec<SecretStatus>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SecretStatus {
    pub server_id: String,
    pub has_password: bool,
    pub has_passphrase: bool,
}

impl AppState {
    pub fn new(
        paths: AppPaths,
        secrets: Arc<dyn SecretStore>,
        platform: Arc<dyn Platform>,
    ) -> AppResult<Self> {
        std::fs::create_dir_all(&paths.data_dir)?;
        let outcome = config::load_or_create(&paths.config_file, None)?;
        if outcome.created {
            tracing::info!("created config template at {}", paths.config_file.display());
        }
        let db = Arc::new(Db::open(&paths.database)?);
        let store = Arc::new(HostKeyStore::new(
            paths.known_hosts.clone(),
            system_known_hosts(&outcome.config),
        ));
        Ok(Self {
            paths,
            config: RwLock::new(outcome.config),
            config_error: RwLock::new(outcome.error),
            secrets,
            secret_flags: RwLock::new(HashMap::new()),
            session_secrets: RwLock::new(HashMap::new()),
            platform,
            db,
            pool: Arc::new(Pool::new(store)),
            net_context: RwLock::new(crate::network_context::NetworkContext::Unknown),
            terminals: Arc::default(),
            sftp: Arc::default(),
        })
    }

    pub fn server(&self, id: &str) -> AppResult<ServerConfig> {
        self.config
            .read()
            .servers
            .iter()
            .find(|s| s.id == id)
            .cloned()
            .ok_or_else(|| AppError::NotFound(id.to_string()))
    }

    /// Secret lookup for connecting: session cache first, then the secret store.
    pub fn lookup_secret(
        &self,
        server_id: &str,
        kind: SecretKind,
    ) -> AppResult<Option<SecretString>> {
        if let Some(s) = self
            .session_secrets
            .read()
            .get(&secrets::account(server_id, kind))
        {
            return Ok(Some(s.clone()));
        }
        self.get_secret(server_id, kind)
    }

    pub fn set_session_secret(&self, server_id: &str, kind: SecretKind, value: SecretString) {
        self.session_secrets
            .write()
            .insert(secrets::account(server_id, kind), value);
    }

    /// Connection target for a server (address chosen by network context).
    pub fn target_for(&self, server: &ServerConfig) -> AppResult<Target> {
        let host = crate::network_context::select_address(server, self.network_context())
            .map(|a| a.host.clone())
            .ok_or_else(|| AppError::Connection("server requires VPN".into()))?;
        Ok(Target {
            host,
            port: server.port,
            user: server.user.clone(),
        })
    }

    pub fn network_context(&self) -> crate::network_context::NetworkContext {
        *self.net_context.read()
    }

    /// Pooled connection for a server. `force` = user initiated (bypass backoff).
    pub async fn connect(&self, server_id: &str, force: bool) -> AppResult<Arc<Connection>> {
        let server = self.server(server_id)?;
        let target = self.target_for(&server)?;
        self.pool
            .get(server_id, target, force, || {
                crate::ssh::build_auth(&server, |k| self.lookup_secret(&server.id, k))
            })
            .await
    }

    pub fn config(&self) -> Config {
        self.config.read().clone()
    }

    /// Presence of a secret, cached so the Keychain is not queried on every UI refresh.
    pub fn has_secret(&self, server_id: &str, kind: SecretKind) -> bool {
        let key = secrets::account(server_id, kind);
        if let Some(v) = self.secret_flags.read().get(&key) {
            return *v;
        }
        let v = self.secrets.has(server_id, kind).unwrap_or(false);
        self.secret_flags.write().insert(key, v);
        v
    }

    pub fn get_secret(&self, server_id: &str, kind: SecretKind) -> AppResult<Option<SecretString>> {
        let v = self.secrets.get(server_id, kind)?;
        self.secret_flags
            .write()
            .insert(secrets::account(server_id, kind), v.is_some());
        Ok(v)
    }

    pub fn set_secret(
        &self,
        server_id: &str,
        kind: SecretKind,
        value: &SecretString,
    ) -> AppResult<()> {
        self.secrets.set(server_id, kind, value)?;
        self.secret_flags
            .write()
            .insert(secrets::account(server_id, kind), true);
        Ok(())
    }

    pub fn delete_secret(&self, server_id: &str, kind: SecretKind) -> AppResult<()> {
        self.session_secrets
            .write()
            .remove(&secrets::account(server_id, kind));
        self.secrets.delete(server_id, kind)?;
        self.secret_flags
            .write()
            .insert(secrets::account(server_id, kind), false);
        Ok(())
    }

    pub fn view(&self) -> ConfigView {
        let config = self.config();
        let secrets = config
            .servers
            .iter()
            .map(|s| SecretStatus {
                server_id: s.id.clone(),
                has_password: self.has_secret(&s.id, SecretKind::Password),
                has_passphrase: self.has_secret(&s.id, SecretKind::Passphrase),
            })
            .collect();
        ConfigView {
            config,
            error: self.config_error.read().clone(),
            path: self.paths.config_file.display().to_string(),
            secrets,
        }
    }

    /// Apply a mutation to a copy of the config, validate, persist, then swap.
    pub fn update_config<F>(&self, f: F) -> AppResult<Config>
    where
        F: FnOnce(&mut Config) -> AppResult<()>,
    {
        let mut guard = self.config.write();
        let mut next = guard.clone();
        f(&mut next)?;
        config::save(&self.paths.config_file, &next)?;
        self.pool.host_keys().set_system(system_known_hosts(&next));
        *guard = next.clone();
        *self.config_error.write() = None;
        Ok(next)
    }

    /// Re-read the config file; on error keep the current config and record the error.
    pub fn reload_config(&self) -> AppResult<()> {
        let current = self.config();
        let outcome = config::load_or_create(&self.paths.config_file, Some(current))?;
        *self.config.write() = outcome.config;
        *self.config_error.write() = outcome.error;
        Ok(())
    }
}

fn system_known_hosts(cfg: &Config) -> Option<PathBuf> {
    if cfg.settings.use_system_known_hosts {
        dirs::home_dir().map(|h| h.join(".ssh").join("known_hosts"))
    } else {
        None
    }
}

/// Notify the frontend about a config change and resync dependent subsystems.
pub fn emit_config(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        let _ = app.emit(events::CONFIG_UPDATE, state.view());
    }
    if app.try_state::<Arc<crate::monitor::Monitor>>().is_some() {
        crate::monitor::sync_servers(app);
        let mon = app.state::<Arc<crate::monitor::Monitor>>();
        mon.kick_context();
        mon.refresh_all(false);
    }
}
