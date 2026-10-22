//! Agentless metric collection: every poll runs ONE combined shell script in a
//! single exec channel. Each collector contributes a failure-tolerant fragment
//! whose output is delimited by `@@SECTION:<name>@@` and parsed independently.

pub mod capabilities;
mod cpu;
mod disk;
mod docker;
mod memory;
mod network;
mod system;
mod temperature;
mod throttling;
pub mod types;
pub mod wireguard;

use std::collections::HashMap;
use std::time::Instant;

pub use types::*;

use crate::storage::config::{CollectorKind, ServerConfig};

pub const END_MARKER: &str = "@@END@@";
pub const ERR_PREFIX: &str = "@@ERR:";

/// Interface → (rx_bytes, tx_bytes) at a point in time.
pub type NetCounters = (Instant, HashMap<String, (u64, u64)>);

/// Per-server state for delta-based metrics (CPU, network).
#[derive(Debug, Default, Clone)]
pub struct CollectorState {
    pub cpu: Option<cpu::CpuCounters>,
    pub net: Option<NetCounters>,
}

pub struct ScriptCtx<'a> {
    pub wireguard_cmd: &'a str,
}

pub struct ParseCtx<'a> {
    pub now: Instant,
    pub unix_now: i64,
    pub network_exclude: &'a [String],
}

pub trait Collector: Send + Sync {
    fn kind(&self) -> CollectorKind;
    /// Section names this collector emits (usually one).
    fn sections(&self) -> &'static [&'static str];
    /// Shell fragment. Must never fail the overall script (`2>/dev/null || true`).
    fn script_fragment(&self, ctx: &ScriptCtx) -> String;
    fn parse(
        &self,
        sections: &HashMap<String, String>,
        state: &mut CollectorState,
        ctx: &ParseCtx,
        out: &mut Metrics,
    );
}

pub fn collector(kind: CollectorKind) -> Box<dyn Collector> {
    match kind {
        CollectorKind::Cpu => Box::new(cpu::CpuCollector),
        CollectorKind::Memory => Box::new(memory::MemoryCollector),
        CollectorKind::Temperature => Box::new(temperature::TemperatureCollector),
        CollectorKind::Disk => Box::new(disk::DiskCollector),
        CollectorKind::Network => Box::new(network::NetworkCollector),
        CollectorKind::Throttling => Box::new(throttling::ThrottlingCollector),
        CollectorKind::Docker => Box::new(docker::DockerCollector),
        CollectorKind::Wireguard => Box::new(wireguard::WireguardCollector),
        CollectorKind::System => Box::new(system::SystemCollector),
        CollectorKind::Updates => Box::new(system::UpdatesCollector),
    }
}

pub const DEFAULT_WG_CMD: &str = "docker exec wg-easy wg show all dump";

pub fn section_header(name: &str) -> String {
    format!("echo '@@SECTION:{name}@@'\n")
}

/// Build the combined poll script for a server's enabled collectors.
pub fn build_script(server: &ServerConfig, enabled: &[CollectorKind]) -> String {
    let ctx = ScriptCtx {
        wireguard_cmd: server.wireguard_cmd.as_deref().unwrap_or(DEFAULT_WG_CMD),
    };
    let mut script = String::from("export LC_ALL=C\nexec 2>/dev/null\n");
    for kind in enabled {
        script.push_str(&collector(*kind).script_fragment(&ctx));
    }
    script.push_str(&format!("echo '{END_MARKER}'\n"));
    script
}

/// Split script output into named sections. Content before the first header is ignored.
pub fn split_sections(output: &str) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    let mut current: Option<String> = None;
    for line in output.lines() {
        if let Some(name) = line
            .trim()
            .strip_prefix("@@SECTION:")
            .and_then(|r| r.strip_suffix("@@"))
        {
            current = Some(name.to_string());
            map.entry(name.to_string()).or_default();
            continue;
        }
        if line.trim() == END_MARKER {
            current = None;
            continue;
        }
        if let Some(c) = &current
            && let Some(buf) = map.get_mut(c)
        {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    map
}

/// Returns the failure marker name if a section reports `@@ERR:<name>@@`.
pub fn section_error(section: &str) -> bool {
    section.lines().any(|l| l.trim().starts_with(ERR_PREFIX))
}

/// Parse a full poll output.
pub fn parse_output(
    output: &str,
    enabled: &[CollectorKind],
    state: &mut CollectorState,
    ctx: &ParseCtx,
) -> Metrics {
    let sections = split_sections(output);
    let mut m = Metrics {
        ts: ctx.unix_now * 1000,
        ..Default::default()
    };
    for kind in enabled {
        collector(*kind).parse(&sections, state, ctx, &mut m);
    }
    m
}

pub fn shorten_key(k: &str) -> String {
    let short: String = k.chars().take(8).collect();
    format!("{short}…")
}

#[cfg(test)]
pub(crate) mod test_util {
    use std::path::PathBuf;

    pub fn fixture(name: &str) -> String {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        std::fs::read_to_string(&p).unwrap_or_else(|_| panic!("fixture {name} missing"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::config::default_network_exclude;
    use test_util::fixture;

    fn poll_output(parts: &[(&str, String)]) -> String {
        let mut s = String::from("motd noise\n");
        for (name, body) in parts {
            s.push_str(&format!("@@SECTION:{name}@@\n{body}"));
        }
        s.push_str("@@END@@\n");
        s
    }

    #[test]
    fn split_handles_noise_and_empty_sections() {
        let out = "garbage\n@@SECTION:a@@\nx\ny\n@@SECTION:b@@\n@@END@@\ntrailing\n";
        let m = split_sections(out);
        assert_eq!(m["a"], "x\ny\n");
        assert_eq!(m["b"], "");
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn script_contains_only_enabled_fragments_and_is_fault_tolerant() {
        let cfg =
            crate::storage::config::parse(include_str!("../../../config.example.yaml")).unwrap();
        let pi = &cfg.servers[0];
        let s = build_script(pi, &pi.collectors);
        for name in [
            "cpu",
            "memory",
            "temperature",
            "disk",
            "network",
            "throttling",
            "docker",
            "wireguard",
        ] {
            assert!(s.contains(&format!("@@SECTION:{name}@@")), "{name}");
        }
        assert!(s.contains("docker exec wg-easy wg show all dump"));
        assert!(s.ends_with("echo '@@END@@'\n"));
        let oracle = &cfg.servers[1];
        let s = build_script(oracle, &oracle.collectors);
        assert!(!s.contains("docker"));
        assert!(!s.contains("get_throttled"));
    }

    #[test]
    fn full_pi_poll_two_cycles() {
        let all = CollectorKind::ALL.to_vec();
        let excl = default_network_exclude();
        let mut state = CollectorState::default();
        let t0 = Instant::now();
        let now = 1_800_000_000;
        let wg = fixture("wg_dump_pi.txt")
            .replace("@@NOW_MINUS_60@@", &(now - 60).to_string())
            .replace("@@NOW_MINUS_3600@@", &(now - 3600).to_string());
        let make = |stat: &str, net: &str| {
            poll_output(&[
                ("nproc", "4\n".into()),
                ("cpu", fixture(stat)),
                ("memory", fixture("meminfo_pi.txt")),
                (
                    "temperature",
                    format!("{}zone=46000\n", fixture("vcgencmd_measure_temp.txt")),
                ),
                ("disk", fixture("df_pi.txt")),
                ("network", fixture(net)),
                ("throttling", fixture("vcgencmd_get_throttled.txt")),
                ("docker", fixture("docker_ps_pi.jsonl")),
                ("wireguard", wg.clone()),
            ])
        };
        let ctx = ParseCtx {
            now: t0,
            unix_now: now,
            network_exclude: &excl,
        };
        let m1 = parse_output(
            &make("proc_stat_pi_1.txt", "net_dev_pi_1.txt"),
            &all,
            &mut state,
            &ctx,
        );
        assert_eq!(m1.cpu_pct, None, "first poll has no CPU delta");
        assert_eq!(m1.cores, Some(4));
        assert_eq!(m1.temperature_c, Some(47.2));
        assert_eq!(m1.disks.len(), 3);
        assert!(m1.network.as_ref().unwrap().rx_bps.is_none());
        assert!(m1.throttling.as_ref().unwrap().under_voltage_now);
        assert_eq!(m1.docker.as_ref().unwrap().running, 5);
        assert_eq!(m1.wireguard.as_ref().unwrap().active, 1);

        let ctx2 = ParseCtx {
            now: t0 + std::time::Duration::from_secs(20),
            unix_now: now + 20,
            network_exclude: &excl,
        };
        let m2 = parse_output(
            &make("proc_stat_pi_2.txt", "net_dev_pi_2.txt"),
            &all,
            &mut state,
            &ctx2,
        );
        let cpu = m2.cpu_pct.unwrap();
        assert!((cpu - 30.0).abs() < 0.01, "cpu {cpu}");
        let net = m2.network.unwrap();
        // eth0 + wlan0 + wg0 (lo/docker/br-/veth excluded): rx delta = 2_000_000 + 0 + 100_000 over 20 s
        assert!(
            (net.rx_bps.unwrap() - 105_000.0).abs() < 1.0,
            "{:?}",
            net.rx_bps
        );
    }

    #[test]
    fn oracle_poll_without_optional_tools() {
        let enabled = vec![
            CollectorKind::Cpu,
            CollectorKind::Memory,
            CollectorKind::Temperature,
            CollectorKind::Disk,
            CollectorKind::Network,
        ];
        let out = poll_output(&[
            ("nproc", "4\n".into()),
            ("cpu", fixture("proc_stat_oracle.txt")),
            ("memory", fixture("meminfo_oracle.txt")),
            ("temperature", String::new()),
            ("disk", fixture("df_oracle.txt")),
            ("network", String::new()),
        ]);
        let mut state = CollectorState::default();
        let ctx = ParseCtx {
            now: Instant::now(),
            unix_now: 0,
            network_exclude: &[],
        };
        let m = parse_output(&out, &enabled, &mut state, &ctx);
        assert_eq!(m.temperature_c, None);
        let mem = m.memory.clone().unwrap();
        assert_eq!(mem.swap_pct, None);
        assert_eq!(m.root_disk().unwrap().mount, "/");
        assert!(m.network.is_none() || m.network.as_ref().unwrap().interfaces.is_empty());
    }

    #[test]
    fn completely_empty_output_never_panics() {
        let mut state = CollectorState::default();
        let ctx = ParseCtx {
            now: Instant::now(),
            unix_now: 0,
            network_exclude: &[],
        };
        let m = parse_output("", &CollectorKind::ALL, &mut state, &ctx);
        assert_eq!(m.cpu_pct, None);
        assert!(m.disks.is_empty());
        let m = parse_output(
            "@@SECTION:cpu@@\nnonsense\n@@SECTION:memory@@\nMemTotal: x kB\n",
            &CollectorKind::ALL,
            &mut state,
            &ctx,
        );
        assert_eq!(m.cpu_pct, None);
        assert!(m.memory.is_none());
    }
}
