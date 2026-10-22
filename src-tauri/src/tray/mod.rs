//! Tauri menu-bar tray. The icon's badge indicates aggregate state. Menu items
//! are rebuilt when status/config/context changes. Destructive actions are
//! delegated to the UI so confirmations are shown before execution.

use std::sync::Arc;

use tauri::{
    AppHandle, Emitter, Manager,
    image::Image,
    menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use crate::i18n::{Text, text};
use crate::monitor::{Monitor, ServerState, ServerStatus};
use crate::network_context::NetworkContext;
use crate::state::AppState;
use crate::storage::config::Language;
use crate::wireguard::TunnelState;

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

fn context_label(language: Language, context: NetworkContext, tunnel: TunnelState) -> String {
    let vpn = text(
        language,
        match tunnel {
            TunnelState::Up => Text::VpnConnected,
            TunnelState::Down => Text::VpnDisconnected,
            TunnelState::Unknown => Text::VpnUnknown,
        },
    );
    match context {
        NetworkContext::Home => format!("{} · {vpn}", text(language, Text::Home)),
        NetworkContext::Away => format!("{} · {vpn}", text(language, Text::Away)),
        _ => vpn.into(),
    }
}

fn server_label(language: Language, status: Option<&ServerStatus>) -> (&'static str, &'static str) {
    let (symbol, label) = match status.map(|status| status.state) {
        Some(ServerState::Online) => ("●", Text::Online),
        Some(ServerState::Degraded) if status.is_some_and(|status| status.ssh_ok == Some(true)) => {
            ("▲", Text::SshReachable)
        }
        Some(ServerState::Degraded) => ("▲", Text::Degraded),
        Some(ServerState::Offline) => ("■", Text::Offline),
        Some(ServerState::RequiresVpn) => ("◆", Text::RequiresVpn),
        _ => ("○", Text::Unknown),
    };
    (symbol, text(language, label))
}

fn menu_action(id: &str) -> Option<(&str, Option<&str>)> {
    for (prefix, action) in [
        ("view:", "detail"),
        ("ssh:", "terminal"),
        ("sftp:", "sftp"),
        ("external:", "external"),
        ("refresh:", "refresh-server"),
    ] {
        if let Some(server) = id.strip_prefix(prefix).filter(|server| !server.is_empty()) {
            return Some((action, Some(server)));
        }
    }
    match id {
        "vpn-connect" | "vpn-disconnect" | "settings" | "refresh" | "links" => Some((id, None)),
        _ => None,
    }
}

fn menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let state = app.state::<AppState>();
    let mon = app.state::<Arc<Monitor>>();
    let cfg = state.config();
    let language = cfg.settings.language;
    let statuses = mon.statuses();
    let context = MenuItemBuilder::new(context_label(
        language,
        state.network_context(),
        mon.tunnel(),
    ))
    .enabled(false)
    .build(app)?;
    let connected = statuses
        .iter()
        .filter(|status| status.ssh_ok == Some(true))
        .count();
    let summary = MenuItemBuilder::new(format!(
        "{} · {connected}/{} SSH",
        text(language, Text::Servers),
        cfg.servers.len()
    ))
    .enabled(false)
    .build(app)?;
    let mut builder = MenuBuilder::new(app)
        .item(&context)
        .text(
            if mon.tunnel() == TunnelState::Up {
                "vpn-disconnect"
            } else {
                "vpn-connect"
            },
            text(
                language,
                if mon.tunnel() == TunnelState::Up {
                    Text::StopWireguard
                } else {
                    Text::StartWireguard
                },
            ),
        )
        .separator()
        .item(&summary);
    for server in &cfg.servers {
        let st = statuses.iter().find(|status| status.server_id == server.id);
        let (symbol, label) = server_label(language, st);
        let values = mon.latest(&server.id);
        let mut metrics = Vec::new();
        if let Some(value) = values.as_ref().and_then(|metrics| metrics.cpu_pct) {
            metrics.push(format!("CPU {value:.0}%"));
        }
        if let Some(value) = values
            .as_ref()
            .and_then(|metrics| metrics.memory.as_ref())
            .map(|memory| memory.pct)
        {
            metrics.push(format!("RAM {value:.0}%"));
        }
        if let Some(value) = values.as_ref().and_then(|metrics| metrics.temperature_c) {
            metrics.push(format!("{value:.0} °C"));
        }
        let mut submenu = SubmenuBuilder::new(app, format!("{symbol} {} · {label}", server.name));
        if !metrics.is_empty() {
            let item = MenuItemBuilder::new(metrics.join(" · "))
                .enabled(false)
                .build(app)?;
            submenu = submenu.item(&item);
        }
        if st.is_some_and(|status| status.icmp_ok == Some(false) && status.ssh_ok == Some(true)) {
            let ping = MenuItemBuilder::new(text(language, Text::PingUnavailable))
                .enabled(false)
                .build(app)?;
            submenu = submenu.item(&ping);
        }
        let submenu = submenu
            .text(
                format!("view:{}", server.id),
                text(language, Text::ServerDetails),
            )
            .text(format!("ssh:{}", server.id), text(language, Text::OpenSsh))
            .text(
                format!("sftp:{}", server.id),
                text(language, Text::OpenSftp),
            )
            .text(
                format!("external:{}", server.id),
                text(language, Text::ExternalSsh),
            )
            .separator()
            .text(
                format!("refresh:{}", server.id),
                text(language, Text::Refresh),
            )
            .build()?;
        builder = builder.item(&submenu);
    }
    builder
        .separator()
        .text("open", text(language, Text::OpenApp))
        .text("links", text(language, Text::Links))
        .text("launcher", text(language, Text::OpenLauncher))
        .text("refresh", text(language, Text::RefreshAll))
        .text("settings", text(language, Text::Settings))
        .separator()
        .text("quit", text(language, Text::QuitApp))
        .build()
}

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let tray_menu = menu(app)?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon(Aggregate::Unknown))
        .tooltip("ServerHub")
        .menu(&tray_menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                position,
                rect,
                ..
            } = event
                && let Err(error) =
                    crate::launcher::toggle_tray_panel(tray.app_handle(), position, rect)
            {
                tracing::warn!("Could not open tray panel: {error}");
            }
        })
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
            if id == "launcher" {
                crate::launcher::show(app);
                return;
            }
            if let Some((action, server)) = menu_action(id) {
                if matches!(
                    action,
                    "detail" | "terminal" | "sftp" | "settings" | "vpn-disconnect" | "links"
                ) {
                    show_main(app);
                }
                let mut payload = serde_json::json!({ "type": action });
                if let Some(server) = server {
                    payload["id"] = server.into();
                }
                let _ = app.emit("launcher:action", payload);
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
    fn menu_context_reflects_language_and_tunnel_state() {
        assert_eq!(
            context_label(Language::De, NetworkContext::Home, TunnelState::Up),
            "Zuhause · VPN verbunden"
        );
        assert_eq!(
            context_label(Language::En, NetworkContext::Away, TunnelState::Unknown),
            "Away · VPN status unknown"
        );
        assert_eq!(
            context_label(Language::En, NetworkContext::Vpn, TunnelState::Up),
            "VPN connected"
        );
    }

    #[test]
    fn server_summary_explains_ssh_reachability_without_hiding_ping_failure() {
        let mut status = ServerStatus {
            server_id: "oracle".into(),
            state: ServerState::Degraded,
            address: None,
            address_type: None,
            icmp_ok: Some(false),
            icmp_ms: None,
            tcp_ok: Some(true),
            ssh_ok: Some(true),
            ssh_error: None,
            last_poll: None,
            last_ok: None,
            consecutive_failures: 0,
            capabilities: None,
            hints: vec![],
            interval_s: 20,
        };
        assert_eq!(
            server_label(Language::De, Some(&status)),
            ("▲", "SSH erreichbar")
        );
        status.ssh_ok = Some(false);
        assert_eq!(server_label(Language::En, Some(&status)), ("▲", "Degraded"));
    }

    #[test]
    fn submenu_actions_keep_the_selected_server_and_explicit_vpn_intent() {
        assert_eq!(menu_action("sftp:oracle"), Some(("sftp", Some("oracle"))));
        assert_eq!(
            menu_action("refresh:pi"),
            Some(("refresh-server", Some("pi")))
        );
        assert_eq!(
            menu_action("vpn-disconnect"),
            Some(("vpn-disconnect", None))
        );
        assert_eq!(menu_action("ssh:"), None);
        assert_eq!(menu_action("invalid"), None);
    }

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
