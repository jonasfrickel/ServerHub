//! Notification rules with consecutive-poll thresholds, recovery and debounce.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use ts_rs::TS;

use crate::checks::http::HttpResult;
use crate::collectors::Metrics;
use crate::i18n::{Text, text};
use crate::monitor::{ServerState, ServerStatus};
use crate::state::AppState;
use crate::storage::alerts::{AlertRecord, Severity};
use crate::storage::config::{Language, ServerConfig};
use crate::storage::db::now_ms;
use crate::wireguard::TunnelState;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct AlertUpdate {
    pub alert: AlertRecord,
}

#[derive(Default)]
pub struct AlertEngine {
    inner: Mutex<Rules>,
}

#[derive(Default)]
struct Rules {
    consecutive: HashMap<String, u32>,
    active: HashSet<String>,
    last_sent: HashMap<String, i64>,
    unhealthy_containers: HashMap<String, HashSet<String>>,
    running_containers: HashMap<String, HashSet<String>>,
}

#[derive(Debug, Clone)]
pub struct AlertCandidate {
    pub server_id: Option<String>,
    pub key: String,
    pub severity: Severity,
    pub title: String,
    pub body: String,
    pub failing: bool,
    pub required: u32,
}

/// Advance one rule. Returns the alert if it should be sent now.
pub fn advance(
    engine: &AlertEngine,
    c: AlertCandidate,
    now: i64,
    debounce_ms: i64,
) -> Option<(AlertCandidate, bool)> {
    let mut rules = engine.inner.lock();
    let count = rules.consecutive.entry(c.key.clone()).or_default();
    if c.failing {
        *count += 1;
        if *count < c.required {
            return None;
        }
        let last = rules.last_sent.get(&c.key).copied();
        if rules.active.contains(&c.key) && last.is_some_and(|t| now - t < debounce_ms) {
            return None;
        }
        rules.active.insert(c.key.clone());
        rules.last_sent.insert(c.key.clone(), now);
        Some((c, false))
    } else {
        *count = 0;
        if rules.active.remove(&c.key) {
            rules.last_sent.remove(&c.key);
            Some((c, true))
        } else {
            None
        }
    }
}

fn notification_content(
    language: Language,
    candidate: AlertCandidate,
    recovery: bool,
) -> (String, String, Severity) {
    if recovery {
        (
            format!("{}: {}", text(language, Text::Recovered), candidate.title),
            candidate.body,
            Severity::Info,
        )
    } else {
        (candidate.title, candidate.body, candidate.severity)
    }
}

fn threshold_message(language: Language, metric: Text, value: f64, threshold: f64) -> String {
    let unit = if matches!(metric, Text::Temperature) {
        "\u{b0}C"
    } else {
        "%"
    };
    format!(
        "{}: {value:.1} {unit} ({}: {threshold:.1} {unit})",
        text(language, metric),
        text(language, Text::Threshold)
    )
}

fn emit_candidate(app: &AppHandle, c: AlertCandidate) {
    let state = app.state::<AppState>();
    let engine = app.state::<Arc<AlertEngine>>();
    let settings = state.config.read().settings.clone();
    let opts = &settings.notifications;
    if !opts.enabled {
        return;
    }
    if let Some((c, recovery)) =
        advance(&engine, c, now_ms(), i64::from(opts.debounce_min) * 60_000)
    {
        let (title, body, severity) = notification_content(settings.language, c.clone(), recovery);
        if let Ok(id) = state.db.insert_alert(
            c.server_id.as_deref(),
            &c.key,
            severity,
            &title,
            &body,
            recovery,
        ) {
            let alert = AlertRecord {
                id,
                ts: now_ms(),
                server_id: c.server_id,
                key: c.key,
                severity,
                title: title.clone(),
                body: body.clone(),
                recovery,
            };
            let _ = app.emit("alert", AlertUpdate { alert });
        }
        if let Err(e) = app.notification().builder().title(title).body(body).show() {
            tracing::debug!("notification unavailable: {e}");
        }
    }
}

fn candidate(
    server: &ServerConfig,
    key: String,
    title: String,
    body: String,
    failing: bool,
    required: u32,
    severity: Severity,
) -> AlertCandidate {
    AlertCandidate {
        server_id: Some(server.id.clone()),
        key: format!("{}:{key}", server.id),
        title,
        body,
        failing,
        required,
        severity,
    }
}

pub fn evaluate(
    app: &AppHandle,
    server: &ServerConfig,
    status: &ServerStatus,
    metrics: Option<&Metrics>,
    http: &[HttpResult],
) {
    let state = app.state::<AppState>();
    let settings = state.config.read().settings.clone();
    if server.alerts.enabled == Some(false) || !settings.notifications.enabled {
        return;
    }
    let opts = &settings.notifications;
    let language = settings.language;
    let name = &server.name;
    if opts.offline && status.state != ServerState::RequiresVpn {
        emit_candidate(
            app,
            candidate(
                server,
                "offline".into(),
                format!("{name} offline"),
                format!(
                    "{} {name}: {}",
                    text(language, Text::Server),
                    if status.state == ServerState::Offline {
                        text(language, Text::Offline)
                    } else {
                        text(language, Text::Reachable)
                    }
                ),
                status.state == ServerState::Offline,
                2,
                Severity::Critical,
            ),
        );
    }
    if let Some(m) = metrics {
        let th = &settings.thresholds;
        let checks = [
            (
                opts.temperature,
                "temperature",
                Text::Temperature,
                m.temperature_c,
                server.alerts.temp_c.unwrap_or(th.temp_c),
                1,
            ),
            (
                opts.ram,
                "ram",
                Text::Ram,
                m.memory.as_ref().map(|v| v.pct),
                server.alerts.ram_pct.unwrap_or(th.ram_pct),
                1,
            ),
            (
                opts.cpu,
                "cpu",
                Text::Cpu,
                m.cpu_pct,
                server.alerts.cpu_pct.unwrap_or(th.cpu_pct),
                3,
            ),
        ];
        for (enabled, kind, label, value, threshold, required) in checks {
            if enabled && let Some(value) = value {
                emit_candidate(
                    app,
                    candidate(
                        server,
                        kind.into(),
                        format!("{name}: {}", text(language, label)),
                        threshold_message(language, label, value, threshold),
                        value > threshold,
                        required,
                        Severity::Warning,
                    ),
                );
            }
        }
        if opts.disk {
            for d in &m.disks {
                let threshold = server.alerts.disk_pct.unwrap_or(th.disk_pct);
                emit_candidate(
                    app,
                    candidate(
                        server,
                        format!("disk:{}", d.mount),
                        format!("{name}: {} {}", text(language, Text::Disk), d.mount),
                        format!(
                            "{} {}: {:.1}% {} ({}: {threshold:.0}%)",
                            text(language, Text::Disk),
                            d.mount,
                            d.pct,
                            text(language, Text::Used),
                            text(language, Text::Threshold)
                        ),
                        d.pct > threshold,
                        1,
                        Severity::Warning,
                    ),
                );
            }
        }
        if opts.throttling
            && let Some(t) = &m.throttling
        {
            emit_candidate(
                app,
                candidate(
                    server,
                    "throttling".into(),
                    format!("{name}: {}", text(language, Text::Throttling)),
                    format!(
                        "{} (0x{:x})",
                        text(language, Text::ThrottlingBody),
                        t.raw & 0xf
                    ),
                    t.any_now(),
                    1,
                    Severity::Critical,
                ),
            );
        }
        if opts.containers
            && let Some(docker) = &m.docker
            && docker.error.is_none()
        {
            let engine = app.state::<Arc<AlertEngine>>();
            let (prev_unhealthy, prev_running) = {
                let mut r = engine.inner.lock();
                let unhealthy = r.unhealthy_containers.insert(
                    server.id.clone(),
                    docker
                        .containers
                        .iter()
                        .filter(|c| c.health == crate::collectors::ContainerHealth::Unhealthy)
                        .map(|c| c.name.clone())
                        .collect(),
                );
                let running = r.running_containers.insert(
                    server.id.clone(),
                    docker
                        .containers
                        .iter()
                        .filter(|c| c.state == "running")
                        .map(|c| c.name.clone())
                        .collect(),
                );
                (unhealthy, running)
            };
            if prev_unhealthy.is_some() {
                for c in &docker.containers {
                    emit_candidate(
                        app,
                        candidate(
                            server,
                            format!("container:{}", c.name),
                            format!("{name}: {}", text(language, Text::UnhealthyContainer)),
                            c.name.clone(),
                            c.health == crate::collectors::ContainerHealth::Unhealthy,
                            1,
                            Severity::Warning,
                        ),
                    );
                }
            }
            if let Some(previous) = prev_running {
                for c in &docker.containers {
                    let key = format!("{}:exited:{}", server.id, c.name);
                    let was_alerted = engine.inner.lock().active.contains(&key);
                    if previous.contains(&c.name) || was_alerted {
                        emit_candidate(
                            app,
                            candidate(
                                server,
                                format!("exited:{}", c.name),
                                format!("{name}: {}", text(language, Text::ContainerExited)),
                                c.name.clone(),
                                c.state != "running",
                                1,
                                Severity::Warning,
                            ),
                        );
                    }
                }
            }
        }
    }
    if opts.http {
        for h in http {
            emit_candidate(
                app,
                candidate(
                    server,
                    format!("http:{}", h.name),
                    format!("{name}: HTTP {}", h.name),
                    h.error.clone().unwrap_or_else(|| {
                        format!("{} {:?}", text(language, Text::HttpStatus), h.status)
                    }),
                    !h.ok && h.url.is_some(),
                    2,
                    Severity::Warning,
                ),
            );
            if let Some(days) = h.cert_days_left {
                let threshold = server
                    .http_checks
                    .iter()
                    .find(|c| c.name == h.name)
                    .and_then(|c| c.cert_warn_days)
                    .unwrap_or(opts.cert_expiry_days);
                emit_candidate(
                    app,
                    candidate(
                        server,
                        format!("cert:{}", h.name),
                        format!("{name}: {}", text(language, Text::TlsExpires)),
                        format!("{}: {days} {}", h.name, text(language, Text::DaysRemaining)),
                        days < i64::from(threshold),
                        1,
                        Severity::Warning,
                    ),
                );
            }
        }
    }
}

pub fn tunnel_changed(app: &AppHandle, prev: TunnelState, now: TunnelState) {
    let settings = app.state::<AppState>().config.read().settings.clone();
    if !settings.notifications.wireguard || prev == TunnelState::Unknown {
        return;
    }
    emit_candidate(
        app,
        AlertCandidate {
            server_id: None,
            key: "local:wireguard".into(),
            title: text(settings.language, Text::TunnelDropped).into(),
            body: text(
                settings.language,
                if now == TunnelState::Up {
                    Text::TunnelRestored
                } else {
                    Text::TunnelDown
                },
            )
            .into(),
            failing: prev == TunnelState::Up && now == TunnelState::Down,
            required: 1,
            severity: Severity::Critical,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(failing: bool, required: u32) -> AlertCandidate {
        AlertCandidate {
            server_id: Some("pi".into()),
            key: "pi:offline".into(),
            title: "offline".into(),
            body: "test".into(),
            failing,
            required,
            severity: Severity::Critical,
        }
    }

    #[test]
    fn notifications_localize_thresholds_and_recovery_without_changing_rules() {
        assert_eq!(
            threshold_message(Language::De, Text::Temperature, 75.0, 70.0),
            "Temperatur: 75.0 \u{b0}C (Grenzwert: 70.0 \u{b0}C)"
        );
        assert_eq!(
            threshold_message(Language::En, Text::Cpu, 95.0, 90.0),
            "CPU: 95.0 % (threshold: 90.0 %)"
        );
        let candidate = c(false, 2);
        let (title, body, severity) = notification_content(Language::De, candidate.clone(), true);
        assert_eq!(title, "Wiederhergestellt: offline");
        assert_eq!(body, candidate.body);
        assert_eq!(severity, Severity::Info);
        let (title, _, severity) = notification_content(Language::En, candidate, false);
        assert_eq!(title, "offline");
        assert_eq!(severity, Severity::Critical);
    }

    #[test]
    fn two_failures_recovery_and_debounce() {
        let e = AlertEngine::default();
        let delay = 30 * 60_000;
        assert!(advance(&e, c(true, 2), 1000, delay).is_none());
        assert!(advance(&e, c(true, 2), 2000, delay).is_some());
        assert!(advance(&e, c(true, 2), 3000, delay).is_none());
        assert!(advance(&e, c(true, 2), 2000 + delay, delay).is_some());
        assert!(advance(&e, c(false, 2), 5000 + delay, delay).unwrap().1);
        assert!(advance(&e, c(false, 2), 6000 + delay, delay).is_none());
        assert!(advance(&e, c(true, 2), 7000 + delay, delay).is_none());
        assert!(advance(&e, c(true, 2), 8000 + delay, delay).is_some());
    }

    #[test]
    fn cpu_requires_three_polls() {
        let e = AlertEngine::default();
        assert!(advance(&e, c(true, 3), 0, 100).is_none());
        assert!(advance(&e, c(true, 3), 10, 100).is_none());
        assert!(advance(&e, c(true, 3), 20, 100).is_some());
    }
}
