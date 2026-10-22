//! Client-side WireGuard control (this Mac): status, up, down.

use std::net::Ipv4Addr;

use serde::Serialize;
use ts_rs::TS;

use crate::error::{AppError, AppResult};
use crate::platform::{Platform, parse::wg_conf_address, split_command};
use crate::storage::config::{PrivilegeMode, WireguardSettings, expand_tilde};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TunnelState {
    Up,
    Down,
    Unknown,
}

fn conf_path(wg: &WireguardSettings) -> Option<String> {
    wg.conf_path
        .as_deref()
        .filter(|p| !p.is_empty())
        .map(|p| expand_tilde(p).display().to_string())
}

/// Tunnel address from the `.conf` (`Address = …`), if readable.
pub fn tunnel_address(wg: &WireguardSettings) -> Option<Ipv4Addr> {
    let path = conf_path(wg)?;
    let text = std::fs::read_to_string(path).ok()?;
    wg_conf_address(&text)
}

/// Determine tunnel state without root (see docs/PLAN.md): in sudoers mode the
/// configured status command is used via `sudo -n`, otherwise the presence of
/// the conf's address on a utun interface.
pub async fn status(platform: &dyn Platform, wg: &WireguardSettings) -> TunnelState {
    if wg.privilege_mode == PrivilegeMode::Sudoers
        && let Ok(argv) = split_command(&wg.status_cmd, conf_path(wg).as_deref())
        && let Ok(out) = platform.run_privileged(&argv, PrivilegeMode::Sudoers).await
        && out.status == 0
    {
        return if out.stdout.trim().is_empty() {
            TunnelState::Down
        } else {
            TunnelState::Up
        };
    }
    match tunnel_address(wg) {
        Some(addr) if platform.tunnel_has_ipv4(addr).await => TunnelState::Up,
        Some(_) => TunnelState::Down,
        None => TunnelState::Unknown,
    }
}

pub async fn set(platform: &dyn Platform, wg: &WireguardSettings, up: bool) -> AppResult<String> {
    let template = if up { &wg.up_cmd } else { &wg.down_cmd };
    let argv = split_command(template, conf_path(wg).as_deref())?;
    let out = platform.run_privileged(&argv, wg.privilege_mode).await?;
    let cmdline = crate::platform::shell_join(&argv);
    if out.status != 0 {
        let msg = out.stderr.lines().last().unwrap_or("").trim().to_string();
        tracing::warn!(status = out.status, "wireguard command failed: {msg}");
        return Err(AppError::Platform(if msg.is_empty() {
            format!("WireGuard command failed (exit {})", out.status)
        } else {
            format!("WireGuard command failed: {msg}")
        }));
    }
    Ok(cmdline)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::MockPlatform;

    fn settings(dir: &std::path::Path, mode: PrivilegeMode) -> WireguardSettings {
        let conf = dir.join("home.conf");
        std::fs::write(
            &conf,
            "[Interface]\nPrivateKey = FAKE-KEY-FOR-TESTING\nAddress = 10.20.30.3/24\n",
        )
        .unwrap();
        WireguardSettings {
            conf_path: Some(conf.display().to_string()),
            privilege_mode: mode,
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn status_via_interface_address() {
        let dir = tempfile::tempdir().unwrap();
        let wg = settings(dir.path(), PrivilegeMode::Osascript);
        let p = MockPlatform::default();
        assert_eq!(status(&p, &wg).await, TunnelState::Down);
        p.tunnel_addrs.lock().push("10.20.30.3".parse().unwrap());
        assert_eq!(status(&p, &wg).await, TunnelState::Up);
        let none = WireguardSettings::default();
        assert_eq!(status(&p, &none).await, TunnelState::Unknown);
    }

    #[tokio::test]
    async fn touch_id_mode_never_prompts_during_status_polling() {
        let directory = tempfile::tempdir().unwrap();
        let wg = settings(directory.path(), PrivilegeMode::TouchId);
        let platform = MockPlatform::default();
        platform
            .tunnel_addrs
            .lock()
            .push("10.20.30.3".parse().unwrap());
        assert_eq!(status(&platform, &wg).await, TunnelState::Up);
        assert!(platform.privileged.lock().is_empty());
        set(&platform, &wg, true).await.unwrap();
        assert_eq!(platform.privileged.lock()[0].1, PrivilegeMode::TouchId);
    }

    #[tokio::test]
    async fn up_down_use_privileged_argv() {
        let dir = tempfile::tempdir().unwrap();
        let wg = settings(dir.path(), PrivilegeMode::Sudoers);
        let p = MockPlatform::default();
        set(&p, &wg, true).await.unwrap();
        set(&p, &wg, false).await.unwrap();
        let calls = p.privileged.lock().clone();
        assert_eq!(calls[0].0[0], "/opt/homebrew/bin/wg-quick");
        assert_eq!(calls[0].0[1], "up");
        assert!(calls[0].0[2].ends_with("home.conf"));
        assert_eq!(calls[1].0[1], "down");
        assert_eq!(calls[0].1, PrivilegeMode::Sudoers);
        *p.privileged_status.lock() = 1;
        assert!(set(&p, &wg, true).await.is_err());
    }
}
