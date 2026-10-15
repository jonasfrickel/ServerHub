//! Alert rules, debounce and notification history. Implemented in milestone 5.

use tauri::AppHandle;

use crate::collectors::Metrics;
use crate::monitor::ServerStatus;
use crate::storage::config::ServerConfig;
use crate::wireguard::TunnelState;

pub fn evaluate(
    _app: &AppHandle,
    _server: &ServerConfig,
    _status: &ServerStatus,
    _metrics: Option<&Metrics>,
) {
}

pub fn tunnel_changed(_app: &AppHandle, _prev: TunnelState, _now: TunnelState) {}
