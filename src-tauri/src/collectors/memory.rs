use std::collections::HashMap;

use super::{Collector, CollectorState, Memory, Metrics, ParseCtx, ScriptCtx, section_header};
use crate::storage::config::CollectorKind;

/// Parse `/proc/meminfo` (kB values) into a [`Memory`] with bytes.
pub fn parse_meminfo(text: &str) -> Option<Memory> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        if let Some(n) = v
            .split_whitespace()
            .next()
            .and_then(|n| n.parse::<u64>().ok())
        {
            map.insert(k.trim().to_string(), n * 1024);
        }
    }
    let total = *map.get("MemTotal")? as f64;
    let available = *map.get("MemAvailable")? as f64;
    if total <= 0.0 {
        return None;
    }
    let used = (total - available).max(0.0);
    let swap_total = map.get("SwapTotal").copied().unwrap_or(0) as f64;
    let swap_free = map.get("SwapFree").copied().unwrap_or(0) as f64;
    let swap_used = (swap_total - swap_free).max(0.0);
    Some(Memory {
        total,
        used,
        available,
        pct: used / total * 100.0,
        swap_total,
        swap_used,
        swap_pct: (swap_total > 0.0).then(|| swap_used / swap_total * 100.0),
    })
}

pub struct MemoryCollector;

impl Collector for MemoryCollector {
    fn kind(&self) -> CollectorKind {
        CollectorKind::Memory
    }
    fn sections(&self) -> &'static [&'static str] {
        &["memory"]
    }
    fn script_fragment(&self, _ctx: &ScriptCtx) -> String {
        format!(
            "{}grep -E '^(MemTotal|MemAvailable|SwapTotal|SwapFree):' /proc/meminfo 2>/dev/null || true\n",
            section_header("memory")
        )
    }
    fn parse(
        &self,
        sections: &HashMap<String, String>,
        _state: &mut CollectorState,
        _ctx: &ParseCtx,
        out: &mut Metrics,
    ) {
        out.memory = sections.get("memory").and_then(|s| parse_meminfo(s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::test_util::fixture;

    #[test]
    fn pi_with_swap() {
        let m = parse_meminfo(&fixture("meminfo_pi.txt")).unwrap();
        assert_eq!(m.total, 3_884_620.0 * 1024.0);
        assert!((m.pct - 37.91).abs() < 0.01, "{}", m.pct);
        assert!((m.swap_pct.unwrap() - 5.47).abs() < 0.01);
    }

    #[test]
    fn oracle_without_swap() {
        let m = parse_meminfo(&fixture("meminfo_oracle.txt")).unwrap();
        assert_eq!(m.swap_pct, None);
        assert!(m.pct > 10.0 && m.pct < 12.0, "{}", m.pct);
    }

    #[test]
    fn missing_fields() {
        assert!(parse_meminfo("").is_none());
        assert!(parse_meminfo("MemTotal: 100 kB\n").is_none());
        assert!(parse_meminfo("MemTotal: 0 kB\nMemAvailable: 0 kB\n").is_none());
    }
}
