use std::collections::HashMap;

use super::{
    Collector, CollectorState, LoadAverage, Metrics, ParseCtx, ScriptCtx, SecurityUpdates,
    section_error, section_header,
};
use crate::storage::config::CollectorKind;

fn nonnegative(value: &str) -> Option<f64> {
    value
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite() && *number >= 0.0)
}

pub struct SystemCollector;

impl Collector for SystemCollector {
    fn kind(&self) -> CollectorKind {
        CollectorKind::System
    }

    fn sections(&self) -> &'static [&'static str] {
        &["uptime", "load_average"]
    }

    fn script_fragment(&self, _ctx: &ScriptCtx) -> String {
        format!(
            "{}cat /proc/uptime 2>/dev/null || true\n{}cat /proc/loadavg 2>/dev/null || true\n",
            section_header("uptime"),
            section_header("load_average")
        )
    }

    fn parse(
        &self,
        sections: &HashMap<String, String>,
        _state: &mut CollectorState,
        _ctx: &ParseCtx,
        out: &mut Metrics,
    ) {
        out.uptime_s = sections
            .get("uptime")
            .and_then(|value| value.split_whitespace().next())
            .and_then(nonnegative);
        out.load_average = sections.get("load_average").and_then(|value| {
            let mut values = value.split_whitespace();
            Some(LoadAverage {
                one: nonnegative(values.next()?)?,
                five: nonnegative(values.next()?)?,
                fifteen: nonnegative(values.next()?)?,
            })
        });
    }
}

fn parse_updates(report: &str) -> Option<SecurityUpdates> {
    if section_error(report) {
        return None;
    }
    let mut total = None;
    let mut security = None;
    let mut updated_at = None;
    for line in report.lines().map(str::trim) {
        if let Some(timestamp) = line.strip_prefix("updated_at=") {
            updated_at = timestamp
                .parse::<i64>()
                .ok()
                .filter(|timestamp| *timestamp > 0)
                .and_then(|timestamp| timestamp.checked_mul(1000));
        }
        let Some((count, message)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let Ok(count) = count.parse::<u32>() else {
            continue;
        };
        if [
            "packages can be updated.",
            "package can be updated.",
            "updates can be applied immediately.",
            "update can be applied immediately.",
        ]
        .contains(&message)
        {
            total = Some(count);
        } else if [
            "updates are security updates.",
            "update is a security update.",
            "of these updates are security updates.",
            "of these updates are standard security updates.",
            "of these updates is a standard security update.",
        ]
        .contains(&message)
        {
            security = Some(count);
        }
    }
    let total = total?;
    let security = security.or_else(|| (total == 0).then_some(0))?;
    (security <= total).then_some(SecurityUpdates {
        total,
        security,
        updated_at,
    })
}

pub struct UpdatesCollector;

impl Collector for UpdatesCollector {
    fn kind(&self) -> CollectorKind {
        CollectorKind::Updates
    }

    fn sections(&self) -> &'static [&'static str] {
        &["security_updates"]
    }

    fn script_fragment(&self, _ctx: &ScriptCtx) -> String {
        format!(
            "{}if test -r /var/lib/update-notifier/updates-available; then\ncat /var/lib/update-notifier/updates-available 2>/dev/null || echo '@@ERR:updates@@'\nstat -c 'updated_at=%Y' /var/lib/update-notifier/updates-available 2>/dev/null || true\nelse echo '@@ERR:updates_unavailable@@'; fi\n",
            section_header("security_updates")
        )
    }

    fn parse(
        &self,
        sections: &HashMap<String, String>,
        _state: &mut CollectorState,
        _ctx: &ParseCtx,
        out: &mut Metrics,
    ) {
        out.security_updates = sections
            .get("security_updates")
            .and_then(|report| parse_updates(report));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(output: &str) -> Metrics {
        super::super::parse_output(
            output,
            &[CollectorKind::System, CollectorKind::Updates],
            &mut CollectorState::default(),
            &ParseCtx {
                now: std::time::Instant::now(),
                unix_now: 0,
                network_exclude: &[],
            },
        )
    }

    #[test]
    fn linux_system_metrics_and_cached_updates() {
        let metrics = parse(include_str!("../../tests/fixtures/system_linux.txt"));
        assert_eq!(metrics.uptime_s, Some(172800.25));
        assert_eq!(
            metrics.load_average,
            Some(LoadAverage {
                one: 0.25,
                five: 1.5,
                fifteen: 2.75
            })
        );
        assert_eq!(
            metrics.security_updates,
            Some(SecurityUpdates {
                total: 26,
                security: 6,
                updated_at: Some(1_800_000_000_000),
            })
        );
    }

    #[test]
    fn missing_or_invalid_data_never_becomes_zero() {
        for output in [
            "",
            "@@SECTION:uptime@@\nNaN\n@@SECTION:load_average@@\n1 -1 3\n",
            "@@SECTION:uptime@@\n-1\n@@SECTION:load_average@@\ninf 1 2\n",
        ] {
            let metrics = parse(output);
            assert!(metrics.uptime_s.is_none());
            assert!(metrics.load_average.is_none());
            assert!(metrics.security_updates.is_none());
        }
        for report in [
            "",
            "@@ERR:updates_unavailable@@",
            "26 updates can be applied immediately.",
            "2 packages can be updated.\n3 updates are security updates.",
        ] {
            assert!(parse_updates(report).is_none(), "{report}");
        }
        assert_eq!(
            parse_updates("0 updates can be applied immediately.")
                .unwrap()
                .security,
            0
        );
        assert_eq!(
            parse_updates("3 packages can be updated.\n1 update is a security update.")
                .unwrap()
                .security,
            1
        );
    }

    #[test]
    fn updates_only_read_cached_data() {
        let script = UpdatesCollector.script_fragment(&ScriptCtx {
            wireguard_cmd: "unused",
        });
        for forbidden in ["sudo", "apt-get", "apt update", "apt-check", "apt upgrade"] {
            assert!(!script.contains(forbidden));
        }
        let metrics = parse("");
        let json = serde_json::to_value(metrics).unwrap();
        assert!(json.get("uptime_s").is_none());
        assert!(json.get("load_average").is_none());
    }
}
