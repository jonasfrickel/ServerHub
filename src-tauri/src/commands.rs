//! Tauri IPC commands. Thin wrappers: validate input, call into modules, map errors.

use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::secrets::{SecretKind, SecretString};
use crate::ssh::host_keys::HostKeyEntry;
use crate::ssh::ssh_config::{self, SshHostEntry};
use crate::state::{AppState, ConfigView, emit_config};
use crate::storage::audit::{self, AuditAction, AuditEntry, AuditFilter};
use crate::storage::config::{self, ImportMode, ImportPreview, ServerConfig, Settings};

type Cmd<T> = Result<T, AppError>;

#[tauri::command]
pub async fn synchronize_config(
    state: State<'_, AppState>,
) -> Cmd<crate::config_sync::ConfigSyncResult> {
    let config = state.config();
    let data_dir = state.paths.data_dir.clone();
    let sync = state.config_sync.clone();
    tauri::async_runtime::spawn_blocking(move || sync.synchronize(&config, &data_dir))
        .await
        .map_err(|_| AppError::ConfigIo("Configuration synchronization failed.".into()))?
}

#[tauri::command]
pub async fn unlock_credentials(state: State<'_, AppState>) -> Cmd<bool> {
    let settings = state.config().settings;
    if !settings.require_device_auth {
        return Ok(true);
    }
    let reason = match settings.language {
        config::Language::En => "Access saved ServerHub credentials",
        config::Language::De => "Auf gespeicherte ServerHub-Zugangsdaten zugreifen",
    };
    state.device_auth.authenticate(reason.into()).await
}

#[tauri::command]
pub fn lock_credentials(state: State<'_, AppState>) {
    state.device_auth.lock();
    state.clear_cached_secrets();
}

#[tauri::command]
pub async fn unlock_vault(state: State<'_, AppState>) -> Cmd<bool> {
    let settings = state.config().settings;
    if settings.secret_provider != config::SecretProvider::Bitwarden {
        return Err(AppError::InvalidInput(
            "Select Bitwarden in Settings first.".into(),
        ));
    }
    state.secret_store();
    #[cfg(not(target_os = "macos"))]
    return Err(AppError::Platform(
        "Native vault unlocking requires macOS.".into(),
    ));
    #[cfg(target_os = "macos")]
    {
        let (message, cancel, unlock) = match settings.language {
            config::Language::En => ("Bitwarden master password", "Cancel", "Unlock"),
            config::Language::De => ("Bitwarden-Masterpasswort", "Abbrechen", "Entsperren"),
        };
        let script = crate::secrets::BitwardenStore::UNLOCK_SCRIPT;
        let output = crate::platform::run_command(
            "/usr/bin/osascript",
            &["-e", script, message, cancel, unlock],
            std::time::Duration::from_secs(300),
        )
        .await?;
        if output.status != 0 {
            return Ok(false);
        }
        let mut password = output.stdout;
        while password.ends_with(['\n', '\r']) {
            password.pop();
        }
        let password = SecretString::new(password);
        if password.is_empty() {
            return Ok(false);
        }
        let current = state.config().settings;
        if current.secret_provider != settings.secret_provider
            || current.bitwarden_cli != settings.bitwarden_cli
        {
            return Err(AppError::Cancelled);
        }
        let store = state.bitwarden.clone();
        tauri::async_runtime::spawn_blocking(move || store.unlock(&password))
            .await
            .map_err(|_| AppError::Secret("Vault unlock failed.".into()))??;
        state.clear_cached_secrets();
        Ok(true)
    }
}

#[tauri::command]
pub async fn lock_vault(state: State<'_, AppState>) -> Cmd<()> {
    let store = state.bitwarden.clone();
    tauri::async_runtime::spawn_blocking(move || store.lock())
        .await
        .map_err(|_| AppError::Secret("Vault lock failed.".into()))?;
    state.clear_cached_secrets();
    state.device_auth.lock();
    Ok(())
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct AppInfo {
    pub version: String,
    pub config_path: String,
    pub data_dir: String,
    pub log_dir: String,
    pub secret_store: String,
    pub platform: String,
}

#[tauri::command]
pub fn get_app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        config_path: state.paths.config_file.display().to_string(),
        data_dir: state.paths.data_dir.display().to_string(),
        log_dir: state.paths.log_dir.display().to_string(),
        secret_store: state.secret_store().name().into(),
        platform: std::env::consts::OS.into(),
    }
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> ConfigView {
    state.view()
}

/// Explicit user action only: checking stored credential presence may trigger
/// the macOS Keychain unlock/access prompt.
#[tauri::command]
pub async fn check_secret(
    app: AppHandle,
    state: State<'_, AppState>,
    server_id: String,
    kind: SecretKind,
) -> Cmd<bool> {
    state.server(&server_id)?;
    let store = state.secret_store();
    let lookup_id = server_id.clone();
    let present = tauri::async_runtime::spawn_blocking(move || store.has(&lookup_id, kind))
        .await
        .map_err(|_| AppError::Secret("Credential lookup failed.".into()))??;
    state.cache_secret_status(&server_id, kind, present);
    emit_config(&app);
    Ok(present)
}

#[tauri::command]
pub fn reload_config(app: AppHandle, state: State<'_, AppState>) -> Cmd<ConfigView> {
    state.reload_config()?;
    emit_config(&app);
    Ok(state.view())
}

#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Cmd<ConfigView> {
    let current = state.config().settings;
    if current.require_device_auth
        && (!settings.require_device_auth
            || current.secret_provider != settings.secret_provider
            || current.bitwarden_cli != settings.bitwarden_cli)
    {
        state.device_auth.ensure_unlocked()?;
    }
    crate::launcher::register(&app, &settings.launcher_shortcut)?;
    state.update_config(|c| {
        c.settings = settings;
        Ok(())
    })?;
    emit_config(&app);
    Ok(state.view())
}

#[tauri::command]
pub fn show_launcher(app: AppHandle) {
    crate::launcher::toggle(&app);
}

#[tauri::command]
pub fn show_main_window(app: AppHandle) {
    crate::tray::show_main(&app);
}

#[tauri::command]
pub fn upsert_link(
    app: AppHandle,
    state: State<'_, AppState>,
    link: config::Link,
    server_id: Option<String>,
    previous: Option<config::LinkLocation>,
) -> Cmd<ConfigView> {
    state.update_config(|config| {
        config::upsert_link(config, link, server_id.as_deref(), previous.as_ref())
    })?;
    emit_config(&app);
    Ok(state.view())
}

#[tauri::command]
pub fn delete_link(
    app: AppHandle,
    state: State<'_, AppState>,
    location: config::LinkLocation,
) -> Cmd<ConfigView> {
    state.update_config(|config| config::remove_link(config, &location))?;
    emit_config(&app);
    Ok(state.view())
}

/// Create or update a server. `id` is immutable once created.
#[tauri::command]
pub async fn upsert_server(
    app: AppHandle,
    state: State<'_, AppState>,
    server: ServerConfig,
    is_new: bool,
) -> Cmd<ConfigView> {
    let id = server.id.clone();
    state.update_config(|c| {
        let pos = c.servers.iter().position(|s| s.id == server.id);
        match (is_new, pos) {
            (true, Some(_)) => Err(AppError::InvalidInput(format!(
                "A server with id '{}' already exists.",
                server.id
            ))),
            (true, None) => {
                c.servers.push(server);
                Ok(())
            }
            (false, Some(i)) => {
                c.servers[i] = server;
                Ok(())
            }
            (false, None) => Err(AppError::NotFound(server.id.clone())),
        }
    })?;
    state.pool.reset(&id).await;
    emit_config(&app);
    Ok(state.view())
}

#[tauri::command]
pub async fn delete_server(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Cmd<ConfigView> {
    state.update_config(|c| {
        let before = c.servers.len();
        if let Some(server) = c.servers.iter().find(|server| server.id == id) {
            c.links.extend(server.links.iter().cloned());
        }
        c.servers.retain(|s| s.id != id);
        if c.servers.len() == before {
            return Err(AppError::NotFound(id.clone()));
        }
        if c.settings.home_network.probe_server.as_deref() == Some(id.as_str()) {
            c.settings.home_network.probe_server = None;
        }
        Ok(())
    })?;
    for kind in [SecretKind::Password, SecretKind::Passphrase] {
        if let Err(e) = state.delete_secret(&id, kind) {
            tracing::warn!(server = %id, "could not delete secret: {e}");
        }
    }
    state.pool.reset(&id).await;
    emit_config(&app);
    Ok(state.view())
}

#[tauri::command]
pub fn reorder_servers(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Cmd<ConfigView> {
    state.update_config(|c| {
        if ids.len() != c.servers.len() || !c.servers.iter().all(|s| ids.contains(&s.id)) {
            return Err(AppError::InvalidInput(
                "order must contain every server once".into(),
            ));
        }
        c.servers
            .sort_by_key(|s| ids.iter().position(|i| *i == s.id));
        Ok(())
    })?;
    emit_config(&app);
    Ok(state.view())
}

/// Store a password/passphrase in the secret store. The value is never returned.
#[tauri::command]
pub async fn set_secret(
    app: AppHandle,
    state: State<'_, AppState>,
    server_id: String,
    kind: SecretKind,
    value: SecretString,
) -> Cmd<()> {
    if !state.config().servers.iter().any(|s| s.id == server_id) {
        return Err(AppError::NotFound(server_id));
    }
    if value.is_empty() {
        return Err(AppError::InvalidInput(
            "The secret must not be empty.".into(),
        ));
    }
    state.set_secret(&server_id, kind, &value)?;
    state.db.audit(
        Some(&server_id),
        AuditAction::SecretSet,
        Some(kind_str(kind)),
        "ok",
        None,
    );
    state.pool.reset(&server_id).await;
    emit_config(&app);
    Ok(())
}

#[tauri::command]
pub async fn delete_secret(
    app: AppHandle,
    state: State<'_, AppState>,
    server_id: String,
    kind: SecretKind,
) -> Cmd<()> {
    state.delete_secret(&server_id, kind)?;
    state.db.audit(
        Some(&server_id),
        AuditAction::SecretDeleted,
        Some(kind_str(kind)),
        "ok",
        None,
    );
    state.pool.reset(&server_id).await;
    emit_config(&app);
    Ok(())
}

fn check_yaml_path(path: &str) -> AppResult<PathBuf> {
    let p = PathBuf::from(path);
    let ok_ext = p
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"));
    if !p.is_absolute() || !ok_ext {
        return Err(AppError::InvalidInput(
            "Please choose an absolute .yaml/.yml path.".into(),
        ));
    }
    Ok(p)
}

#[tauri::command]
pub fn export_config(state: State<'_, AppState>, path: String) -> Cmd<()> {
    let p = check_yaml_path(&path)?;
    config::write_atomic(&p, &config::to_yaml(&state.config())?)
}

fn read_import(path: &str) -> AppResult<config::Config> {
    let p = check_yaml_path(path)?;
    let meta = std::fs::metadata(&p)?;
    if meta.len() > 1024 * 1024 {
        return Err(AppError::InvalidInput("The file is too large.".into()));
    }
    config::parse(&std::fs::read_to_string(&p)?)
}

#[tauri::command]
pub fn import_preview(
    state: State<'_, AppState>,
    path: String,
    mode: ImportMode,
) -> Cmd<ImportPreview> {
    let incoming = read_import(&path)?;
    Ok(config::preview_import(&state.config(), &incoming, mode))
}

#[tauri::command]
pub fn import_apply(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    mode: ImportMode,
) -> Cmd<ConfigView> {
    let incoming = read_import(&path)?;
    state.update_config(|c| {
        *c = config::apply_import(c, &incoming, mode);
        Ok(())
    })?;
    emit_config(&app);
    Ok(state.view())
}

#[tauri::command]
pub async fn detect_gateway_mac(state: State<'_, AppState>) -> Cmd<Option<String>> {
    Ok(state.platform.gateway_mac().await)
}

fn kind_str(k: SecretKind) -> &'static str {
    match k {
        SecretKind::Password => "password",
        SecretKind::Passphrase => "passphrase",
    }
}

// ---------------------------------------------------------------------------
// SSH core
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ConnectionTest {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub remote: String,
}

/// Connect (user-initiated) and run `uname -srm` to verify the connection.
#[tauri::command]
pub async fn test_connection(state: State<'_, AppState>, server_id: String) -> Cmd<ConnectionTest> {
    let conn = state.connect(&server_id, true).await?;
    let out = conn
        .exec("uname -srm", std::time::Duration::from_secs(10))
        .await;
    let (result, code) = match &out {
        Ok(o) => ("ok", o.exit_status.map(|c| c as i32)),
        Err(_) => ("error", None),
    };
    state.db.audit(
        Some(&server_id),
        AuditAction::Command,
        Some("uname -srm (connection test)"),
        result,
        code,
    );
    let out = out?;
    Ok(ConnectionTest {
        host: conn.target.host.clone(),
        port: conn.target.port,
        user: conn.target.user.clone(),
        remote: out.stdout.trim().to_string(),
    })
}

/// Trust the host key that was just presented (TOFU). The fingerprint shown to
/// the user must match the pending key, so the frontend cannot inject a key.
#[tauri::command]
pub async fn trust_host_key(
    state: State<'_, AppState>,
    server_id: Option<String>,
    host: String,
    port: u16,
    fingerprint: String,
) -> Cmd<()> {
    state.pool.trust_pending(&host, port, &fingerprint)?;
    state.db.audit(
        server_id.as_deref(),
        AuditAction::HostKeyTrusted,
        Some(&format!("{host}:{port} {fingerprint}")),
        "ok",
        None,
    );
    match server_id {
        Some(id) => state.pool.reset(&id).await,
        None => state.pool.reset_all().await,
    }
    Ok(())
}

#[tauri::command]
pub async fn remove_host_key(state: State<'_, AppState>, host: String, port: u16) -> Cmd<usize> {
    let n = state.pool.host_keys().remove(&host, port)?;
    state.db.audit(
        None,
        AuditAction::HostKeyRemoved,
        Some(&format!("{host}:{port} ({n} key(s))")),
        "ok",
        None,
    );
    state.pool.reset_all().await;
    Ok(n)
}

#[tauri::command]
pub fn list_host_keys(state: State<'_, AppState>) -> Cmd<Vec<HostKeyEntry>> {
    state.pool.host_keys().list()
}

/// Provide a password or key passphrase after a prompt. With `remember` it is
/// stored in the Keychain, otherwise only kept in memory for this app run.
/// Passphrases are verified locally against the key file first.
#[tauri::command]
pub async fn provide_secret(
    app: AppHandle,
    state: State<'_, AppState>,
    server_id: String,
    kind: SecretKind,
    value: SecretString,
    remember: bool,
) -> Cmd<()> {
    let server = state.server(&server_id)?;
    if value.is_empty() {
        return Err(AppError::InvalidInput(
            "The secret must not be empty.".into(),
        ));
    }
    if kind == SecretKind::Passphrase {
        let path = server
            .key_path
            .as_deref()
            .ok_or_else(|| AppError::InvalidInput("No key path configured.".into()))?;
        crate::ssh::auth::load_private_key(
            &crate::ssh::auth::resolve_key_path(path),
            Some(&value),
        )?;
    }
    if remember {
        state.set_secret(&server_id, kind, &value)?;
        state.db.audit(
            Some(&server_id),
            AuditAction::SecretSet,
            Some(kind_str(kind)),
            "ok",
            None,
        );
        emit_config(&app);
    } else {
        state.set_session_secret(&server_id, kind, value);
    }
    state.pool.reset(&server_id).await;
    Ok(())
}

#[tauri::command]
pub fn list_ssh_hosts(state: State<'_, AppState>) -> Cmd<Vec<SshHostEntry>> {
    let Some(path) = ssh_config::default_path() else {
        return Ok(vec![]);
    };
    let linked: std::collections::HashSet<String> = state
        .config()
        .servers
        .iter()
        .filter_map(|s| s.linked.as_ref().map(|l| l.host_alias.clone()))
        .collect();
    Ok(ssh_config::read_hosts(&path)
        .into_iter()
        .map(|mut e| {
            e.imported = linked.contains(&e.alias);
            e
        })
        .collect())
}

#[tauri::command]
pub fn import_ssh_hosts(
    app: AppHandle,
    state: State<'_, AppState>,
    aliases: Vec<String>,
) -> Cmd<ConfigView> {
    let path =
        ssh_config::default_path().ok_or_else(|| AppError::NotFound("~/.ssh/config".into()))?;
    let entries = ssh_config::read_hosts(&path);
    let mut skipped = Vec::new();
    let mut added = Vec::new();
    state.update_config(|c| {
        for alias in &aliases {
            let Some(e) = entries.iter().find(|e| &e.alias == alias) else {
                continue;
            };
            if c.servers
                .iter()
                .any(|s| s.linked.as_ref().is_some_and(|l| &l.host_alias == alias))
            {
                continue;
            }
            let ids = c.servers.iter().map(|s| s.id.clone()).collect();
            match ssh_config::to_server(e, &ids) {
                Some(s) => {
                    added.push(s.id.clone());
                    c.servers.push(s);
                }
                None => skipped.push(alias.clone()),
            }
        }
        Ok(())
    })?;
    state.db.audit(
        None,
        AuditAction::SshImport,
        Some(&format!(
            "imported: {}; skipped: {}",
            added.join(", "),
            skipped.join(", ")
        )),
        "ok",
        None,
    );
    emit_config(&app);
    Ok(state.view())
}

// ---------------------------------------------------------------------------
// Audit log
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn audit_query(state: State<'_, AppState>, filter: AuditFilter) -> Cmd<Vec<AuditEntry>> {
    state.db.audit_query(&filter)
}

#[tauri::command]
pub fn audit_export(state: State<'_, AppState>, path: String, filter: AuditFilter) -> Cmd<usize> {
    let p = PathBuf::from(&path);
    let ok_ext = p
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    if !p.is_absolute() || !ok_ext {
        return Err(AppError::InvalidInput(
            "Please choose an absolute .csv path.".into(),
        ));
    }
    let entries = state.db.audit_query(&AuditFilter {
        limit: Some(100_000),
        ..filter
    })?;
    audit::write_csv(&p, &entries)?;
    Ok(entries.len())
}

#[tauri::command]
pub fn audit_clear(state: State<'_, AppState>) -> Cmd<usize> {
    state.db.audit_clear()
}

// ---------------------------------------------------------------------------
// Monitoring
// ---------------------------------------------------------------------------

type MonitorState<'a> = State<'a, std::sync::Arc<crate::monitor::Monitor>>;

#[tauri::command]
pub fn monitor_snapshot(
    state: State<'_, AppState>,
    mon: MonitorState<'_>,
) -> crate::monitor::MonitorSnapshot {
    mon.snapshot(state.network_context())
}

/// "Refresh now". `force` also retries after auth/host-key blocks.
#[tauri::command]
pub async fn refresh_server(
    state: State<'_, AppState>,
    mon: MonitorState<'_>,
    server_id: String,
    force: bool,
) -> Cmd<()> {
    if force {
        state.pool.reset(&server_id).await;
    }
    mon.refresh(&server_id, force);
    Ok(())
}

#[tauri::command]
pub fn refresh_all(mon: MonitorState<'_>) {
    mon.kick_context();
    mon.refresh_all(false);
}

#[tauri::command]
pub fn set_visibility(mon: MonitorState<'_>, visibility: crate::monitor::Visibility) {
    mon.set_visibility(visibility);
}

#[tauri::command]
pub fn get_history(
    state: State<'_, AppState>,
    server_id: String,
    metrics: Vec<String>,
    range_s: i64,
) -> Cmd<Vec<crate::storage::history::Series>> {
    if !(60..=7 * 86_400).contains(&range_s) {
        return Err(AppError::InvalidInput("invalid range".into()));
    }
    let metrics: Vec<String> = metrics
        .into_iter()
        .filter(|m| crate::storage::history::METRICS.contains(&m.as_str()))
        .collect();
    state
        .db
        .history(&server_id, &metrics, range_s, crate::storage::db::now_ms())
}

#[tauri::command]
pub fn clear_history(state: State<'_, AppState>, server_id: Option<String>) -> Cmd<usize> {
    let n = state.db.clear_samples(server_id.as_deref())?;
    state.db.audit(
        server_id.as_deref(),
        AuditAction::HistoryCleared,
        Some(&format!("{n} samples")),
        "ok",
        None,
    );
    Ok(n)
}

// ---------------------------------------------------------------------------
// Terminal
// ---------------------------------------------------------------------------

use crate::ssh::pty::{TerminalEvent, TerminalInfo};
use crate::ssh::sftp::{self as sftp_ops, SftpEntry, TransferEvent};
use tauri::ipc::Channel;

#[tauri::command]
pub async fn terminal_open(
    state: State<'_, AppState>,
    server_id: String,
    cols: u32,
    rows: u32,
    on_event: Channel<TerminalEvent>,
) -> Cmd<TerminalInfo> {
    let conn = state.connect(&server_id, true).await?;
    let db = state.db.clone();
    let sid = server_id.clone();
    let target = format!(
        "{}@{}:{}",
        conn.target.user, conn.target.host, conn.target.port
    );
    let target_close = target.clone();
    let info = state
        .terminals
        .open(
            &server_id,
            conn,
            cols,
            rows,
            move |ev| {
                let _ = on_event.send(ev);
            },
            Box::new(move |code| {
                db.audit(
                    Some(&sid),
                    AuditAction::TerminalClose,
                    Some(&format!("shell {target_close}")),
                    "ok",
                    code.map(|c| c as i32),
                );
            }),
        )
        .await;
    let (result, detail) = match &info {
        Ok(i) => ("ok", format!("shell #{} {target}", i.number)),
        Err(e) => ("error", format!("shell {target}: {e}")),
    };
    state.db.audit(
        Some(&server_id),
        AuditAction::TerminalOpen,
        Some(&detail),
        result,
        None,
    );
    info
}

#[tauri::command]
pub fn terminal_write(state: State<'_, AppState>, session_id: String, data: String) -> Cmd<()> {
    state.terminals.write(&session_id, data.as_bytes())
}

#[tauri::command]
pub fn terminal_resize(
    state: State<'_, AppState>,
    session_id: String,
    cols: u32,
    rows: u32,
) -> Cmd<()> {
    if cols == 0 || rows == 0 || cols > 1000 || rows > 1000 {
        return Err(AppError::InvalidInput("invalid terminal size".into()));
    }
    state.terminals.resize(&session_id, cols, rows)
}

#[tauri::command]
pub fn terminal_close(state: State<'_, AppState>, session_id: String) -> Cmd<()> {
    state.terminals.close(&session_id)
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ExternalLaunch {
    /// Password servers: the password must be typed manually in the terminal.
    pub password_note: bool,
    pub command: String,
}

#[tauri::command]
pub async fn open_external(
    state: State<'_, AppState>,
    server_id: String,
    app: Option<config::ExternalTerminal>,
) -> Cmd<ExternalLaunch> {
    let server = state.server(&server_id)?;
    let target = state.target_for(&server)?;
    let argv = crate::ssh::external_ssh_argv(&server, &target)?;
    let kind = app.unwrap_or(state.config.read().settings.external_terminal);
    let res = state.platform.launch_terminal(kind, &argv).await;
    let command = crate::platform::shell_join(&argv);
    state.db.audit(
        Some(&server_id),
        AuditAction::ExternalTerminal,
        Some(&format!("{kind:?}: {command}")),
        if res.is_ok() { "ok" } else { "error" },
        None,
    );
    res?;
    Ok(ExternalLaunch {
        password_note: server.auth == config::AuthKind::Password,
        command,
    })
}

// ---------------------------------------------------------------------------
// SFTP
// ---------------------------------------------------------------------------

async fn sftp_session(
    state: &AppState,
    server_id: &str,
) -> AppResult<std::sync::Arc<russh_sftp::client::SftpSession>> {
    let conn = state.connect(server_id, true).await?;
    state.sftp.session(server_id, &conn).await
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SftpListing {
    pub path: String,
    pub entries: Vec<SftpEntry>,
}

#[tauri::command]
pub async fn sftp_list(
    state: State<'_, AppState>,
    server_id: String,
    path: Option<String>,
) -> Cmd<SftpListing> {
    let s = sftp_session(&state, &server_id).await?;
    let dir = match path.filter(|p| !p.is_empty()) {
        Some(p) => p,
        None => sftp_ops::home(&s).await?,
    };
    let (path, entries) = sftp_ops::list(&s, &dir).await?;
    Ok(SftpListing { path, entries })
}

fn audit_result<T>(
    state: &AppState,
    server_id: &str,
    action: AuditAction,
    detail: &str,
    r: &AppResult<T>,
) {
    let result = match r {
        Ok(_) => "ok".to_string(),
        Err(e) => format!("error: {e}"),
    };
    state
        .db
        .audit(Some(server_id), action, Some(detail), &result, None);
}

#[tauri::command]
pub async fn sftp_mkdir(
    state: State<'_, AppState>,
    server_id: String,
    dir: String,
    name: String,
) -> Cmd<String> {
    let s = sftp_session(&state, &server_id).await?;
    let r = sftp_ops::mkdir(&s, &dir, &name).await;
    audit_result(
        &state,
        &server_id,
        AuditAction::SftpMkdir,
        &sftp_ops::join_remote(&dir, &name),
        &r,
    );
    r
}

#[tauri::command]
pub async fn sftp_rename(
    state: State<'_, AppState>,
    server_id: String,
    path: String,
    new_name: String,
) -> Cmd<String> {
    let s = sftp_session(&state, &server_id).await?;
    let r = sftp_ops::rename(&s, &path, &new_name).await;
    audit_result(
        &state,
        &server_id,
        AuditAction::SftpRename,
        &format!("{path} → {new_name}"),
        &r,
    );
    r
}

/// Delete a remote file or directory (recursive). The UI must confirm first.
#[tauri::command]
pub async fn sftp_delete(
    state: State<'_, AppState>,
    server_id: String,
    path: String,
) -> Cmd<usize> {
    let s = sftp_session(&state, &server_id).await?;
    let r = sftp_ops::delete(&s, &path).await;
    let detail = match &r {
        Ok(n) => format!("{path} ({n} entries)"),
        Err(_) => path.clone(),
    };
    audit_result(&state, &server_id, AuditAction::SftpDelete, &detail, &r);
    r
}

/// Start an upload. Returns the transfer id; progress arrives on `on_event`.
/// Without `overwrite`, an existing remote file yields a `file_exists` error
/// so the UI can ask for confirmation.
#[tauri::command]
pub async fn sftp_upload(
    state: State<'_, AppState>,
    server_id: String,
    local_path: String,
    remote_dir: String,
    overwrite: bool,
    on_event: Channel<TransferEvent>,
) -> Cmd<String> {
    let local = PathBuf::from(&local_path);
    if !local.is_absolute() || !local.is_file() {
        return Err(AppError::InvalidInput(
            "Only regular files can be uploaded.".into(),
        ));
    }
    let name = local
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| AppError::InvalidInput("invalid file".into()))?;
    sftp_ops::validate_name(&name)?;
    let remote = sftp_ops::join_remote(&remote_dir, &name);
    let s = sftp_session(&state, &server_id).await?;
    if !overwrite && sftp_ops::exists(&s, &remote).await? {
        return Err(AppError::FileExists(remote));
    }
    let (id, cancel) = state.sftp.register_transfer();
    let mgr = state.sftp.clone();
    let db = state.db.clone();
    let tid = id.clone();
    tauri::async_runtime::spawn(async move {
        let progress = |ev: TransferEvent| {
            let _ = on_event.send(ev);
        };
        let r = sftp_ops::upload(&s, &local, &remote, overwrite, &cancel, &progress).await;
        let (result, ev) = match &r {
            Ok(n) => ("ok".to_string(), TransferEvent::Done { bytes: *n as f64 }),
            Err(AppError::Cancelled) => ("cancelled".to_string(), TransferEvent::Cancelled),
            Err(e) => (
                format!("error: {e}"),
                TransferEvent::Error {
                    message: crate::error::UserError::from(e).message,
                },
            ),
        };
        let detail = format!(
            "{} → {remote}{}",
            local.display(),
            if overwrite { " (overwrite)" } else { "" }
        );
        db.audit(
            Some(&server_id),
            AuditAction::SftpUpload,
            Some(&detail),
            &result,
            None,
        );
        progress(ev);
        mgr.finish_transfer(&tid);
    });
    Ok(id)
}

/// Start a download into `local_dir` (default `~/Downloads`); never overwrites local files.
#[tauri::command]
pub async fn sftp_download(
    state: State<'_, AppState>,
    server_id: String,
    remote_path: String,
    local_dir: Option<String>,
    on_event: Channel<TransferEvent>,
) -> Cmd<String> {
    let dir = match local_dir {
        Some(d) => PathBuf::from(d),
        None => {
            dirs::download_dir().ok_or_else(|| AppError::NotFound("Downloads folder".into()))?
        }
    };
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(AppError::InvalidInput(
            "Please choose an existing folder.".into(),
        ));
    }
    let name = remote_path.rsplit('/').next().unwrap_or("").to_string();
    let local = sftp_ops::unique_local_path(&dir, &name)?;
    let s = sftp_session(&state, &server_id).await?;
    let (id, cancel) = state.sftp.register_transfer();
    let mgr = state.sftp.clone();
    let db = state.db.clone();
    let tid = id.clone();
    tauri::async_runtime::spawn(async move {
        let progress = |ev: TransferEvent| {
            let _ = on_event.send(ev);
        };
        let r = sftp_ops::download(&s, &remote_path, &local, &cancel, &progress).await;
        let (result, ev) = match &r {
            Ok(n) => ("ok".to_string(), TransferEvent::Done { bytes: *n as f64 }),
            Err(AppError::Cancelled) => ("cancelled".to_string(), TransferEvent::Cancelled),
            Err(e) => (
                format!("error: {e}"),
                TransferEvent::Error {
                    message: crate::error::UserError::from(e).message,
                },
            ),
        };
        db.audit(
            Some(&server_id),
            AuditAction::SftpDownload,
            Some(&format!("{remote_path} → {}", local.display())),
            &result,
            None,
        );
        progress(ev);
        mgr.finish_transfer(&tid);
    });
    Ok(id)
}

#[tauri::command]
pub fn sftp_cancel(state: State<'_, AppState>, transfer_id: String) -> bool {
    state.sftp.cancel(&transfer_id)
}

#[tauri::command]
pub async fn sftp_drag_out(
    window: tauri::WebviewWindow,
    server_id: String,
    remote_path: String,
    is_directory: Option<bool>,
    on_event: Channel<TransferEvent>,
) -> Cmd<String> {
    crate::ssh::drag::start(
        window,
        server_id,
        remote_path,
        is_directory.unwrap_or(false),
        on_event,
    )
    .await
}

#[tauri::command]
pub fn list_alerts(state: State<'_, AppState>) -> Cmd<Vec<crate::storage::alerts::AlertRecord>> {
    state.db.list_alerts(1000)
}

#[tauri::command]
pub fn clear_alerts(state: State<'_, AppState>) -> Cmd<usize> {
    state.db.clear_alerts()
}

#[tauri::command]
pub async fn wireguard_status(state: State<'_, AppState>) -> Cmd<crate::wireguard::TunnelState> {
    let cfg = state.config();
    Ok(crate::wireguard::status(state.platform.as_ref(), &cfg.settings.wireguard).await)
}

#[tauri::command]
pub async fn wireguard_set(
    app: AppHandle,
    state: State<'_, AppState>,
    up: bool,
) -> Cmd<crate::wireguard::TunnelState> {
    let cfg = state.config();
    let result = crate::wireguard::set(state.platform.as_ref(), &cfg.settings.wireguard, up).await;
    state.db.audit(
        None,
        if up {
            AuditAction::WireguardUp
        } else {
            AuditAction::WireguardDown
        },
        result.as_ref().ok().map(String::as_str),
        if result.is_ok() { "ok" } else { "error" },
        None,
    );
    result?;
    let monitor = app.state::<std::sync::Arc<crate::monitor::Monitor>>();
    monitor.kick_context();
    monitor.refresh_all(false);
    Ok(crate::wireguard::status(state.platform.as_ref(), &cfg.settings.wireguard).await)
}
