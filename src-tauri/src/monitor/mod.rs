//! Poll scheduler: per-server loop (tiered reachability + combined metrics
//! script), network-context loop, history pruning. Pushes updates to the
//! frontend via events – the frontend never polls.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;
use ts_rs::TS;

use crate::checks;
use crate::collectors::capabilities::{self, Capabilities, CollectorHint};
use crate::collectors::{self, CollectorState, Metrics, ParseCtx};
use crate::error::{AppError, UserError};
use crate::network_context::{self, NetworkContext, detect};
use crate::state::AppState;
use crate::storage::audit::AuditAction;
use crate::storage::config::{AddressType, ServerConfig};
use crate::storage::db::now_ms;
use crate::storage::history;
use crate::wireguard::TunnelState;

pub mod events {
    pub const STATUS: &str = "status:update";
    pub const METRICS: &str = "metrics:update";
    pub const CONTEXT: &str = "context:update";
    pub const HTTP: &str = "http:update";
}

const TCP_TIMEOUT: Duration = Duration::from_secs(3);
const ICMP_TIMEOUT: Duration = Duration::from_secs(2);
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(20);
const BACKGROUND_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ServerState {
    Unknown,
    Online,
    Degraded,
    Offline,
    RequiresVpn,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ServerStatus {
    pub server_id: String,
    pub state: ServerState,
    pub address: Option<String>,
    pub address_type: Option<AddressType>,
    pub icmp_ok: Option<bool>,
    pub icmp_ms: Option<f64>,
    pub tcp_ok: Option<bool>,
    pub ssh_ok: Option<bool>,
    pub ssh_error: Option<UserError>,
    #[ts(type = "number | null")]
    pub last_poll: Option<i64>,
    #[ts(type = "number | null")]
    pub last_ok: Option<i64>,
    pub consecutive_failures: u32,
    pub capabilities: Option<Capabilities>,
    pub hints: Vec<CollectorHint>,
    pub interval_s: u32,
}

impl ServerStatus {
    fn new(id: &str) -> Self {
        Self {
            server_id: id.into(),
            state: ServerState::Unknown,
            address: None,
            address_type: None,
            icmp_ok: None,
            icmp_ms: None,
            tcp_ok: None,
            ssh_ok: None,
            ssh_error: None,
            last_poll: None,
            last_ok: None,
            consecutive_failures: 0,
            capabilities: None,
            hints: vec![],
            interval_s: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct MetricsUpdate {
    pub server_id: String,
    pub metrics: Metrics,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HttpUpdate {
    pub server_id: String,
    pub checks: Vec<checks::http::HttpResult>,
}

#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct ContextUpdate {
    pub context: NetworkContext,
    pub tunnel: TunnelState,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct MonitorSnapshot {
    pub statuses: Vec<ServerStatus>,
    pub metrics: Vec<MetricsUpdate>,
    pub context: ContextUpdate,
    pub http: Vec<HttpUpdate>,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct Visibility {
    pub foreground: bool,
    pub visible: Vec<String>,
}

/// Overall state from the three reachability tiers.
pub fn compute_state(icmp: Option<bool>, tcp: bool, ssh: bool) -> ServerState {
    match (icmp, tcp, ssh) {
        (Some(true), true, true) => ServerState::Online,
        (None, true, true) => ServerState::Online,
        (Some(false), true, true) => ServerState::Degraded,
        (_, true, false) => ServerState::Degraded,
        // host answers ping but SSH port is closed: reachable but not usable
        (Some(true), false, _) => ServerState::Degraded,
        _ => ServerState::Offline,
    }
}

#[derive(Default)]
struct ServerRuntime {
    notify: Arc<Notify>,
    force: Arc<AtomicBool>,
    task: Option<JoinHandle<()>>,
}

pub struct Monitor {
    statuses: RwLock<HashMap<String, ServerStatus>>,
    latest: RwLock<HashMap<String, Metrics>>,
    http: RwLock<HashMap<String, Vec<checks::http::HttpResult>>>,
    collector_state: Mutex<HashMap<String, CollectorState>>,
    caps_checked: Mutex<HashSet<String>>,
    runtimes: Mutex<HashMap<String, ServerRuntime>>,
    visibility: RwLock<Visibility>,
    tunnel: RwLock<TunnelState>,
    context_kick: Notify,
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            statuses: RwLock::default(),
            latest: RwLock::default(),
            http: RwLock::default(),
            collector_state: Mutex::default(),
            caps_checked: Mutex::default(),
            runtimes: Mutex::default(),
            visibility: RwLock::new(Visibility {
                foreground: true,
                visible: vec![],
            }),
            tunnel: RwLock::new(TunnelState::Unknown),
            context_kick: Notify::new(),
        }
    }
}

impl Monitor {
    pub fn snapshot(&self, ctx: NetworkContext) -> MonitorSnapshot {
        MonitorSnapshot {
            statuses: self.statuses.read().values().cloned().collect(),
            metrics: self
                .latest
                .read()
                .iter()
                .map(|(k, v)| MetricsUpdate {
                    server_id: k.clone(),
                    metrics: v.clone(),
                })
                .collect(),
            context: ContextUpdate {
                context: ctx,
                tunnel: *self.tunnel.read(),
            },
            http: self
                .http
                .read()
                .iter()
                .map(|(server_id, checks)| HttpUpdate {
                    server_id: server_id.clone(),
                    checks: checks.clone(),
                })
                .collect(),
        }
    }

    pub fn statuses(&self) -> Vec<ServerStatus> {
        self.statuses.read().values().cloned().collect()
    }

    pub fn latest(&self, id: &str) -> Option<Metrics> {
        self.latest.read().get(id).cloned()
    }

    pub fn tunnel(&self) -> TunnelState {
        *self.tunnel.read()
    }

    pub fn set_visibility(&self, v: Visibility) {
        let was_bg = !self.visibility.read().foreground;
        let now_fg = v.foreground;
        *self.visibility.write() = v;
        if was_bg && now_fg {
            self.refresh_all(false);
        }
    }

    pub fn refresh(&self, id: &str, force: bool) {
        if let Some(rt) = self.runtimes.lock().get(id) {
            if force {
                rt.force.store(true, Ordering::SeqCst);
                self.caps_checked.lock().remove(id);
            }
            rt.notify.notify_one();
        }
    }

    pub fn refresh_all(&self, force: bool) {
        let ids: Vec<String> = self.runtimes.lock().keys().cloned().collect();
        for id in ids {
            self.refresh(&id, force);
        }
    }

    pub fn kick_context(&self) {
        self.context_kick.notify_one();
    }

    fn effective_interval(&self, server: &ServerConfig, state: &AppState) -> Duration {
        let configured =
            Duration::from_secs(server.poll_interval(&state.config.read().settings).into());
        let vis = self.visibility.read();
        if !vis.foreground && !vis.visible.iter().any(|v| v == &server.id) {
            configured.max(BACKGROUND_INTERVAL)
        } else {
            configured
        }
    }
}

/// One poll cycle for a server.
pub async fn poll_server(
    state: &AppState,
    mon: &Monitor,
    server: &ServerConfig,
    force: bool,
) -> (ServerStatus, Option<Metrics>) {
    let prev = mon
        .statuses
        .read()
        .get(&server.id)
        .cloned()
        .unwrap_or_else(|| ServerStatus::new(&server.id));
    let mut st = ServerStatus {
        last_poll: Some(now_ms()),
        ..prev.clone()
    };
    let ctx = state.network_context();

    let Some(addr) = network_context::select_address(server, ctx).cloned() else {
        st.state = ServerState::RequiresVpn;
        st.address = None;
        st.address_type = None;
        st.icmp_ok = None;
        st.tcp_ok = None;
        st.ssh_ok = None;
        st.ssh_error = None;
        return (st, None);
    };
    st.address = Some(addr.host.clone());
    st.address_type = Some(addr.kind);

    let (icmp, tcp) = tokio::join!(
        state.platform.ping(&addr.host, ICMP_TIMEOUT),
        checks::tcp(&addr.host, server.port, TCP_TIMEOUT)
    );
    st.icmp_ok = Some(icmp.is_some());
    st.icmp_ms = icmp;
    st.tcp_ok = Some(tcp.is_some());

    let mut metrics = None;
    let mut ssh_ok = false;
    st.ssh_error = None;
    if tcp.is_some() {
        match state.connect(&server.id, force).await {
            Ok(conn) => {
                // capability detection once per (re)connect / forced refresh
                let need_caps = !mon.caps_checked.lock().contains(&server.id);
                if need_caps {
                    let wg = server
                        .wireguard_cmd
                        .as_deref()
                        .unwrap_or(collectors::DEFAULT_WG_CMD);
                    if let Ok(out) = conn.exec(&capabilities::script(wg), SCRIPT_TIMEOUT).await {
                        let caps = capabilities::parse(&out.stdout);
                        st.hints = capabilities::hints(&caps, &server.collectors);
                        st.capabilities = Some(caps);
                        mon.caps_checked.lock().insert(server.id.clone());
                    }
                }
                let script = collectors::build_script(server, &server.collectors);
                match conn.exec(&script, SCRIPT_TIMEOUT).await {
                    Ok(out) => {
                        ssh_ok = true;
                        let excl = state.config.read().settings.network_exclude.clone();
                        let mut cs = mon.collector_state.lock();
                        let cstate = cs.entry(server.id.clone()).or_default();
                        let pctx = ParseCtx {
                            now: Instant::now(),
                            unix_now: now_ms() / 1000,
                            network_exclude: &excl,
                        };
                        metrics = Some(collectors::parse_output(
                            &out.stdout,
                            &server.collectors,
                            cstate,
                            &pctx,
                        ));
                    }
                    Err(e) => {
                        state.pool.invalidate(&server.id).await;
                        mon.caps_checked.lock().remove(&server.id);
                        st.ssh_error = Some(UserError::from(&e));
                    }
                }
            }
            Err(e) => {
                mon.caps_checked.lock().remove(&server.id);
                st.ssh_error = Some(UserError::from(&e));
            }
        }
    } else {
        st.ssh_error = Some(UserError::from(&AppError::Connection(format!(
            "TCP port {} not reachable",
            server.port
        ))));
    }
    st.ssh_ok = Some(ssh_ok);
    st.state = compute_state(st.icmp_ok, tcp.is_some(), ssh_ok);
    if ssh_ok {
        st.consecutive_failures = 0;
        st.last_ok = st.last_poll;
    } else {
        st.consecutive_failures += 1;
        if st.consecutive_failures == 1 {
            let msg = st
                .ssh_error
                .as_ref()
                .map(|e| e.message.clone())
                .unwrap_or_default();
            state.db.audit(
                Some(&server.id),
                AuditAction::MetricError,
                Some(&msg),
                "error",
                None,
            );
        }
    }
    (st, metrics)
}

fn spawn_server_loop(
    app: AppHandle,
    id: String,
    notify: Arc<Notify>,
    force: Arc<AtomicBool>,
) -> JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        loop {
            let state = app.state::<AppState>();
            let mon = app.state::<Arc<Monitor>>();
            let Ok(server) = state.server(&id) else {
                break;
            };
            let force_now = force.swap(false, Ordering::SeqCst);
            let (mut status, metrics) = poll_server(&state, &mon, &server, force_now).await;
            let context = state.network_context();
            let checks = futures::future::join_all(
                server
                    .http_checks
                    .iter()
                    .map(|item| checks::http::check(item, context, server.network_aware)),
            )
            .await;
            mon.http.write().insert(id.clone(), checks.clone());
            let _ = app.emit(
                events::HTTP,
                HttpUpdate {
                    server_id: id.clone(),
                    checks: checks.clone(),
                },
            );
            let interval = mon.effective_interval(&server, &state);
            status.interval_s = interval.as_secs() as u32;

            if let Some(m) = &metrics {
                let samples = history::samples_from(m, status.icmp_ms);
                if let Err(e) = state.db.insert_samples(&id, m.ts, &samples) {
                    tracing::warn!("history insert failed: {e}");
                }
                mon.latest.write().insert(id.clone(), m.clone());
                let _ = app.emit(
                    events::METRICS,
                    MetricsUpdate {
                        server_id: id.clone(),
                        metrics: m.clone(),
                    },
                );
            }
            crate::notify::evaluate(&app, &server, &status, metrics.as_ref(), &checks);
            mon.statuses.write().insert(id.clone(), status.clone());
            let _ = app.emit(events::STATUS, status);
            crate::tray::refresh(&app);

            tokio::select! {
                _ = tokio::time::sleep(interval) => {},
                _ = notify.notified() => {},
            }
        }
        let mon = app.state::<Arc<Monitor>>();
        mon.statuses.write().remove(&id);
        mon.latest.write().remove(&id);
        mon.http.write().remove(&id);
        mon.runtimes.lock().remove(&id);
    })
}

/// Make sure exactly the configured servers have a running poll loop.
pub fn sync_servers(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mon = app.state::<Arc<Monitor>>();
    let ids: Vec<String> = state
        .config()
        .servers
        .iter()
        .map(|s| s.id.clone())
        .collect();
    let mut rts = mon.runtimes.lock();
    rts.retain(|id, rt| {
        let keep = ids.contains(id);
        if !keep && let Some(t) = rt.task.take() {
            t.abort();
        }
        keep
    });
    drop(rts);
    for id in &ids {
        let mut rts = mon.runtimes.lock();
        let rt = rts.entry(id.clone()).or_default();
        let alive = rt.task.as_ref().is_some_and(|t| !t.inner().is_finished());
        if !alive {
            rt.task = Some(spawn_server_loop(
                app.clone(),
                id.clone(),
                rt.notify.clone(),
                rt.force.clone(),
            ));
        }
    }
    mon.statuses.write().retain(|k, _| ids.contains(k));
    mon.latest.write().retain(|k, _| ids.contains(k));
    mon.http.write().retain(|k, _| ids.contains(k));
}

fn spawn_context_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last_route = None;
        let mut last_full = Instant::now() - Duration::from_secs(3600);
        loop {
            let state = app.state::<AppState>();
            let mon = app.state::<Arc<Monitor>>();
            let route = state.platform.default_route().await;
            let changed = route != last_route;
            if changed || last_full.elapsed() >= Duration::from_secs(60) {
                last_route = route;
                last_full = Instant::now();
                let cfg = state.config();
                let (ctx, tunnel) = detect::detect(state.platform.as_ref(), &cfg).await;
                let prev_ctx = state.network_context();
                let prev_tunnel = mon.tunnel();
                *state.net_context.write() = ctx;
                *mon.tunnel.write() = tunnel;
                if prev_tunnel != tunnel {
                    crate::notify::tunnel_changed(&app, prev_tunnel, tunnel);
                }
                if ctx != prev_ctx || prev_tunnel != tunnel {
                    tracing::info!(?ctx, ?tunnel, "network context changed");
                    let _ = app.emit(
                        events::CONTEXT,
                        ContextUpdate {
                            context: ctx,
                            tunnel,
                        },
                    );
                    mon.refresh_all(false);
                    crate::tray::refresh(&app);
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(10)) => {},
                _ = mon.context_kick.notified() => { last_full = Instant::now() - Duration::from_secs(3600); },
            }
        }
    });
}

fn spawn_prune_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            {
                let state = app.state::<AppState>();
                let retention = state.config.read().settings.history_retention_h;
                match state.db.prune_samples(retention) {
                    Ok(n) if n > 0 => tracing::debug!("pruned {n} samples"),
                    Err(e) => tracing::warn!("prune failed: {e}"),
                    _ => {}
                }
                state.db.prune_alerts(retention.max(24 * 7));
            }
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });
}

pub fn start(app: &AppHandle) {
    spawn_context_loop(app.clone());
    spawn_prune_loop(app.clone());
    sync_servers(app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ServerState::*;

    #[test]
    fn state_rules() {
        assert_eq!(compute_state(Some(true), true, true), Online);
        assert_eq!(compute_state(Some(false), true, true), Degraded);
        assert_eq!(compute_state(Some(true), true, false), Degraded);
        assert_eq!(compute_state(Some(false), true, false), Degraded);
        assert_eq!(compute_state(Some(true), false, false), Degraded);
        assert_eq!(compute_state(Some(false), false, false), Offline);
        assert_eq!(compute_state(None, false, false), Offline);
    }
}
