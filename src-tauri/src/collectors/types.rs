//! Metric types shared with the frontend. Byte values are `f64` so they map to
//! TS `number` without bigint.

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Default, Serialize, TS, PartialEq)]
#[ts(export)]
pub struct Metrics {
    #[ts(type = "number")]
    pub ts: i64,
    pub cpu_pct: Option<f64>,
    pub cores: Option<u32>,
    pub memory: Option<Memory>,
    pub temperature_c: Option<f64>,
    pub temperature_source: Option<String>,
    pub disks: Vec<Disk>,
    pub network: Option<Network>,
    pub throttling: Option<Throttling>,
    pub docker: Option<DockerStatus>,
    pub wireguard: Option<WireguardStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub uptime_s: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub load_average: Option<LoadAverage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub security_updates: Option<SecurityUpdates>,
}

#[derive(Debug, Clone, Serialize, TS, PartialEq)]
#[ts(export)]
pub struct LoadAverage {
    pub one: f64,
    pub five: f64,
    pub fifteen: f64,
}

#[derive(Debug, Clone, Serialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct SecurityUpdates {
    pub total: u32,
    pub security: u32,
    #[ts(type = "number | null")]
    pub updated_at: Option<i64>,
}

impl Metrics {
    pub fn root_disk(&self) -> Option<&Disk> {
        self.disks
            .iter()
            .find(|d| d.mount == "/")
            .or_else(|| self.disks.first())
    }
}

#[derive(Debug, Clone, Default, Serialize, TS, PartialEq)]
#[ts(export)]
pub struct Memory {
    pub total: f64,
    pub used: f64,
    pub available: f64,
    pub pct: f64,
    pub swap_total: f64,
    pub swap_used: f64,
    pub swap_pct: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, TS, PartialEq)]
#[ts(export)]
pub struct Disk {
    pub filesystem: String,
    pub mount: String,
    pub total: f64,
    pub used: f64,
    pub available: f64,
    pub pct: f64,
}

#[derive(Debug, Clone, Default, Serialize, TS, PartialEq)]
#[ts(export)]
pub struct NetInterface {
    pub name: String,
    pub rx_bps: Option<f64>,
    pub tx_bps: Option<f64>,
    pub rx_total: f64,
    pub tx_total: f64,
}

#[derive(Debug, Clone, Default, Serialize, TS, PartialEq)]
#[ts(export)]
pub struct Network {
    pub interfaces: Vec<NetInterface>,
    pub rx_bps: Option<f64>,
    pub tx_bps: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct Throttling {
    pub raw: u32,
    pub under_voltage_now: bool,
    pub freq_capped_now: bool,
    pub throttled_now: bool,
    pub soft_temp_limit_now: bool,
    pub under_voltage_occurred: bool,
    pub freq_capped_occurred: bool,
    pub throttled_occurred: bool,
    pub soft_temp_limit_occurred: bool,
}

impl Throttling {
    pub fn any_now(&self) -> bool {
        self.raw & 0xF != 0
    }
    pub fn any_occurred(&self) -> bool {
        self.raw & 0xF_0000 != 0
    }
}

#[derive(Debug, Clone, Copy, Serialize, TS, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ContainerHealth {
    Healthy,
    Unhealthy,
    Starting,
    None,
}

#[derive(Debug, Clone, Serialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub health: ContainerHealth,
    /// Exit code for exited containers, parsed from the status text.
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Default, Serialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct DockerStatus {
    pub containers: Vec<Container>,
    pub running: u32,
    pub stopped: u32,
    pub unhealthy: u32,
    /// Set when docker could not be queried (e.g. missing permission).
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS, PartialEq)]
#[ts(export)]
pub struct WgPeer {
    pub interface: String,
    /// Shortened public key (first 8 chars + …). Private keys are never parsed or kept.
    pub public_key: String,
    pub endpoint: Option<String>,
    pub allowed_ips: String,
    #[ts(type = "number | null")]
    pub handshake_ago_s: Option<u64>,
    pub rx: f64,
    pub tx: f64,
}

#[derive(Debug, Clone, Default, Serialize, TS, PartialEq)]
#[ts(export)]
pub struct WireguardStatus {
    pub peers: Vec<WgPeer>,
    /// Peers with a handshake in the last 3 minutes.
    pub active: u32,
    pub error: Option<String>,
}
