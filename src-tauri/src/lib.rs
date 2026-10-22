//! ServerHub backend.

pub mod checks;
pub mod collectors;
pub mod commands;
pub mod config_sync;
pub mod error;
pub mod i18n;
pub mod launcher;
pub mod logging;
pub mod monitor;
pub mod network_context;
pub mod notify;
pub mod platform;
pub mod secrets;
pub mod ssh;
pub mod state;
pub mod storage;
pub mod tray;
pub mod wireguard;

use std::sync::Arc;

use tauri::Manager;

use crate::state::{AppPaths, AppState};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let launch_launcher = launcher::requested(&std::env::args().collect::<Vec<_>>());
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if launcher::requested(&argv) {
                launcher::show(app);
                return;
            }
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                api.prevent_close();
                let _ = window.hide();
            }
            tauri::WindowEvent::CloseRequested { api, .. }
                if matches!(window.label(), "launcher" | "tray-panel") =>
            {
                api.prevent_close();
                let _ = window.hide();
            }
            tauri::WindowEvent::Focused(false)
                if matches!(window.label(), "launcher" | "tray-panel") =>
            {
                let _ = window.hide();
            }
            _ => {}
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let paths = AppPaths::resolve(&handle)?;
            let guard = logging::init(&paths.log_dir);
            app.manage(LogGuard(guard));
            tracing::info!(version = env!("CARGO_PKG_VERSION"), "ServerHub starting");

            let secrets: Arc<dyn secrets::SecretStore> = Arc::from(secrets::platform_default()?);
            let platform = platform::platform_default();
            let state = AppState::new(paths, secrets, platform)?;
            app.manage(state);
            app.manage(Arc::new(monitor::Monitor::default()));
            app.manage(Arc::new(notify::AlertEngine::default()));
            app.manage(launcher::ShortcutRegistration::default());
            if let Err(e) = launcher::register(
                &handle,
                &handle
                    .state::<AppState>()
                    .config()
                    .settings
                    .launcher_shortcut,
            ) {
                tracing::warn!("global launcher shortcut not registered: {e}");
            }
            tray::init(&handle)?;
            ssh::watcher::spawn(handle.clone());
            monitor::start(&handle);
            if launch_launcher {
                launcher::show(&handle);
            } else {
                tray::show_main(&handle);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::unlock_vault,
            commands::lock_vault,
            commands::unlock_credentials,
            commands::lock_credentials,
            commands::synchronize_config,
            commands::get_config,
            commands::check_secret,
            commands::reload_config,
            commands::save_settings,
            commands::upsert_server,
            commands::delete_server,
            commands::reorder_servers,
            commands::set_secret,
            commands::delete_secret,
            commands::export_config,
            commands::import_preview,
            commands::import_apply,
            commands::detect_gateway_mac,
            commands::test_connection,
            commands::trust_host_key,
            commands::remove_host_key,
            commands::list_host_keys,
            commands::provide_secret,
            commands::list_ssh_hosts,
            commands::import_ssh_hosts,
            commands::audit_query,
            commands::audit_export,
            commands::audit_clear,
            commands::monitor_snapshot,
            commands::refresh_server,
            commands::refresh_all,
            commands::set_visibility,
            commands::get_history,
            commands::clear_history,
            commands::terminal_open,
            commands::terminal_write,
            commands::terminal_resize,
            commands::terminal_close,
            commands::open_external,
            commands::sftp_list,
            commands::sftp_mkdir,
            commands::sftp_rename,
            commands::sftp_delete,
            commands::sftp_upload,
            commands::sftp_download,
            commands::sftp_drag_out,
            commands::sftp_cancel,
            commands::list_alerts,
            commands::clear_alerts,
            commands::wireguard_status,
            commands::wireguard_set,
            commands::show_launcher,
            commands::show_main_window,
            commands::upsert_link,
            commands::delete_link,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ServerHub");
}

struct LogGuard(#[allow(dead_code)] Option<tracing_appender::non_blocking::WorkerGuard>);
