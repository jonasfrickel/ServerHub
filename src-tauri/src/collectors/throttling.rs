use std::collections::HashMap;

use super::{Collector, CollectorState, Metrics, ParseCtx, ScriptCtx, Throttling, section_header};
use crate::storage::config::CollectorKind;

/// Decode `vcgencmd get_throttled` (`throttled=0x50005`).
pub fn parse_throttled(text: &str) -> Option<Throttling> {
    let line = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("throttled="))?;
    let raw = u32::from_str_radix(line.trim().trim_start_matches("0x"), 16).ok()?;
    let bit = |n: u32| raw & (1 << n) != 0;
    Some(Throttling {
        raw,
        under_voltage_now: bit(0),
        freq_capped_now: bit(1),
        throttled_now: bit(2),
        soft_temp_limit_now: bit(3),
        under_voltage_occurred: bit(16),
        freq_capped_occurred: bit(17),
        throttled_occurred: bit(18),
        soft_temp_limit_occurred: bit(19),
    })
}

pub struct ThrottlingCollector;

impl Collector for ThrottlingCollector {
    fn kind(&self) -> CollectorKind {
        CollectorKind::Throttling
    }
    fn sections(&self) -> &'static [&'static str] {
        &["throttling"]
    }
    fn script_fragment(&self, _ctx: &ScriptCtx) -> String {
        format!(
            "{}vcgencmd get_throttled 2>/dev/null || true\n",
            section_header("throttling")
        )
    }
    fn parse(
        &self,
        sections: &HashMap<String, String>,
        _state: &mut CollectorState,
        _ctx: &ParseCtx,
        out: &mut Metrics,
    ) {
        out.throttling = sections.get("throttling").and_then(|s| parse_throttled(s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::test_util::fixture;

    #[test]
    fn decodes_bits() {
        let t = parse_throttled(&fixture("vcgencmd_get_throttled.txt")).unwrap();
        assert_eq!(t.raw, 0x50005);
        assert!(t.under_voltage_now && t.throttled_now);
        assert!(!t.freq_capped_now && !t.soft_temp_limit_now);
        assert!(t.under_voltage_occurred && t.throttled_occurred);
        assert!(!t.freq_capped_occurred && !t.soft_temp_limit_occurred);
        assert!(t.any_now() && t.any_occurred());
    }

    #[test]
    fn healthy_and_invalid() {
        let t = parse_throttled("throttled=0x0\n").unwrap();
        assert!(!t.any_now() && !t.any_occurred());
        assert!(parse_throttled("").is_none());
        assert!(parse_throttled("throttled=zz").is_none());
    }
}
