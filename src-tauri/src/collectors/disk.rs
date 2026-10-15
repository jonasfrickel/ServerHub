use std::collections::HashMap;

use super::{Collector, CollectorState, Disk, Metrics, ParseCtx, ScriptCtx, section_header};
use crate::storage::config::CollectorKind;

/// Parse `df -P -B1` output. Mount points with spaces are supported.
pub fn parse_df(text: &str) -> Vec<Disk> {
    let mut out = Vec::new();
    for line in text
        .lines()
        .skip_while(|l| !l.starts_with("Filesystem"))
        .skip(1)
    {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 6 {
            continue;
        }
        let (Ok(total), Ok(used), Ok(avail)) = (
            parts[1].parse::<u64>(),
            parts[2].parse::<u64>(),
            parts[3].parse::<u64>(),
        ) else {
            continue;
        };
        if total == 0 {
            continue;
        }
        let denom = (used + avail) as f64;
        out.push(Disk {
            filesystem: parts[0].to_string(),
            mount: parts[5..].join(" "),
            total: total as f64,
            used: used as f64,
            available: avail as f64,
            pct: if denom > 0.0 {
                used as f64 / denom * 100.0
            } else {
                0.0
            },
        });
    }
    out
}

pub struct DiskCollector;

impl Collector for DiskCollector {
    fn kind(&self) -> CollectorKind {
        CollectorKind::Disk
    }
    fn sections(&self) -> &'static [&'static str] {
        &["disk"]
    }
    fn script_fragment(&self, _ctx: &ScriptCtx) -> String {
        format!(
            "{}df -P -B1 -x tmpfs -x devtmpfs -x overlay -x squashfs -x efivarfs 2>/dev/null || true\n",
            section_header("disk")
        )
    }
    fn parse(
        &self,
        sections: &HashMap<String, String>,
        _state: &mut CollectorState,
        _ctx: &ParseCtx,
        out: &mut Metrics,
    ) {
        out.disks = sections
            .get("disk")
            .map(|s| parse_df(s))
            .unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::test_util::fixture;

    #[test]
    fn pi_disks() {
        let d = parse_df(&fixture("df_pi.txt"));
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].mount, "/");
        assert!((d[0].pct - 31.71).abs() < 0.01, "{}", d[0].pct);
        assert_eq!(d[1].mount, "/boot/firmware");
        assert_eq!(d[2].mount, "/mnt/data");
    }

    #[test]
    fn oracle_disks() {
        let d = parse_df(&fixture("df_oracle.txt"));
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].filesystem, "/dev/sda1");
    }

    #[test]
    fn spaces_and_garbage() {
        let t = "Filesystem 1-blocks Used Available Capacity Mounted on\n/dev/x 100 50 50 50% /mnt/my disk\nbroken line\n/dev/y a b c d /e\n";
        let d = parse_df(t);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].mount, "/mnt/my disk");
        assert!(parse_df("").is_empty());
    }
}
