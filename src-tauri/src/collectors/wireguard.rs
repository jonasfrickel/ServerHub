//! WireGuard peers from `wg show all dump`.
//!
//! SECURITY: the dump's interface lines contain the interface PRIVATE key and
//! peer lines may contain preshared keys. Those fields are skipped during
//! parsing and never stored, logged or sent to the frontend.

use std::collections::HashMap;

use super::{
    Collector, CollectorState, Metrics, ParseCtx, ScriptCtx, WgPeer, WireguardStatus,
    section_error, section_header, shorten_key,
};
use crate::storage::config::CollectorKind;

pub const ACTIVE_WINDOW_S: u64 = 180;

/// Restrict remote status commands to a small set of known-safe argument
/// vectors. No shells, environment assignments, pipes, substitutions or flags.
pub fn validated_command(cmd: &str) -> Option<String> {
    let args: Vec<&str> = cmd.split_whitespace().collect();
    match args.as_slice() {
        ["wg", "show", "all", "dump"] => Some("wg show all dump".into()),
        ["docker", "exec", container, "wg", "show", "all", "dump"]
            if !container.is_empty()
                && !container.starts_with('-')
                && container.len() <= 128
                && container
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) =>
        {
            Some(format!("docker exec {container} wg show all dump"))
        }
        _ => None,
    }
}

pub fn parse_wg_dump(text: &str, unix_now: i64) -> WireguardStatus {
    let mut st = WireguardStatus::default();
    if section_error(text) {
        st.error = Some("wg not accessible (container missing or permission denied)".into());
        return st;
    }
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        // interface line: iface, private-key, public-key, listen-port, fwmark (5 fields) → skipped
        if f.len() < 9 {
            continue;
        }
        // peer line: iface, public-key, preshared-key, endpoint, allowed-ips, handshake, rx, tx, keepalive
        let handshake: i64 = f[5].parse().unwrap_or(0);
        let ago = (handshake > 0).then(|| (unix_now - handshake).max(0) as u64);
        if ago.is_some_and(|a| a < ACTIVE_WINDOW_S) {
            st.active += 1;
        }
        st.peers.push(WgPeer {
            interface: f[0].to_string(),
            public_key: shorten_key(f[1]),
            endpoint: (f[3] != "(none)").then(|| f[3].to_string()),
            allowed_ips: f[4].to_string(),
            handshake_ago_s: ago,
            rx: f[6].parse::<u64>().unwrap_or(0) as f64,
            tx: f[7].parse::<u64>().unwrap_or(0) as f64,
        });
    }
    st
}

pub struct WireguardCollector;

impl Collector for WireguardCollector {
    fn kind(&self) -> CollectorKind {
        CollectorKind::Wireguard
    }
    fn sections(&self) -> &'static [&'static str] {
        &["wireguard"]
    }
    fn script_fragment(&self, ctx: &ScriptCtx) -> String {
        let cmd = validated_command(ctx.wireguard_cmd).unwrap_or_else(|| "wg show all dump".into());
        format!(
            "{}({cmd} 2>/dev/null || sudo -n {cmd} 2>/dev/null || wg show all dump 2>/dev/null || sudo -n wg show all dump 2>/dev/null) || echo '@@ERR:wireguard@@'\n",
            section_header("wireguard")
        )
    }
    fn parse(
        &self,
        sections: &HashMap<String, String>,
        _state: &mut CollectorState,
        ctx: &ParseCtx,
        out: &mut Metrics,
    ) {
        out.wireguard = sections
            .get("wireguard")
            .map(|s| parse_wg_dump(s, ctx.unix_now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::test_util::fixture;

    #[test]
    fn pi_peers_without_secrets() {
        let now = 1_800_000_000;
        let text = fixture("wg_dump_pi.txt")
            .replace("@@NOW_MINUS_60@@", &(now - 60).to_string())
            .replace("@@NOW_MINUS_3600@@", &(now - 3600).to_string());
        let st = parse_wg_dump(&text, now);
        assert_eq!(st.peers.len(), 3);
        assert_eq!(st.active, 1);
        assert_eq!(st.peers[0].handshake_ago_s, Some(60));
        assert_eq!(st.peers[0].endpoint.as_deref(), Some("198.51.100.23:61234"));
        assert_eq!(st.peers[1].handshake_ago_s, None);
        assert_eq!(st.peers[1].endpoint, None);
        assert_eq!(st.peers[2].allowed_ips, "10.20.30.4/32, fd00::4/128");
        assert!(st.peers[0].public_key.ends_with('…'));
        let dump = format!("{st:?}");
        assert!(!dump.contains("PRIVATE"), "private key leaked");
        assert!(!dump.contains("PRESHARED"), "preshared key leaked");
    }

    #[test]
    fn error_and_empty() {
        assert!(parse_wg_dump("@@ERR:wireguard@@\n", 0).error.is_some());
        let st = parse_wg_dump("", 0);
        assert!(st.peers.is_empty() && st.error.is_none());
    }

    #[test]
    fn command_rejects_shell_input() {
        assert_eq!(
            validated_command("docker exec wg-easy wg show all dump").as_deref(),
            Some("docker exec wg-easy wg show all dump")
        );
        assert!(validated_command("docker exec wg-easy;rm wg show all dump").is_none());
        assert!(validated_command("docker exec $(whoami) wg show all dump").is_none());
        assert!(validated_command("docker exec -i wg show all dump").is_none());
    }
}
