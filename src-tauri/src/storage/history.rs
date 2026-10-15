//! Metric history: one row per (server, ts, metric), retention-based pruning
//! and bucketed downsampling for chart ranges > 1 h.

use rusqlite::params;
use serde::Serialize;
use ts_rs::TS;

use super::db::{Db, now_ms};
use crate::collectors::Metrics;
use crate::error::AppResult;

pub const METRICS: [&str; 8] = [
    "cpu",
    "mem",
    "swap",
    "temp",
    "disk_root",
    "net_rx",
    "net_tx",
    "latency",
];

/// Max points returned per series.
const MAX_POINTS: i64 = 360;

#[derive(Debug, Clone, Serialize, TS, PartialEq)]
#[ts(export)]
pub struct Series {
    pub metric: String,
    /// Unix seconds (uPlot convention)
    pub ts: Vec<f64>,
    pub values: Vec<f64>,
}

/// Extract the stored scalar samples from a poll result.
pub fn samples_from(m: &Metrics, latency_ms: Option<f64>) -> Vec<(&'static str, f64)> {
    let mut v = Vec::new();
    if let Some(c) = m.cpu_pct {
        v.push(("cpu", c));
    }
    if let Some(mem) = &m.memory {
        v.push(("mem", mem.pct));
        if let Some(s) = mem.swap_pct {
            v.push(("swap", s));
        }
    }
    if let Some(t) = m.temperature_c {
        v.push(("temp", t));
    }
    if let Some(d) = m.root_disk() {
        v.push(("disk_root", d.pct));
    }
    if let Some(n) = &m.network {
        if let Some(r) = n.rx_bps {
            v.push(("net_rx", r));
        }
        if let Some(t) = n.tx_bps {
            v.push(("net_tx", t));
        }
    }
    if let Some(l) = latency_ms {
        v.push(("latency", l));
    }
    v
}

impl Db {
    pub fn insert_samples(
        &self,
        server_id: &str,
        ts: i64,
        samples: &[(&str, f64)],
    ) -> AppResult<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO samples (server_id, ts, metric, value) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for (metric, value) in samples {
                if value.is_finite() {
                    stmt.execute(params![server_id, ts, metric, value])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn prune_samples(&self, retention_h: u32) -> AppResult<usize> {
        let cutoff = now_ms() - i64::from(retention_h) * 3_600_000;
        Ok(self
            .conn
            .lock()
            .execute("DELETE FROM samples WHERE ts < ?1", params![cutoff])?)
    }

    pub fn clear_samples(&self, server_id: Option<&str>) -> AppResult<usize> {
        let conn = self.conn.lock();
        Ok(match server_id {
            Some(id) => conn.execute("DELETE FROM samples WHERE server_id = ?1", params![id])?,
            None => conn.execute("DELETE FROM samples", [])?,
        })
    }

    /// Series for `range_s` seconds up to `until_ms`. Ranges > 1 h are averaged into buckets.
    pub fn history(
        &self,
        server_id: &str,
        metrics: &[String],
        range_s: i64,
        until_ms: i64,
    ) -> AppResult<Vec<Series>> {
        let since = until_ms - range_s * 1000;
        let bucket_ms = if range_s > 3600 {
            (range_s * 1000 / MAX_POINTS).max(1000)
        } else {
            1
        };
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(
            "SELECT (ts / ?1) * ?1 AS b, AVG(value) FROM samples
             WHERE server_id = ?2 AND metric = ?3 AND ts >= ?4 AND ts <= ?5
             GROUP BY b ORDER BY b",
        )?;
        let mut out = Vec::new();
        for metric in metrics {
            let rows = stmt.query_map(
                params![bucket_ms, server_id, metric, since, until_ms],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)),
            )?;
            let mut s = Series {
                metric: metric.clone(),
                ts: vec![],
                values: vec![],
            };
            for row in rows {
                let (ts, v) = row?;
                s.ts.push(ts as f64 / 1000.0);
                s.values.push(v);
            }
            out.push(s);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_query_downsample_prune() {
        let db = Db::open_in_memory().unwrap();
        let now = now_ms();
        // 6 h of samples every 20 s
        for i in 0..(6 * 180) {
            let ts = now - i * 20_000;
            db.insert_samples("pi", ts, &[("cpu", (i % 100) as f64), ("temp", 45.0)])
                .unwrap();
        }
        let s = db
            .history("pi", &["cpu".into(), "temp".into()], 3600, now)
            .unwrap();
        assert_eq!(s.len(), 2);
        assert!((179..=181).contains(&s[0].ts.len()), "{}", s[0].ts.len());
        assert!(s[0].ts.windows(2).all(|w| w[0] < w[1]));

        let s = db.history("pi", &["temp".into()], 6 * 3600, now).unwrap();
        assert!(s[0].ts.len() <= 361, "{}", s[0].ts.len());
        assert!(s[0].values.iter().all(|v| (*v - 45.0).abs() < 1e-9));

        // retention 1 h removes the older ~5 h
        let removed = db.prune_samples(1).unwrap();
        assert!(removed > 1500, "{removed}");
        assert!(db.clear_samples(Some("pi")).unwrap() > 0);
    }

    #[test]
    fn samples_skip_missing_values() {
        let m = Metrics::default();
        assert!(samples_from(&m, None).is_empty());
        assert_eq!(samples_from(&m, Some(3.0)), vec![("latency", 3.0)]);
    }
}
