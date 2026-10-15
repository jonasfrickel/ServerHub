use std::collections::HashMap;

use super::{
    Collector, CollectorState, Metrics, NetInterface, Network, ParseCtx, ScriptCtx, section_header,
};
use crate::storage::config::CollectorKind;

/// Parse `/proc/net/dev` → interface → (rx_bytes, tx_bytes).
pub fn parse_net_dev(text: &str) -> Vec<(String, u64, u64)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name.contains('|') {
            continue;
        }
        let f: Vec<&str> = rest.split_whitespace().collect();
        if f.len() < 9 {
            continue;
        }
        if let (Ok(rx), Ok(tx)) = (f[0].parse::<u64>(), f[8].parse::<u64>()) {
            out.push((name.to_string(), rx, tx));
        }
    }
    out
}

/// Pattern match for exclusion: `veth*` = prefix, otherwise exact.
pub fn excluded(name: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| match p.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => name == p,
    })
}

pub struct NetworkCollector;

impl Collector for NetworkCollector {
    fn kind(&self) -> CollectorKind {
        CollectorKind::Network
    }
    fn sections(&self) -> &'static [&'static str] {
        &["network"]
    }
    fn script_fragment(&self, _ctx: &ScriptCtx) -> String {
        format!(
            "{}cat /proc/net/dev 2>/dev/null || true\n",
            section_header("network")
        )
    }
    fn parse(
        &self,
        sections: &HashMap<String, String>,
        state: &mut CollectorState,
        ctx: &ParseCtx,
        out: &mut Metrics,
    ) {
        let Some(text) = sections.get("network") else {
            return;
        };
        let cur: Vec<_> = parse_net_dev(text)
            .into_iter()
            .filter(|(n, _, _)| !excluded(n, ctx.network_exclude))
            .collect();
        if cur.is_empty() {
            return;
        }
        let prev = state.net.take();
        let dt = prev
            .as_ref()
            .map(|(t, _)| ctx.now.saturating_duration_since(*t).as_secs_f64())
            .filter(|d| *d > 0.5);
        let mut ifaces = Vec::new();
        let (mut rx_sum, mut tx_sum, mut have_rate) = (0.0, 0.0, false);
        for (name, rx, tx) in &cur {
            let rates = match (&prev, dt) {
                (Some((_, map)), Some(dt)) => map.get(name).and_then(|(prx, ptx)| {
                    (rx >= prx && tx >= ptx)
                        .then(|| ((rx - prx) as f64 / dt, (tx - ptx) as f64 / dt))
                }),
                _ => None,
            };
            if let Some((r, t)) = rates {
                rx_sum += r;
                tx_sum += t;
                have_rate = true;
            }
            ifaces.push(NetInterface {
                name: name.clone(),
                rx_bps: rates.map(|r| r.0),
                tx_bps: rates.map(|r| r.1),
                rx_total: *rx as f64,
                tx_total: *tx as f64,
            });
        }
        state.net = Some((
            ctx.now,
            cur.into_iter().map(|(n, r, t)| (n, (r, t))).collect(),
        ));
        out.network = Some(Network {
            interfaces: ifaces,
            rx_bps: have_rate.then_some(rx_sum),
            tx_bps: have_rate.then_some(tx_sum),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::test_util::fixture;
    use crate::storage::config::default_network_exclude;

    #[test]
    fn parses_all_interfaces() {
        let v = parse_net_dev(&fixture("net_dev_pi_1.txt"));
        assert_eq!(v.len(), 7);
        assert_eq!(v[1], ("eth0".into(), 9_823_412_341, 4_412_341_234));
        assert!(parse_net_dev("").is_empty());
        assert!(parse_net_dev("eth0: 1 2\n").is_empty());
    }

    #[test]
    fn exclusion_patterns() {
        let p = default_network_exclude();
        assert!(excluded("lo", &p));
        assert!(excluded("veth12ab", &p));
        assert!(excluded("br-1234", &p));
        assert!(excluded("docker0", &p));
        assert!(!excluded("eth0", &p));
        assert!(!excluded("wg0", &p));
        assert!(!excluded("lo0", &p));
    }
}
