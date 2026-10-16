//! Tauri menu-bar tray. The icon's badge indicates aggregate state. Menu items
//! are rebuilt when status/config/context changes. Destructive actions are
//! delegated to the UI so confirmations are shown before execution.

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, image::Image, menu::MenuBuilder, tray::TrayIconBuilder};

use crate::monitor::{Monitor, ServerState};
use crate::state::AppState;

pub const TRAY_ID: &str = "serverhub";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aggregate {
    Ok,
    Warning,
    Offline,
    Unknown,
}

pub fn aggregate(states: &[ServerState]) -> Aggregate {
    if states.is_empty() || states.iter().all(|s| *s == ServerState::Unknown) {
        Aggregate::Unknown
    } else if states.contains(&ServerState::Offline) {
        Aggregate::Offline
    } else if states
        .iter()
        .any(|s| *s == ServerState::Degraded || *s == ServerState::RequiresVpn)
    {
        Aggregate::Warning
    } else if states.iter().all(|s| *s == ServerState::Online) {
        Aggregate::Ok
    } else {
        Aggregate::Unknown
    }
}

fn icon(aggregate: Aggregate) -> Image<'static> {
    let color = match aggregate {
        Aggregate::Ok => [34, 197, 94, 255],
        Aggregate::Warning => [245, 158, 11, 255],
        Aggregate::Offline => [239, 68, 68, 255],
        Aggregate::Unknown => [148, 163, 184, 255],
    };
    let mut pixels = vec![0; 32 * 32 * 4];
    for y in 0i32..32 {
        for x in 0i32..32 {
            let on = (x > 4 && x < 10 && (x + y >= 13) && (y - x <= 8) && y < 23)
                || ((22..=25).contains(&y) && (14..=24).contains(&x));
            let badge = (x - 26).pow(2) + (y - 6).pow(2) <= 16;
            let pixel = if badge {
                color
            } else if on {
                [225, 230, 234, 255]
            } else {
                [0, 0, 0, 0]
            };
            let offset = ((y * 32 + x) * 4) as usize;
            pixels[offset..offset + 4].copy_from_slice(&pixel);
        }
    }
    Image::new_owned(pixels, 32, 32)
}

fn menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let state = app.state::<AppState>();
    let mon = app.state::<Arc<Monitor>>();
    let cfg = state.config();
    let statuses = mon.statuses();
    let mut builder = MenuBuilder::new(app)
        .text(
            "context",
            format!(
                "Network: {:?} · VPN: {:?}",
                state.network_context(),
                mon.tunnel()
            ),
        )
        .separator();
    for server in &cfg.servers {
        let st = statuses.iter().find(|s| s.server_id == server.id);
        let (dot, label) = match st.map(|s| s.state) {
            Some(ServerState::Online) => ("●", "Online"),
            Some(ServerState::Degraded) => ("▲", "Degraded"),
            Some(ServerState::Offline) => ("■", "Offline"),
            Some(ServerState::RequiresVpn) => ("◆", "Requires VPN"),
            _ => ("○", "Unknown"),
        };
        let values = mon.latest(&server.id);
        let summary = values
            .as_ref()
            .map(|m| {
                let temp = m
                    .temperature_c
                    .map(|v| format!(" · {v:.0} °C"))
                    .unwrap_or_default();
                let cpu = m
                    .cpu_pct
                    .map(|v| format!(" · CPU {v:.0}%"))
                    .unwrap_or_default();
                format!("{temp}{cpu}")
            })
            .unwrap_or_default();
        builder = builder
            .text(
                format!("view:{}", server.id),
                format!("{dot} {} · {label}{summary}", server.name),
            )
            .text(
                format!("ssh:{}", server.id),
                format!("    Open SSH — {}", server.name),
            );
    }
    builder
        .separator()
        .text("open", "Open ServerHub")
        .text(
            "wireguard",
            if mon.tunnel() == crate::wireguard::TunnelState::Up {
                "Stop WireGuard…"
            } else {
                "Start WireGuard"
            },
        )
        .separator()
        .text("quit", "Quit ServerHub")
        .build()
}

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let tray_menu = menu(app)?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon(Aggregate::Unknown))
        .tooltip("ServerHub")
        .menu(&tray_menu)
        .on_menu_event(|app, event| {
            let id = event.id.as_ref();
            if id == "quit" {
                app.exit(0);
                return;
            }
            if id == "open" {
                show_main(app);
                return;
            }
            if id == "wireguard" {
                show_main(app);
                let _ = app.emit("tray:wireguard", ());
                return;
            }
            if let Some(server_id) = id.strip_prefix("ssh:") {
                show_main(app);
                let _ = app.emit("tray:open-ssh", server_id);
            } else if let Some(server_id) = id.strip_prefix("view:") {
                show_main(app);
                let _ = app.emit("tray:view-server", server_id);
            }
        })
        .build(app)?;
    Ok(())
}

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn refresh(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let mon = app.state::<Arc<Monitor>>();
    let states: Vec<_> = mon.statuses().iter().map(|s| s.state).collect();
    let _ = tray.set_icon(Some(icon(aggregate(&states))));
    if let Ok(menu) = menu(app) {
        let _ = tray.set_menu(Some(menu));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregate_severity() {
        use ServerState::*;
        assert_eq!(aggregate(&[]), Aggregate::Unknown);
        assert_eq!(aggregate(&[Online, Online]), Aggregate::Ok);
        assert_eq!(aggregate(&[Online, Degraded]), Aggregate::Warning);
        assert_eq!(aggregate(&[Online, RequiresVpn]), Aggregate::Warning);
        assert_eq!(aggregate(&[Online, Offline]), Aggregate::Offline);
    }
}
