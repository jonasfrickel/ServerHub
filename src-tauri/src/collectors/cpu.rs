use std::collections::HashMap;

use super::{Collector, CollectorState, Metrics, ParseCtx, ScriptCtx, section_header};
use crate::storage::config::CollectorKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuCounters {
    pub total: u64,
    pub idle: u64,
}

/// Parse the aggregate `cpu` line of `/proc/stat`.
pub fn parse_proc_stat(text: &str) -> Option<CpuCounters> {
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let vals: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .map(|v| v.parse::<u64>())
        .collect::<Result<_, _>>()
        .ok()?;
    if vals.len() < 4 {
        return None;
    }
    // user nice system idle iowait irq softirq steal (guest* already in user/nice)
    let total: u64 = vals.iter().take(8).sum();
    let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
    Some(CpuCounters { total, idle })
}

pub fn cpu_pct(prev: CpuCounters, cur: CpuCounters) -> Option<f64> {
    let dt = cur.total.checked_sub(prev.total)?;
    let di = cur.idle.checked_sub(prev.idle)?;
    if dt == 0 || di > dt {
        return None;
    }
    Some(((dt - di) as f64 / dt as f64 * 100.0).clamp(0.0, 100.0))
}

pub struct CpuCollector;

impl Collector for CpuCollector {
    fn kind(&self) -> CollectorKind {
        CollectorKind::Cpu
    }
    fn sections(&self) -> &'static [&'static str] {
        &["nproc", "cpu"]
    }
    fn script_fragment(&self, _ctx: &ScriptCtx) -> String {
        format!(
            "{}nproc 2>/dev/null || true\n{}head -n1 /proc/stat 2>/dev/null || true\n",
            section_header("nproc"),
            section_header("cpu")
        )
    }
    fn parse(
        &self,
        sections: &HashMap<String, String>,
        state: &mut CollectorState,
        _ctx: &ParseCtx,
        out: &mut Metrics,
    ) {
        out.cores = sections
            .get("nproc")
            .and_then(|s| s.trim().parse::<u32>().ok())
            .filter(|n| *n > 0);
        let Some(cur) = sections.get("cpu").and_then(|s| parse_proc_stat(s)) else {
            return;
        };
        if let Some(prev) = state.cpu {
            out.cpu_pct = cpu_pct(prev, cur);
        }
        state.cpu = Some(cur);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::test_util::fixture;

    #[test]
    fn parses_pi_and_oracle() {
        let a = parse_proc_stat(&fixture("proc_stat_pi_1.txt")).unwrap();
        let b = parse_proc_stat(&fixture("proc_stat_pi_2.txt")).unwrap();
        assert_eq!(b.total - a.total, 500);
        assert_eq!(cpu_pct(a, b), Some(30.0));
        assert!(parse_proc_stat(&fixture("proc_stat_oracle.txt")).is_some());
    }

    #[test]
    fn handles_reset_and_garbage() {
        let a = CpuCounters {
            total: 100,
            idle: 50,
        };
        let b = CpuCounters {
            total: 90,
            idle: 40,
        };
        assert_eq!(cpu_pct(a, b), None);
        assert_eq!(cpu_pct(a, a), None);
        assert!(parse_proc_stat("").is_none());
        assert!(parse_proc_stat("cpu  a b c").is_none());
        assert!(parse_proc_stat("cpu0 1 2 3 4").is_none());
    }
}
