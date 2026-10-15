//! Tauri IPC commands. Thin wrappers: validate input, call into modules, map errors.

use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, State};
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::secrets::{SecretKind, SecretString};
use crate::state::{AppState, ConfigView, emit_config};
use crate::storage::config::{self, ImportMode, ImportPreview, ServerConfig, Settings};

type Cmd<T> = Result<T, AppError>;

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
        secret_store: state.secrets.name().into(),
        platform: std::env::consts::OS.into(),
    }
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> ConfigView {
    state.view()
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
    state.update_config(|c| {
        c.settings = settings;
        Ok(())
    })?;
    emit_config(&app);
    Ok(state.view())
}

/// Create or update a server. `id` is immutable once created.
#[tauri::command]
pub fn upsert_server(
    app: AppHandle,
    state: State<'_, AppState>,
    server: ServerConfig,
    is_new: bool,
) -> Cmd<ConfigView> {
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
    emit_config(&app);
    Ok(state.view())
}

#[tauri::command]
pub fn delete_server(app: AppHandle, state: State<'_, AppState>, id: String) -> Cmd<ConfigView> {
    state.update_config(|c| {
        let before = c.servers.len();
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
pub fn set_secret(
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
    emit_config(&app);
    Ok(())
}

#[tauri::command]
pub fn delete_secret(
    app: AppHandle,
    state: State<'_, AppState>,
    server_id: String,
    kind: SecretKind,
) -> Cmd<()> {
    state.delete_secret(&server_id, kind)?;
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
