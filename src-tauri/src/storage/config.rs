//! YAML configuration: model, defaults, validation, load/save.
//!
//! The config never contains secrets. Passwords and passphrases live in the
//! [`crate::secrets::SecretStore`] only.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{AppError, AppResult};

pub const CONFIG_VERSION: u32 = 1;
pub const POLL_MIN_S: u32 = 15;
pub const POLL_MAX_S: u32 = 60;
pub const RETENTION_MAX_H: u32 = 168;

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Config {
    pub version: u32,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub servers: Vec<ServerConfig>,
    #[serde(default)]
    pub links: Vec<Link>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            settings: Settings::default(),
            servers: Vec::new(),
            links: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TerminalKind {
    #[default]
    Integrated,
    TerminalApp,
    Iterm2,
    Ghostty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ExternalTerminal {
    #[default]
    TerminalApp,
    Iterm2,
    Ghostty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PrivilegeMode {
    #[default]
    Osascript,
    Sudoers,
    TouchId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Language {
    #[default]
    En,
    De,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SecretProvider {
    #[default]
    Keychain,
    Bitwarden,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, deny_unknown_fields)]
#[ts(export)]
pub struct Settings {
    pub language: Language,
    pub secret_provider: SecretProvider,
    pub require_device_auth: bool,
    pub config_sync_dir: Option<String>,
    pub bitwarden_cli: String,
    pub poll_interval_s: u32,
    pub history_retention_h: u32,
    /// Action for double-click / Enter on a server: integrated terminal or an external app.
    pub default_terminal: TerminalKind,
    /// App used for "Open in external terminal".
    pub external_terminal: ExternalTerminal,
    pub launcher_shortcut: String,
    /// Also trust keys found in `~/.ssh/known_hosts` (read-only).
    pub use_system_known_hosts: bool,
    pub home_network: HomeNetwork,
    pub wireguard: WireguardSettings,
    pub thresholds: Thresholds,
    pub notifications: NotificationSettings,
    /// Interface name patterns (prefix match, `*` suffix optional) excluded from network totals.
    pub network_exclude: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::En,
            secret_provider: SecretProvider::Keychain,
            require_device_auth: false,
            config_sync_dir: None,
            bitwarden_cli: "/opt/homebrew/bin/bw".into(),
            poll_interval_s: 20,
            history_retention_h: 24,
            default_terminal: TerminalKind::Integrated,
            external_terminal: ExternalTerminal::TerminalApp,
            launcher_shortcut: "Alt+Space".into(),
            use_system_known_hosts: true,
            home_network: HomeNetwork::default(),
            wireguard: WireguardSettings::default(),
            thresholds: Thresholds::default(),
            notifications: NotificationSettings::default(),
            network_exclude: default_network_exclude(),
        }
    }
}

pub fn default_network_exclude() -> Vec<String> {
    ["lo", "veth*", "br-*", "docker*"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS, Default)]
#[serde(default, deny_unknown_fields)]
#[ts(export)]
pub struct HomeNetwork {
    pub gateway_mac: Option<String>,
    pub probe_server: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, deny_unknown_fields)]
#[ts(export)]
pub struct WireguardSettings {
    pub conf_path: Option<String>,
    pub up_cmd: String,
    pub down_cmd: String,
    pub status_cmd: String,
    pub privilege_mode: PrivilegeMode,
    /// Address that must answer (TCP 22 or ICMP) for the `vpn` network context.
    pub check_host: String,
}

impl Default for WireguardSettings {
    fn default() -> Self {
        Self {
            conf_path: None,
            up_cmd: "/opt/homebrew/bin/wg-quick up {conf}".into(),
            down_cmd: "/opt/homebrew/bin/wg-quick down {conf}".into(),
            status_cmd: "/opt/homebrew/bin/wg show interfaces".into(),
            privilege_mode: PrivilegeMode::Osascript,
            check_host: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, deny_unknown_fields)]
#[ts(export)]
pub struct Thresholds {
    pub temp_c: f64,
    pub ram_pct: f64,
    pub disk_pct: f64,
    pub cpu_pct: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            temp_c: 70.0,
            ram_pct: 90.0,
            disk_pct: 90.0,
            cpu_pct: 90.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, deny_unknown_fields)]
#[ts(export)]
pub struct NotificationSettings {
    pub enabled: bool,
    pub offline: bool,
    pub temperature: bool,
    pub ram: bool,
    pub disk: bool,
    pub cpu: bool,
    pub containers: bool,
    pub throttling: bool,
    pub http: bool,
    pub cert_expiry_days: u32,
    pub wireguard: bool,
    pub debounce_min: u32,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            offline: true,
            temperature: true,
            ram: true,
            disk: true,
            cpu: true,
            containers: true,
            throttling: true,
            http: true,
            cert_expiry_days: 14,
            wireguard: true,
            debounce_min: 30,
        }
    }
}

/// Per-server overrides; `None` = use the global value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS, Default)]
#[serde(default, deny_unknown_fields)]
#[ts(export)]
pub struct ServerAlertOverrides {
    pub enabled: Option<bool>,
    pub temp_c: Option<f64>,
    pub ram_pct: Option<f64>,
    pub disk_pct: Option<f64>,
    pub cpu_pct: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AuthKind {
    Key,
    Password,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AddressType {
    Lan,
    Wireguard,
    Public,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Address {
    #[serde(rename = "type")]
    pub kind: AddressType,
    pub host: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CollectorKind {
    Cpu,
    Memory,
    Temperature,
    Disk,
    Network,
    Throttling,
    Docker,
    Wireguard,
    System,
    Updates,
}

impl CollectorKind {
    pub const ALL: [CollectorKind; 10] = [
        CollectorKind::Cpu,
        CollectorKind::Memory,
        CollectorKind::Temperature,
        CollectorKind::Disk,
        CollectorKind::Network,
        CollectorKind::Throttling,
        CollectorKind::Docker,
        CollectorKind::Wireguard,
        CollectorKind::System,
        CollectorKind::Updates,
    ];
}

fn default_collectors() -> Vec<CollectorKind> {
    vec![
        CollectorKind::Cpu,
        CollectorKind::Memory,
        CollectorKind::Temperature,
        CollectorKind::Disk,
        CollectorKind::Network,
        CollectorKind::System,
    ]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct HttpCheck {
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub lan_url: Option<String>,
    #[serde(default)]
    pub public_url: Option<String>,
    /// Accepted status codes. Empty = 200–399.
    #[serde(default)]
    pub expect: Vec<u16>,
    #[serde(default = "default_http_timeout")]
    pub timeout_s: u32,
    #[serde(default)]
    pub ignore_tls_errors: bool,
    /// Warn when the certificate expires in fewer days. `None` = global default.
    #[serde(default)]
    pub cert_warn_days: Option<u32>,
}

fn default_http_timeout() -> u32 {
    10
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Link {
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub lan_url: Option<String>,
    #[serde(default)]
    pub public_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LinkLocation {
    pub server_id: Option<String>,
    pub index: usize,
    pub expected: Link,
}

fn links_for<'config>(
    config: &'config mut Config,
    server_id: Option<&str>,
) -> AppResult<&'config mut Vec<Link>> {
    match server_id {
        None => Ok(&mut config.links),
        Some(id) => config
            .servers
            .iter_mut()
            .find(|server| server.id == id)
            .map(|server| &mut server.links)
            .ok_or_else(|| AppError::NotFound(id.into())),
    }
}

fn check_link_location(config: &mut Config, location: &LinkLocation) -> AppResult<()> {
    if links_for(config, location.server_id.as_deref())?.get(location.index)
        != Some(&location.expected)
    {
        return Err(AppError::InvalidInput(
            "The link changed elsewhere. Reopen the editor before saving.".into(),
        ));
    }
    Ok(())
}

pub fn upsert_link(
    config: &mut Config,
    link: Link,
    server_id: Option<&str>,
    previous: Option<&LinkLocation>,
) -> AppResult<()> {
    links_for(config, server_id)?;
    if let Some(previous) = previous {
        check_link_location(config, previous)?;
        if previous.server_id.as_deref() == server_id {
            links_for(config, server_id)?[previous.index] = link;
            return Ok(());
        }
        links_for(config, previous.server_id.as_deref())?.remove(previous.index);
    }
    links_for(config, server_id)?.push(link);
    Ok(())
}

pub fn remove_link(config: &mut Config, location: &LinkLocation) -> AppResult<()> {
    check_link_location(config, location)?;
    links_for(config, location.server_id.as_deref())?.remove(location.index);
    Ok(())
}

/// Marks a server as imported from `~/.ssh/config`. Linked fields (host, user,
/// port, key path) are kept in sync with that file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SshConfigLink {
    pub host_alias: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ServerConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    pub user: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub auth: AuthKind,
    #[serde(default)]
    pub key_path: Option<String>,
    #[serde(default = "default_true")]
    pub network_aware: bool,
    pub addresses: Vec<Address>,
    #[serde(default = "default_collectors")]
    pub collectors: Vec<CollectorKind>,
    #[serde(default)]
    pub wireguard_cmd: Option<String>,
    #[serde(default)]
    pub poll_interval_s: Option<u32>,
    #[serde(default)]
    pub http_checks: Vec<HttpCheck>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub alerts: ServerAlertOverrides,
    #[serde(default)]
    pub linked: Option<SshConfigLink>,
}

fn default_port() -> u16 {
    22
}
fn default_true() -> bool {
    true
}

impl ServerConfig {
    pub fn poll_interval(&self, settings: &Settings) -> u32 {
        self.poll_interval_s
            .unwrap_or(settings.poll_interval_s)
            .clamp(POLL_MIN_S, POLL_MAX_S)
    }

    pub fn has(&self, c: CollectorKind) -> bool {
        self.collectors.contains(&c)
    }
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

static ID_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9_-]{0,31}$").unwrap());
static USER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_][A-Za-z0-9._-]{0,31}$").unwrap());
static HOST_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_:][A-Za-z0-9._:%-]{0,252}$").unwrap());
static MAC_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9a-fA-F]{1,2}[:-]){5}[0-9a-fA-F]{1,2}$").unwrap());
static COLOR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#[0-9a-fA-F]{6}$").unwrap());

pub fn is_valid_id(s: &str) -> bool {
    ID_RE.is_match(s)
}
pub fn is_valid_user(s: &str) -> bool {
    USER_RE.is_match(s)
}
/// Hostname, IPv4 or IPv6 literal. Never starts with `-` (option injection).
pub fn is_valid_host(s: &str) -> bool {
    HOST_RE.is_match(s)
}
pub fn is_valid_mac(s: &str) -> bool {
    MAC_RE.is_match(s)
}

/// Path that is safe to put on an `ssh` command line (no leading `-`, no control chars).
pub fn is_safe_path(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.len() <= 1024
        && !s
            .chars()
            .any(|c| c.is_control() || c == '\'' || c == '"' || c == '`')
}

fn is_http_url(s: &str) -> bool {
    if s.len() > 2048 || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Ok(url) = reqwest::Url::parse(s) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}

fn is_single_line(s: &str) -> bool {
    !s.contains('\n') && !s.contains('\r') && !s.contains('\0')
}

fn validate_links(links: &[Link], path: &str, errors: &mut Vec<String>) {
    for (index, link) in links.iter().enumerate() {
        let path = format!("{path}[{index}]");
        if link.name.trim().is_empty() {
            errors.push(format!("{path}.name: required"));
        }
        let urls: Vec<&String> = [&link.url, &link.lan_url, &link.public_url]
            .into_iter()
            .flatten()
            .collect();
        if urls.is_empty() {
            errors.push(format!(
                "{path}: one of url, lan_url, public_url is required"
            ));
        }
        for url in urls {
            if !is_http_url(url) {
                errors.push(format!(
                    "{path}: invalid http(s) URL (no credentials or query allowed)"
                ));
            }
        }
    }
}

/// Validate a config and return all problems at once (human readable, with paths).
pub fn validate(cfg: &Config) -> Result<(), Vec<String>> {
    let mut errs = Vec::new();
    validate_links(&cfg.links, "links", &mut errs);
    let s = &cfg.settings;
    if let Some(folder) = &s.config_sync_dir
        && (!Path::new(folder).is_absolute() || !is_safe_path(folder))
    {
        errs.push("settings.config_sync_dir: choose a safe absolute folder path".into());
    }
    if !Path::new(&s.bitwarden_cli).is_absolute() || !is_safe_path(&s.bitwarden_cli) {
        errs.push("settings.bitwarden_cli: choose a safe absolute CLI path".into());
    }

    if cfg.version != CONFIG_VERSION {
        errs.push(format!(
            "version: unsupported config version {} (expected {CONFIG_VERSION})",
            cfg.version
        ));
    }
    if !(POLL_MIN_S..=POLL_MAX_S).contains(&s.poll_interval_s) {
        errs.push(format!(
            "settings.poll_interval_s: must be between {POLL_MIN_S} and {POLL_MAX_S}"
        ));
    }
    if !(1..=RETENTION_MAX_H).contains(&s.history_retention_h) {
        errs.push(format!(
            "settings.history_retention_h: must be between 1 and {RETENTION_MAX_H}"
        ));
    }
    if s.launcher_shortcut.trim().is_empty() || !is_single_line(&s.launcher_shortcut) {
        errs.push("settings.launcher_shortcut: must not be empty".into());
    }
    if let Some(mac) = &s.home_network.gateway_mac
        && !mac.is_empty()
        && !is_valid_mac(mac)
    {
        errs.push(format!(
            "settings.home_network.gateway_mac: '{mac}' is not a valid MAC address"
        ));
    }
    if let Some(p) = &s.home_network.probe_server
        && !p.is_empty()
        && !cfg.servers.iter().any(|srv| &srv.id == p)
    {
        errs.push(format!(
            "settings.home_network.probe_server: unknown server id '{p}'"
        ));
    }
    let wg = &s.wireguard;
    for (name, v) in [
        ("up_cmd", &wg.up_cmd),
        ("down_cmd", &wg.down_cmd),
        ("status_cmd", &wg.status_cmd),
    ] {
        if v.trim().is_empty() || !is_single_line(v) {
            errs.push(format!(
                "settings.wireguard.{name}: must be a single non-empty line"
            ));
        }
    }
    if let Some(p) = &wg.conf_path
        && !p.is_empty()
        && !is_safe_path(p)
    {
        errs.push("settings.wireguard.conf_path: contains invalid characters".into());
    }
    if !wg.check_host.is_empty() && !is_valid_host(&wg.check_host) {
        errs.push("settings.wireguard.check_host: invalid host".into());
    }
    let t = &s.thresholds;
    if !(30.0..=120.0).contains(&t.temp_c) {
        errs.push("settings.thresholds.temp_c: must be between 30 and 120".into());
    }
    for (name, v) in [
        ("ram_pct", t.ram_pct),
        ("disk_pct", t.disk_pct),
        ("cpu_pct", t.cpu_pct),
    ] {
        if !(1.0..=100.0).contains(&v) {
            errs.push(format!(
                "settings.thresholds.{name}: must be between 1 and 100"
            ));
        }
    }
    if s.notifications.debounce_min == 0 || s.notifications.debounce_min > 24 * 60 {
        errs.push("settings.notifications.debounce_min: must be between 1 and 1440".into());
    }

    let mut ids = HashSet::new();
    for (i, srv) in cfg.servers.iter().enumerate() {
        let p = format!("servers[{i}] ({})", srv.id);
        if !is_valid_id(&srv.id) {
            errs.push(format!("{p}.id: must match [a-z0-9][a-z0-9_-]{{0,31}}"));
        }
        if !ids.insert(srv.id.as_str()) {
            errs.push(format!("{p}.id: duplicate id"));
        }
        if srv.name.trim().is_empty() || srv.name.len() > 64 {
            errs.push(format!("{p}.name: must be 1–64 characters"));
        }
        if !is_valid_user(&srv.user) {
            errs.push(format!("{p}.user: invalid user name"));
        }
        if srv.port == 0 {
            errs.push(format!("{p}.port: must be 1–65535"));
        }
        match (srv.auth, srv.key_path.as_deref()) {
            (AuthKind::Key, None) | (AuthKind::Key, Some("")) => {
                errs.push(format!("{p}.key_path: required for key authentication"))
            }
            (_, Some(k)) if !k.is_empty() && !is_safe_path(k) => {
                errs.push(format!("{p}.key_path: contains invalid characters"))
            }
            _ => {}
        }
        if srv.addresses.is_empty() {
            errs.push(format!("{p}.addresses: at least one address is required"));
        }
        for (j, a) in srv.addresses.iter().enumerate() {
            if !is_valid_host(&a.host) {
                errs.push(format!(
                    "{p}.addresses[{j}].host: '{}' is not a valid host",
                    a.host
                ));
            }
        }
        if let Some(c) = &srv.color
            && !COLOR_RE.is_match(c)
        {
            errs.push(format!("{p}.color: must be #rrggbb"));
        }
        if let Some(iv) = srv.poll_interval_s
            && !(POLL_MIN_S..=POLL_MAX_S).contains(&iv)
        {
            errs.push(format!(
                "{p}.poll_interval_s: must be between {POLL_MIN_S} and {POLL_MAX_S}"
            ));
        }
        if let Some(cmd) = &srv.wireguard_cmd
            && crate::collectors::wireguard::validated_command(cmd).is_none()
        {
            errs.push(format!("{p}.wireguard_cmd: expected 'wg show all dump' or 'docker exec <container> wg show all dump'"));
        }
        for (j, h) in srv.http_checks.iter().enumerate() {
            let hp = format!("{p}.http_checks[{j}]");
            if h.name.trim().is_empty() {
                errs.push(format!("{hp}.name: required"));
            }
            let urls: Vec<&String> = [&h.url, &h.lan_url, &h.public_url]
                .into_iter()
                .flatten()
                .collect();
            if urls.is_empty() {
                errs.push(format!("{hp}: one of url, lan_url, public_url is required"));
            }
            for u in urls {
                if !is_http_url(u) {
                    errs.push(format!(
                        "{hp}: invalid http(s) URL (no credentials or query allowed)"
                    ));
                }
            }
            if h.timeout_s == 0 || h.timeout_s > 120 {
                errs.push(format!("{hp}.timeout_s: must be 1–120"));
            }
            if h.expect.iter().any(|c| !(100..=599).contains(c)) {
                errs.push(format!("{hp}.expect: status codes must be 100–599"));
            }
        }
        validate_links(&srv.links, &format!("{p}.links"), &mut errs);
        let a = &srv.alerts;
        for (name, v) in [
            ("ram_pct", a.ram_pct),
            ("disk_pct", a.disk_pct),
            ("cpu_pct", a.cpu_pct),
        ] {
            if let Some(v) = v
                && !(1.0..=100.0).contains(&v)
            {
                errs.push(format!("{p}.alerts.{name}: must be between 1 and 100"));
            }
        }
        if let Some(v) = a.temp_c
            && !(30.0..=120.0).contains(&v)
        {
            errs.push(format!("{p}.alerts.temp_c: must be between 30 and 120"));
        }
        if let Some(l) = &srv.linked
            && (l.host_alias.is_empty() || !is_single_line(&l.host_alias))
        {
            errs.push(format!("{p}.linked.host_alias: invalid"));
        }
    }

    if errs.is_empty() { Ok(()) } else { Err(errs) }
}

// ---------------------------------------------------------------------------
// Load / save
// ---------------------------------------------------------------------------

/// Parse + validate YAML text.
pub fn parse(text: &str) -> AppResult<Config> {
    let cfg: Config =
        serde_saphyr::from_str(text).map_err(|e| AppError::ConfigInvalid(e.to_string()))?;
    validate(&cfg).map_err(|errs| AppError::ConfigInvalid(errs.join("\n")))?;
    Ok(cfg)
}

pub fn to_yaml(cfg: &Config) -> AppResult<String> {
    let body = serde_saphyr::to_string(cfg).map_err(|e| AppError::ConfigIo(e.to_string()))?;
    Ok(format!(
        "# ServerHub configuration – managed by the app. No secrets are stored here.\n{body}"
    ))
}

/// Outcome of loading the config file on startup.
pub struct LoadOutcome {
    pub config: Config,
    pub error: Option<String>,
    pub created: bool,
}

/// Load the config file. Creates a commented template on first start. On a parse
/// or validation error the given `fallback` (last valid config) is returned
/// together with the error text.
pub fn load_or_create(path: &Path, fallback: Option<Config>) -> AppResult<LoadOutcome> {
    if !path.exists() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| AppError::ConfigIo(e.to_string()))?;
        }
        write_atomic(path, TEMPLATE)?;
        let config = parse(TEMPLATE)?;
        return Ok(LoadOutcome {
            config,
            error: None,
            created: true,
        });
    }
    let text = std::fs::read_to_string(path).map_err(|e| AppError::ConfigIo(e.to_string()))?;
    match parse(&text) {
        Ok(config) => Ok(LoadOutcome {
            config,
            error: None,
            created: false,
        }),
        Err(e) => {
            let msg = match &e {
                AppError::ConfigInvalid(m) => m.clone(),
                other => other.to_string(),
            };
            tracing::warn!("config invalid, keeping last valid config: {msg}");
            Ok(LoadOutcome {
                config: fallback.unwrap_or_default(),
                error: Some(msg),
                created: false,
            })
        }
    }
}

pub fn save(path: &Path, cfg: &Config) -> AppResult<()> {
    validate(cfg).map_err(|errs| AppError::ConfigInvalid(errs.join("\n")))?;
    write_atomic(path, &to_yaml(cfg)?)
}

/// Write via temp file + rename so a crash never leaves a half-written config.
pub fn write_atomic(path: &Path, content: &str) -> AppResult<()> {
    let tmp: PathBuf = path.with_extension("yaml.tmp");
    std::fs::write(&tmp, content).map_err(|e| AppError::ConfigIo(e.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path).map_err(|e| AppError::ConfigIo(e.to_string()))
}

/// Expand a leading `~/` to the user's home directory.
pub fn expand_tilde(p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    if p == "~"
        && let Some(home) = dirs::home_dir()
    {
        return home;
    }
    PathBuf::from(p)
}

// ---------------------------------------------------------------------------
// Import / merge
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ImportMode {
    Merge,
    Replace,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ImportPreview {
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
    pub settings_changed: bool,
    pub links_changed: bool,
}

fn all_links(config: &Config) -> Vec<(Option<String>, Link)> {
    config
        .links
        .iter()
        .cloned()
        .map(|link| (None, link))
        .chain(config.servers.iter().flat_map(|server| {
            server
                .links
                .iter()
                .cloned()
                .map(|link| (Some(server.id.clone()), link))
        }))
        .collect()
}

/// Merge: servers from `incoming` replace same-id servers and are appended
/// otherwise; existing settings are kept. Replace: `incoming` wins entirely.
pub fn apply_import(current: &Config, incoming: &Config, mode: ImportMode) -> Config {
    match mode {
        ImportMode::Replace => {
            let mut config = incoming.clone();
            config.settings.config_sync_dir = current.settings.config_sync_dir.clone();
            config.settings.secret_provider = current.settings.secret_provider;
            config.settings.bitwarden_cli = current.settings.bitwarden_cli.clone();
            config.settings.require_device_auth = current.settings.require_device_auth;
            config
        }
        ImportMode::Merge => {
            let mut out = current.clone();
            for srv in &incoming.servers {
                if let Some(existing) = out.servers.iter_mut().find(|s| s.id == srv.id) {
                    *existing = srv.clone();
                } else {
                    out.servers.push(srv.clone());
                }
            }
            for link in &incoming.links {
                if let Some(existing) = out
                    .links
                    .iter_mut()
                    .find(|existing| existing.name == link.name)
                {
                    *existing = link.clone();
                } else {
                    out.links.push(link.clone());
                }
            }
            out
        }
    }
}

pub fn preview_import(current: &Config, incoming: &Config, mode: ImportMode) -> ImportPreview {
    let result = apply_import(current, incoming, mode);
    let cur_ids: HashSet<&str> = current.servers.iter().map(|s| s.id.as_str()).collect();
    let new_ids: HashSet<&str> = result.servers.iter().map(|s| s.id.as_str()).collect();
    let mut added: Vec<String> = result
        .servers
        .iter()
        .filter(|s| !cur_ids.contains(s.id.as_str()))
        .map(|s| s.id.clone())
        .collect();
    let mut updated: Vec<String> = result
        .servers
        .iter()
        .filter(|s| current.servers.iter().any(|c| c.id == s.id && c != *s))
        .map(|s| s.id.clone())
        .collect();
    let mut removed: Vec<String> = current
        .servers
        .iter()
        .filter(|s| !new_ids.contains(s.id.as_str()))
        .map(|s| s.id.clone())
        .collect();
    added.sort();
    updated.sort();
    removed.sort();
    ImportPreview {
        added,
        updated,
        removed,
        settings_changed: result.settings != current.settings,
        links_changed: all_links(&result) != all_links(current),
    }
}

/// Commented template written on first start. Contains no servers.
pub const TEMPLATE: &str = r#"# ServerHub configuration
# ------------------------------------------------------------------------------
# This file is created on first start and can be edited by hand or in the app.
# It must NEVER contain secrets: passwords and key passphrases are stored in the
# macOS Keychain (service "ServerHub"). See config.example.yaml in the repository
# for a complete example including servers, HTTP checks and link tiles.
# Note: saving from the app rewrites this file without comments.
version: 1
settings:
  language: en                 # en | de
  secret_provider: keychain    # keychain | bitwarden
  bitwarden_cli: "/opt/homebrew/bin/bw"
  require_device_auth: false
  config_sync_dir: null
  poll_interval_s: 20          # 15–60 seconds
  history_retention_h: 24      # up to 168 (7 days)
  default_terminal: integrated # integrated | terminal_app | iterm2 | ghostty
  external_terminal: terminal_app # terminal_app | iterm2 | ghostty
  launcher_shortcut: "Alt+Space"
  use_system_known_hosts: true # also trust ~/.ssh/known_hosts (read-only)
  home_network:
    gateway_mac: null          # e.g. "aa:bb:cc:dd:ee:ff" – use "Detect" in settings
    probe_server: null         # server id whose LAN address identifies "home"
  wireguard:
    conf_path: null            # e.g. "~/wireguard/home.conf"
    up_cmd: "/opt/homebrew/bin/wg-quick up {conf}"
    down_cmd: "/opt/homebrew/bin/wg-quick down {conf}"
    status_cmd: "/opt/homebrew/bin/wg show interfaces"
    privilege_mode: osascript  # osascript | sudoers | touch_id
    check_host: ""               # set in Settings, or use a server's WireGuard address
  thresholds:
    temp_c: 70
    ram_pct: 90
    disk_pct: 90
    cpu_pct: 90
servers: []
"#;

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../../config.example.yaml");

    #[test]
    fn example_config_is_valid() {
        let cfg = parse(EXAMPLE).expect("example config must be valid");
        assert_eq!(cfg.servers.len(), 2);
        let pi = &cfg.servers[0];
        assert_eq!(pi.id, "pi");
        assert_eq!(pi.addresses[0].kind, AddressType::Lan);
        assert!(pi.has(CollectorKind::Docker));
        assert_eq!(pi.links.len(), 6);
        let oracle = &cfg.servers[1];
        assert!(!oracle.network_aware);
        assert_eq!(oracle.addresses[0].kind, AddressType::Public);
    }

    #[test]
    fn template_is_valid() {
        let cfg = parse(TEMPLATE).unwrap();
        assert!(cfg.servers.is_empty());
        assert_eq!(cfg.settings, Settings::default());
    }

    #[test]
    fn roundtrip_yaml() {
        let cfg = parse(EXAMPLE).unwrap();
        let yaml = to_yaml(&cfg).unwrap();
        let again = parse(&yaml).unwrap();
        assert_eq!(cfg, again);
    }

    #[test]
    fn general_links_roundtrip_and_older_configs_default_to_an_empty_list() {
        assert!(parse("version: 1\n").unwrap().links.is_empty());
        let config = parse(
            "version: 1\nlinks:\n  - name: Documentation\n    url: https://example.test/docs\n",
        )
        .unwrap();
        assert!(config.servers.is_empty());
        assert_eq!(config.links[0].name, "Documentation");
        assert_eq!(parse(&to_yaml(&config).unwrap()).unwrap(), config);
        assert!(
            parse("version: 1\nlinks:\n  - name: Unsafe\n    url: file:///etc/passwd\n").is_err()
        );
        let merged = apply_import(&Config::default(), &config, ImportMode::Merge);
        assert_eq!(merged.links, config.links);
        assert!(preview_import(&Config::default(), &config, ImportMode::Merge).links_changed);
    }

    #[test]
    fn links_can_move_between_general_and_server_without_losing_data() {
        let mut config = Config::default();
        config.servers.push(server("pi"));
        let link = Link {
            name: "Docs".into(),
            icon: None,
            url: Some("https://example.test".into()),
            lan_url: None,
            public_url: None,
        };
        upsert_link(&mut config, link.clone(), None, None).unwrap();
        let general = LinkLocation {
            server_id: None,
            index: 0,
            expected: link.clone(),
        };
        upsert_link(&mut config, link.clone(), Some("pi"), Some(&general)).unwrap();
        assert!(config.links.is_empty());
        assert_eq!(config.servers[0].links, vec![link.clone()]);
        let assigned = LinkLocation {
            server_id: Some("pi".into()),
            index: 0,
            expected: link.clone(),
        };
        let before = config.clone();
        assert!(upsert_link(&mut config, link.clone(), Some("missing"), Some(&assigned)).is_err());
        assert_eq!(config, before);
        upsert_link(&mut config, link.clone(), None, Some(&assigned)).unwrap();
        assert!(config.servers[0].links.is_empty());
        let mut stale = general.clone();
        stale.expected.name = "outdated".into();
        assert!(remove_link(&mut config, &stale).is_err());
        assert_eq!(config.links.len(), 1);
        remove_link(&mut config, &general).unwrap();
        assert!(config.links.is_empty());
    }

    #[test]
    fn general_links_save_reload_move_and_appear_in_import_preview() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.yaml");
        let mut config = Config::default();
        config.servers.push(server("pi"));
        let link = Link {
            name: "Documentation".into(),
            icon: Some("D".into()),
            url: Some("https://example.test/docs".into()),
            lan_url: None,
            public_url: None,
        };

        upsert_link(&mut config, link.clone(), None, None).unwrap();
        save(&path, &config).unwrap();
        config = parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let general = LinkLocation {
            server_id: None,
            index: 0,
            expected: link.clone(),
        };
        assert_eq!(config.links, vec![link.clone()]);

        upsert_link(&mut config, link.clone(), Some("pi"), Some(&general)).unwrap();
        save(&path, &config).unwrap();
        config = parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(config.links.is_empty());
        assert_eq!(config.servers[0].links, vec![link.clone()]);
        assert!(preview_import(&Config::default(), &config, ImportMode::Replace).links_changed);

        let assigned = LinkLocation {
            server_id: Some("pi".into()),
            index: 0,
            expected: link.clone(),
        };
        upsert_link(&mut config, link.clone(), None, Some(&assigned)).unwrap();
        save(&path, &config).unwrap();
        let reloaded = parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(reloaded.links, vec![link]);
        assert!(reloaded.servers[0].links.is_empty());
        assert!(preview_import(&Config::default(), &reloaded, ImportMode::Replace).links_changed);

        let mut assigned_remote = reloaded.clone();
        assigned_remote.links.clear();
        assigned_remote.servers[0].links.push(Link {
            name: "Status".into(),
            icon: None,
            url: Some("https://status.example.test".into()),
            lan_url: None,
            public_url: None,
        });
        assert!(
            preview_import(&Config::default(), &assigned_remote, ImportMode::Replace).links_changed,
            "server-assigned links must be called out in the import preview too"
        );
    }

    #[test]
    fn agent_auth_roundtrips_without_a_private_key_path() {
        let cfg = parse(
            "version: 1\nservers:\n  - id: agent-test\n    name: Agent\n    user: test\n    auth: agent\n    addresses: [{type: public, host: 127.0.0.1}]\n",
        )
        .unwrap();
        assert!(cfg.servers[0].key_path.is_none());
        assert_eq!(parse(&to_yaml(&cfg).unwrap()).unwrap(), cfg);
    }

    #[test]
    fn touch_id_wireguard_mode_roundtrips() {
        let config =
            parse("version: 1\nsettings:\n  wireguard:\n    privilege_mode: touch_id\n").unwrap();
        assert_eq!(parse(&to_yaml(&config).unwrap()).unwrap(), config);
    }

    #[test]
    fn language_defaults_to_english_and_roundtrips_german() {
        assert_eq!(
            parse("version: 1\n").unwrap().settings.language,
            Language::En
        );
        assert_eq!(
            parse("version: 1\nsettings: {}\n")
                .unwrap()
                .settings
                .language,
            Language::En
        );
        let german = parse("version: 1\nsettings:\n  language: de\n").unwrap();
        assert_eq!(german.settings.language, Language::De);
        assert_eq!(parse(&to_yaml(&german).unwrap()).unwrap(), german);
        assert!(parse("version: 1\nsettings:\n  language: unknown\n").is_err());
    }

    fn server(id: &str) -> ServerConfig {
        ServerConfig {
            id: id.into(),
            name: id.into(),
            icon: None,
            color: None,
            group: None,
            user: "jo".into(),
            port: 22,
            auth: AuthKind::Password,
            key_path: None,
            network_aware: true,
            addresses: vec![Address {
                kind: AddressType::Lan,
                host: "192.0.2.1".into(),
            }],
            collectors: default_collectors(),
            wireguard_cmd: None,
            poll_interval_s: None,
            http_checks: vec![],
            links: vec![],
            tags: vec![],
            alerts: Default::default(),
            linked: None,
        }
    }

    #[test]
    fn rejects_duplicates_and_bad_fields() {
        let mut cfg = Config::default();
        let mut a = server("a");
        a.user = "-oProxyCommand=evil".into();
        let mut b = server("a");
        b.auth = AuthKind::Key;
        b.addresses[0].host = "-oProxyCommand".into();
        cfg.servers = vec![a, b];
        cfg.settings.poll_interval_s = 5;
        let errs = validate(&cfg).unwrap_err();
        let all = errs.join("\n");
        assert!(all.contains("duplicate id"), "{all}");
        assert!(all.contains("user: invalid"), "{all}");
        assert!(all.contains("key_path: required"), "{all}");
        assert!(all.contains("not a valid host"), "{all}");
        assert!(all.contains("poll_interval_s"), "{all}");
    }

    #[test]
    fn rejects_unknown_fields_with_message() {
        let err = parse("version: 1\nsettings:\n  poll_intervall_s: 20\n").unwrap_err();
        assert!(matches!(err, AppError::ConfigInvalid(m) if m.contains("poll_intervall_s")));
    }

    #[test]
    fn rejects_bad_probe_server_and_mac() {
        let mut cfg = Config::default();
        cfg.settings.home_network.probe_server = Some("nope".into());
        cfg.settings.home_network.gateway_mac = Some("zz:zz".into());
        let all = validate(&cfg).unwrap_err().join("\n");
        assert!(all.contains("probe_server"));
        assert!(all.contains("gateway_mac"));
    }

    #[test]
    fn rejects_bad_urls() {
        let mut cfg = Config::default();
        let mut s = server("a");
        s.links.push(Link {
            name: "x".into(),
            icon: None,
            url: Some("javascript:alert(1)".into()),
            lan_url: None,
            public_url: None,
        });
        cfg.servers.push(s);
        assert!(validate(&cfg).unwrap_err().join("").contains("http(s) URL"));
    }

    #[test]
    fn rejects_embedded_url_credentials_without_reflecting_them() {
        let mut cfg = Config::default();
        let mut s = server("a");
        s.links.push(Link {
            name: "unsafe".into(),
            icon: None,
            url: Some("https://example.com/?token=FAKE-KEY-FOR-TESTING".into()),
            lan_url: None,
            public_url: None,
        });
        cfg.servers.push(s);
        let errors = validate(&cfg).unwrap_err().join(" ");
        assert!(errors.contains("invalid http(s) URL"));
        assert!(!errors.contains("FAKE-KEY-FOR-TESTING"));
    }

    #[test]
    fn load_keeps_fallback_on_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yaml");
        let first = load_or_create(&path, None).unwrap();
        assert!(first.created);
        assert!(path.exists());
        let mut good = first.config.clone();
        good.servers.push(server("keep"));
        std::fs::write(&path, "version: 1\nservers: [{ id: 'BAD ID' }]\n").unwrap();
        let out = load_or_create(&path, Some(good.clone())).unwrap();
        assert!(out.error.is_some());
        assert_eq!(out.config, good);
    }

    #[test]
    fn save_refuses_invalid_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yaml");
        let mut cfg = Config::default();
        cfg.servers.push(server("Bad Id"));
        assert!(save(&path, &cfg).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn import_merge_and_replace() {
        let cur = Config {
            servers: vec![server("a"), server("b")],
            ..Default::default()
        };
        let mut b2 = server("b");
        b2.name = "B2".into();
        let mut inc = Config {
            servers: vec![b2, server("c")],
            ..Default::default()
        };
        inc.settings.poll_interval_s = 30;

        let p = preview_import(&cur, &inc, ImportMode::Merge);
        assert_eq!(p.added, vec!["c"]);
        assert_eq!(p.updated, vec!["b"]);
        assert!(p.removed.is_empty());
        assert!(!p.settings_changed);

        let p = preview_import(&cur, &inc, ImportMode::Replace);
        assert_eq!(p.removed, vec!["a"]);
        assert!(p.settings_changed);
    }

    #[test]
    fn safe_path_rules() {
        assert!(is_safe_path("~/.ssh/id_ed25519"));
        assert!(!is_safe_path("-oProxyCommand=x"));
        assert!(!is_safe_path("a'b"));
        assert!(!is_safe_path("a\nb"));
    }
}
