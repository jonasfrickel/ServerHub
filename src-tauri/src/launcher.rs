//! Conflict-safe global shortcut registration and launcher window control.

use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::error::{AppError, AppResult};

#[derive(Default)]
pub struct ShortcutRegistration(pub Mutex<Option<String>>);

pub fn toggle(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("launcher") {
        if window.is_visible().unwrap_or(false) {
            let _ = window.hide();
        } else {
            let _ = window.show();
            let _ = window.set_focus();
            let _ = app.emit("launcher:focus", ());
        }
    }
}

fn install(app: &AppHandle, key: &str) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(key, |app, _, event| {
            if event.state == ShortcutState::Pressed {
                toggle(app);
            }
        })
        .map_err(|e| e.to_string())
}

pub fn register(app: &AppHandle, key: &str) -> AppResult<()> {
    let registration = app.state::<ShortcutRegistration>();
    let mut current = registration.0.lock();
    if current.as_deref() == Some(key) {
        return Ok(());
    }
    let old = current.take();
    if let Some(old) = &old {
        let _ = app.global_shortcut().unregister(old.as_str());
    }
    if let Err(error) = install(app, key) {
        if let Some(old) = old
            && install(app, &old).is_ok()
        {
            *current = Some(old);
        }
        tracing::warn!("launcher shortcut unavailable: {error}");
        return Err(AppError::InvalidInput(
            "Shortcut is invalid or already in use. Choose another combination.".into(),
        ));
    }
    *current = Some(key.to_string());
    Ok(())
}
