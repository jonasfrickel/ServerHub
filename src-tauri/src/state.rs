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
        if cfg!(debug_assertions)
            && let Some(home) = std::env::var_os("SERVERHUB_HOME").filter(|v| !v.is_empty())
        {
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
    pub bitwarden: Arc<crate::secrets::BitwardenStore>,
    pub device_auth: Arc<crate::secrets::DeviceAuth>,
    pub config_sync: Arc<crate::config_sync::ConfigSync>,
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
    /// None means "not checked this run"; querying Keychain can show an OS prompt.
    pub has_password: Option<bool>,
    pub has_passphrase: Option<bool>,
}

impl AppState {
    fn validate_loopback_config(config: &Config) -> AppResult<()> {
        if config.settings.secret_provider == config::SecretProvider::Bitwarden
            || config.settings.require_device_auth
            || config.settings.config_sync_dir.is_some()
            || config.settings.wireguard.conf_path.is_some()
            || (!config.settings.wireguard.check_host.is_empty()
                && !config
                    .settings
                    .wireguard
                    .check_host
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback()))
        {
            return Err(AppError::ConfigInvalid(
                "Isolated development profiles cannot control a real VPN.".into(),
            ));
        }
        for server in &config.servers {
            if server.addresses.iter().any(|address| {
                !address
                    .host
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
            }) {
                return Err(AppError::ConfigInvalid(
                    "Isolated development profiles accept only loopback server addresses.".into(),
                ));
            }
            for check in &server.http_checks {
                for url in [&check.url, &check.lan_url, &check.public_url]
                    .into_iter()
                    .flatten()
                {
                    let local = reqwest::Url::parse(url)
                        .ok()
                        .and_then(|url| url.host_str()?.parse::<std::net::IpAddr>().ok())
                        .is_some_and(|ip| ip.is_loopback());
                    if !local {
                        return Err(AppError::ConfigInvalid(
                            "Isolated development profiles accept only loopback HTTP checks."
                                .into(),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn ensure_isolated(config: &Config) -> AppResult<()> {
        if cfg!(debug_assertions) && std::env::var_os("SERVERHUB_HOME").is_some() {
            Self::validate_loopback_config(config)
        } else {
            Ok(())
        }
    }

    pub fn new(
        paths: AppPaths,
        secrets: Arc<dyn SecretStore>,
        platform: Arc<dyn Platform>,
    ) -> AppResult<Self> {
        std::fs::create_dir_all(&paths.data_dir)?;
        let outcome = config::load_or_create(&paths.config_file, None)?;
        Self::ensure_isolated(&outcome.config)?;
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
            bitwarden: Arc::new(crate::secrets::BitwardenStore::default()),
            device_auth: Arc::default(),
            config_sync: Arc::default(),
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

    pub fn secret_store(&self) -> Arc<dyn SecretStore> {
        let settings = self.config.read().settings.clone();
        let store: Arc<dyn SecretStore> = match settings.secret_provider {
            config::SecretProvider::Keychain => self.secrets.clone(),
            config::SecretProvider::Bitwarden => {
                self.bitwarden
                    .configure(std::path::Path::new(&settings.bitwarden_cli));
                self.bitwarden.clone()
            }
        };
        if settings.require_device_auth {
            self.device_auth.guard(store)
        } else {
            store
        }
    }

    pub fn clear_cached_secrets(&self) {
        self.session_secrets.write().clear();
        self.secret_flags.write().clear();
    }

    /// Secret lookup for an explicit connection: session cache first, then
    /// Keychain. Cache a successful Keychain read for background reconnects.
    pub fn lookup_secret(
        &self,
        server_id: &str,
        kind: SecretKind,
    ) -> AppResult<Option<SecretString>> {
        if self.config.read().settings.require_device_auth {
            self.device_auth.ensure_unlocked()?;
        }
        if let Some(s) = self
            .session_secrets
            .read()
            .get(&secrets::account(server_id, kind))
        {
            return Ok(Some(s.clone()));
        }
        let secret = self.get_secret(server_id, kind)?;
        if let Some(value) = &secret {
            self.set_session_secret(server_id, kind, value.clone());
        }
        Ok(secret)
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

    /// User-initiated connections bypass backoff, but not rejected/interrupted auth.
    pub async fn connect(&self, server_id: &str, force: bool) -> AppResult<Arc<Connection>> {
        let server = self.server(server_id)?;
        let target = self.target_for(&server)?;
        self.pool
            .get(server_id, target, force, || {
                crate::ssh::build_auth(&server, |k| {
                    // Background polling never unlocks Keychain, including on
                    // reconnect. A user-initiated connect reads it once, then
                    // the in-memory session cache is used for later polls.
                    if !force
                        && self
                            .session_secrets
                            .read()
                            .get(&secrets::account(&server.id, k))
                            .is_none()
                    {
                        return Ok(None);
                    }
                    self.lookup_secret(&server.id, k)
                })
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
        let v = self.secret_store().has(server_id, kind).unwrap_or(false);
        self.secret_flags.write().insert(key, v);
        v
    }

    pub fn cached_secret_status(&self, server_id: &str, kind: SecretKind) -> Option<bool> {
        self.secret_flags
            .read()
            .get(&secrets::account(server_id, kind))
            .copied()
    }

    pub fn cache_secret_status(&self, server_id: &str, kind: SecretKind, present: bool) {
        self.secret_flags
            .write()
            .insert(secrets::account(server_id, kind), present);
    }

    pub fn get_secret(&self, server_id: &str, kind: SecretKind) -> AppResult<Option<SecretString>> {
        let v = self.secret_store().get(server_id, kind)?;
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
        self.secret_store().set(server_id, kind, value)?;
        self.set_session_secret(server_id, kind, value.clone());
        self.secret_flags
            .write()
            .insert(secrets::account(server_id, kind), true);
        Ok(())
    }

    pub fn delete_secret(&self, server_id: &str, kind: SecretKind) -> AppResult<()> {
        self.session_secrets
            .write()
            .remove(&secrets::account(server_id, kind));
        self.secret_store().delete(server_id, kind)?;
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
                has_password: self.cached_secret_status(&s.id, SecretKind::Password),
                has_passphrase: self.cached_secret_status(&s.id, SecretKind::Passphrase),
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
        Self::ensure_isolated(&next)?;
        config::save(&self.paths.config_file, &next)?;
        if guard.settings.secret_provider != next.settings.secret_provider
            || guard.settings.bitwarden_cli != next.settings.bitwarden_cli
            || guard.settings.require_device_auth != next.settings.require_device_auth
        {
            self.clear_cached_secrets();
            self.bitwarden.lock();
            self.device_auth.lock();
        }
        self.pool.host_keys().set_system(system_known_hosts(&next));
        *guard = next.clone();
        *self.config_error.write() = None;
        Ok(next)
    }

    /// Re-read the config file; on error keep the current config and record the error.
    pub fn reload_config(&self) -> AppResult<()> {
        let current = self.config();
        let outcome = config::load_or_create(&self.paths.config_file, Some(current.clone()))?;
        Self::ensure_isolated(&outcome.config)?;
        if current.settings.secret_provider != outcome.config.settings.secret_provider
            || current.settings.bitwarden_cli != outcome.config.settings.bitwarden_cli
            || current.settings.require_device_auth != outcome.config.settings.require_device_auth
        {
            self.clear_cached_secrets();
            self.bitwarden.lock();
            self.device_auth.lock();
        }
        *self.config.write() = outcome.config;
        *self.config_error.write() = outcome.error;
        Ok(())
    }
}

fn system_known_hosts(cfg: &Config) -> Option<PathBuf> {
    if cfg!(debug_assertions) && std::env::var_os("SERVERHUB_HOME").is_some() {
        None
    } else if cfg.settings.use_system_known_hosts {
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
    crate::tray::refresh(app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::MockPlatform;
    use crate::secrets::SecretKind;

    #[test]
    fn changing_secret_provider_discards_cached_credentials() {
        let directory = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_dirs(
            directory.path().join("config"),
            directory.path().join("data"),
            directory.path().join("logs"),
        );
        let state = AppState::new(
            paths,
            Arc::new(crate::secrets::MemoryStore::default()),
            Arc::new(MockPlatform::default()),
        )
        .unwrap();
        state.set_session_secret(
            "pi",
            SecretKind::Password,
            SecretString::new("FAKE-CACHED".into()),
        );
        state
            .update_config(|config| {
                config.settings.secret_provider = config::SecretProvider::Bitwarden;
                Ok(())
            })
            .unwrap();
        assert!(matches!(
            state.lookup_secret("pi", SecretKind::Password),
            Err(AppError::VaultLocked)
        ));
        assert_eq!(state.secret_store().name(), "bitwarden");
        let yaml = config::to_yaml(&state.config()).unwrap();
        assert!(!yaml.contains("FAKE-CACHED"));
        assert!(!yaml.contains("BW_SESSION"));
    }

    #[test]
    fn device_authentication_cannot_be_bypassed_by_session_cache() {
        let directory = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_dirs(
            directory.path().join("config"),
            directory.path().join("data"),
            directory.path().join("logs"),
        );
        let state = AppState::new(
            paths,
            Arc::new(crate::secrets::MemoryStore::default()),
            Arc::new(MockPlatform::default()),
        )
        .unwrap();
        state
            .update_config(|config| {
                config.settings.require_device_auth = true;
                Ok(())
            })
            .unwrap();
        state.set_session_secret(
            "pi",
            SecretKind::Password,
            SecretString::new("FAKE-CACHED".into()),
        );
        assert!(matches!(
            state.lookup_secret("pi", SecretKind::Password),
            Err(AppError::DeviceAuthRequired)
        ));
        assert!(matches!(
            state.get_secret("pi", SecretKind::Password),
            Err(AppError::DeviceAuthRequired)
        ));
    }

    struct PromptingStore;

    impl SecretStore for PromptingStore {
        fn name(&self) -> &'static str {
            "prompting-test"
        }
        fn get(&self, _: &str, _: SecretKind) -> AppResult<Option<SecretString>> {
            panic!("view must not query the Keychain")
        }
        fn set(&self, _: &str, _: SecretKind, _: &SecretString) -> AppResult<()> {
            Ok(())
        }
        fn delete(&self, _: &str, _: SecretKind) -> AppResult<()> {
            Ok(())
        }
    }

    #[test]
    fn config_view_never_queries_secret_store() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().to_path_buf();
        let paths = AppPaths::from_dirs(base.clone(), base.clone(), base.join("logs"));
        let state = AppState::new(
            paths,
            Arc::new(PromptingStore),
            Arc::new(MockPlatform::default()),
        )
        .unwrap();
        state
            .update_config(|cfg| {
                cfg.servers = config::parse(include_str!("../../config.example.yaml"))?.servers;
                Ok(())
            })
            .unwrap();
        let view = state.view();
        assert_eq!(view.secrets.len(), 2);
        assert!(view.secrets.iter().all(|s| s.has_password.is_none()));
        state.cache_secret_status("pi", SecretKind::Passphrase, true);
        assert_eq!(state.view().secrets[0].has_passphrase, Some(true));
    }

    #[test]
    fn session_password_never_queries_unavailable_keychain() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().to_path_buf();
        let paths = AppPaths::from_dirs(base.clone(), base.clone(), base.join("logs"));
        let state = AppState::new(
            paths,
            Arc::new(PromptingStore),
            Arc::new(MockPlatform::default()),
        )
        .unwrap();
        state.set_session_secret(
            "pi",
            SecretKind::Password,
            SecretString::new("FAKE-PASSWORD-FOR-TESTING".into()),
        );
        assert_eq!(
            state
                .lookup_secret("pi", SecretKind::Password)
                .unwrap()
                .unwrap()
                .expose(),
            "FAKE-PASSWORD-FOR-TESTING"
        );
        assert!(
            state
                .cached_secret_status("pi", SecretKind::Password)
                .is_none()
        );
    }

    #[test]
    fn isolated_profile_rejects_non_loopback_servers_and_checks() {
        let mut cfg = config::Config::default();
        let mut server = config::parse(include_str!("../../config.example.yaml"))
            .unwrap()
            .servers[0]
            .clone();
        server.addresses = vec![config::Address {
            kind: config::AddressType::Public,
            host: "127.0.0.1".into(),
        }];
        server.http_checks.clear();
        cfg.servers.push(server);
        assert!(AppState::validate_loopback_config(&cfg).is_ok());
        cfg.servers[0].addresses[0].host = "192.0.2.1".into();
        assert!(AppState::validate_loopback_config(&cfg).is_err());
        cfg.servers[0].addresses[0].host = "127.0.0.1".into();
        cfg.servers[0].http_checks.push(config::HttpCheck {
            name: "remote".into(),
            url: Some("https://example.com".into()),
            lan_url: None,
            public_url: None,
            expect: vec![],
            timeout_s: 5,
            ignore_tls_errors: false,
            cert_warn_days: None,
        });
        assert!(AppState::validate_loopback_config(&cfg).is_err());
    }
}
