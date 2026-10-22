//! Conflict-safe global shortcut registration and launcher window control.

use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::error::{AppError, AppResult};

fn panel_position(
    anchor: tauri::PhysicalPosition<i32>,
    anchor_size: tauri::PhysicalSize<u32>,
    panel: tauri::PhysicalSize<u32>,
    origin: tauri::PhysicalPosition<i32>,
    available: tauri::PhysicalSize<u32>,
    gap: i32,
) -> tauri::PhysicalPosition<i32> {
    let left = origin.x + gap;
    let top = origin.y + gap;
    let right = (origin.x + available.width as i32 - gap - panel.width as i32).max(left);
    let bottom = (origin.y + available.height as i32 - gap - panel.height as i32).max(top);
    let below = anchor.y + anchor_size.height as i32 + gap;
    let y = if below <= bottom {
        below
    } else {
        anchor.y - panel.height as i32 - gap
    };
    tauri::PhysicalPosition::new(
        (anchor.x + anchor_size.width as i32 / 2 - panel.width as i32 / 2).clamp(left, right),
        y.clamp(top, bottom),
    )
}

pub fn toggle_tray_panel(
    app: &AppHandle,
    pointer: tauri::PhysicalPosition<f64>,
    rect: tauri::Rect,
) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window("tray-panel") else {
        return Ok(());
    };
    if window.is_visible()? {
        window.hide()?;
        return Ok(());
    }
    if let Some(launcher) = app.get_webview_window("launcher") {
        let _ = launcher.hide();
    }
    if let Some(monitor) = window.monitor_from_point(pointer.x, pointer.y)? {
        let scale = monitor.scale_factor();
        let area = monitor.work_area();
        let gap = (8.0 * scale).round() as i32;
        let size = tauri::PhysicalSize::new(
            ((440.0 * scale).round() as u32)
                .min(area.size.width.saturating_sub(2 * gap as u32).max(1)),
            ((620.0 * scale).round() as u32)
                .min(area.size.height.saturating_sub(2 * gap as u32).max(1)),
        );
        window.set_size(size)?;
        window.set_position(panel_position(
            rect.position.to_physical::<i32>(scale),
            rect.size.to_physical::<u32>(scale),
            size,
            area.position,
            area.size,
            gap,
        ))?;
    } else {
        window.center()?;
    }
    window.show()?;
    window.set_focus()?;
    let _ = app.emit_to("tray-panel", "launcher:focus", ());
    Ok(())
}

#[derive(Default)]
pub struct ShortcutRegistration(pub Mutex<Option<String>>);

pub fn requested(args: &[String]) -> bool {
    args.iter().any(|argument| argument == "--launcher")
}

pub fn show(app: &AppHandle) {
    if let Some(panel) = app.get_webview_window("tray-panel") {
        let _ = panel.hide();
    }
    if let Some(window) = app.get_webview_window("launcher") {
        let _ = window.show();
        let _ = window.set_focus();
        let _ = app.emit_to("launcher", "launcher:focus", ());
    }
}

pub fn toggle(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("launcher") {
        if window.is_visible().unwrap_or(false) {
            let _ = window.hide();
        } else {
            show(app);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_panel_stays_inside_the_clicked_monitor() {
        let panel = tauri::PhysicalSize::new(440, 620);
        let icon = tauri::PhysicalSize::new(24, 24);
        let origin = tauri::PhysicalPosition::new(0, 24);
        let available = tauri::PhysicalSize::new(1440, 876);
        assert_eq!(
            panel_position(
                tauri::PhysicalPosition::new(1000, 0),
                icon,
                panel,
                origin,
                available,
                8
            ),
            tauri::PhysicalPosition::new(792, 32)
        );
        assert_eq!(
            panel_position(
                tauri::PhysicalPosition::new(1430, 0),
                icon,
                panel,
                origin,
                available,
                8
            )
            .x,
            992
        );
        let left_monitor = panel_position(
            tauri::PhysicalPosition::new(-1915, 0),
            icon,
            panel,
            tauri::PhysicalPosition::new(-1920, 24),
            tauri::PhysicalSize::new(1920, 1056),
            8,
        );
        assert_eq!(left_monitor.x, -1912);
        assert_eq!(left_monitor.y, 32);
        let bottom = panel_position(
            tauri::PhysicalPosition::new(600, 870),
            icon,
            panel,
            origin,
            available,
            8,
        );
        assert!(bottom.y >= 32 && bottom.y + 620 <= 892);
    }

    #[test]
    fn external_launcher_request_is_an_exact_flag() {
        assert!(requested(&["ServerHub".into(), "--launcher".into()]));
        assert!(!requested(&[
            "ServerHub".into(),
            "--launcher=anything".into()
        ]));
        assert!(!requested(&[]));
    }
}
