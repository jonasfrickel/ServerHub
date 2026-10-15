use std::collections::HashMap;

use super::{Collector, CollectorState, Metrics, ParseCtx, ScriptCtx, section_header};
use crate::storage::config::CollectorKind;

/// Parse `vcgencmd measure_temp` (`temp=47.2'C`) or, as a fallback, the max of
/// `zone=<millidegrees>` lines from `/sys/class/thermal/thermal_zone*/temp`.
pub fn parse_temperature(text: &str) -> Option<(f64, &'static str)> {
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("temp=") {
            let num: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                .collect();
            if let Ok(v) = num.parse::<f64>()
                && (-40.0..=150.0).contains(&v)
            {
                return Some((v, "vcgencmd"));
            }
        }
    }
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("zone="))
        .filter_map(|v| v.trim().parse::<f64>().ok())
        .map(|v| v / 1000.0)
        .filter(|v| (-40.0..=150.0).contains(v))
        .reduce(f64::max)
        .map(|v| (v, "thermal_zone"))
}

pub struct TemperatureCollector;

impl Collector for TemperatureCollector {
    fn kind(&self) -> CollectorKind {
        CollectorKind::Temperature
    }
    fn sections(&self) -> &'static [&'static str] {
        &["temperature"]
    }
    fn script_fragment(&self, _ctx: &ScriptCtx) -> String {
        format!(
            "{}vcgencmd measure_temp 2>/dev/null || true\nfor z in /sys/class/thermal/thermal_zone*/temp; do [ -r \"$z\" ] && echo \"zone=$(cat \"$z\" 2>/dev/null)\"; done 2>/dev/null || true\n",
            section_header("temperature")
        )
    }
    fn parse(
        &self,
        sections: &HashMap<String, String>,
        _state: &mut CollectorState,
        _ctx: &ParseCtx,
        out: &mut Metrics,
    ) {
        if let Some((v, src)) = sections
            .get("temperature")
            .and_then(|s| parse_temperature(s))
        {
            out.temperature_c = Some(v);
            out.temperature_source = Some(src.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::test_util::fixture;

    #[test]
    fn vcgencmd_preferred() {
        let t = format!("{}zone=52000\n", fixture("vcgencmd_measure_temp.txt"));
        assert_eq!(parse_temperature(&t), Some((47.2, "vcgencmd")));
    }

    #[test]
    fn thermal_zone_fallback_takes_max() {
        assert_eq!(
            parse_temperature("zone=41234\nzone=48500\nzone=\n"),
            Some((48.5, "thermal_zone"))
        );
    }

    #[test]
    fn oracle_has_none() {
        assert_eq!(parse_temperature(&fixture("thermal_oracle.txt")), None);
        assert_eq!(parse_temperature("VCHI initialization failed\n"), None);
        assert_eq!(parse_temperature("zone=999999\n"), None);
    }
}
