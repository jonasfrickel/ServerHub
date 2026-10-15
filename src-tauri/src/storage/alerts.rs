//! Notification history.

use rusqlite::params;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::db::{Db, now_ms};
use crate::error::AppResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

impl Severity {
    fn as_str(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Critical => "critical",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "critical" => Severity::Critical,
            "warning" => Severity::Warning,
            _ => Severity::Info,
        }
    }
}

#[derive(Debug, Clone, Serialize, TS, PartialEq)]
#[ts(export)]
pub struct AlertRecord {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub ts: i64,
    pub server_id: Option<String>,
    pub key: String,
    pub severity: Severity,
    pub title: String,
    pub body: String,
    pub recovery: bool,
}

impl Db {
    pub fn insert_alert(
        &self,
        server_id: Option<&str>,
        key: &str,
        severity: Severity,
        title: &str,
        body: &str,
        recovery: bool,
    ) -> AppResult<i64> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO alerts (ts, server_id, key, severity, title, body, recovery) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![now_ms(), server_id, key, severity.as_str(), title, body, recovery as i32],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_alerts(&self, limit: u32) -> AppResult<Vec<AlertRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, ts, server_id, key, severity, title, body, recovery FROM alerts ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit.min(10_000)], |r| {
            Ok(AlertRecord {
                id: r.get(0)?,
                ts: r.get(1)?,
                server_id: r.get(2)?,
                key: r.get(3)?,
                severity: Severity::parse(&r.get::<_, String>(4)?),
                title: r.get(5)?,
                body: r.get(6)?,
                recovery: r.get::<_, i32>(7)? != 0,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn clear_alerts(&self) -> AppResult<usize> {
        Ok(self.conn.lock().execute("DELETE FROM alerts", [])?)
    }

    pub fn prune_alerts(&self, retention_h: u32) {
        let cutoff = now_ms() - i64::from(retention_h) * 3_600_000;
        if let Err(e) = self
            .conn
            .lock()
            .execute("DELETE FROM alerts WHERE ts < ?1", params![cutoff])
        {
            tracing::warn!("alert prune failed: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_list_clear() {
        let db = Db::open_in_memory().unwrap();
        db.insert_alert(
            Some("pi"),
            "offline",
            Severity::Critical,
            "Pi offline",
            "x",
            false,
        )
        .unwrap();
        db.insert_alert(Some("pi"), "offline", Severity::Info, "Pi back", "y", true)
            .unwrap();
        let l = db.list_alerts(10).unwrap();
        assert_eq!(l.len(), 2);
        assert!(l[0].recovery);
        assert_eq!(l[1].severity, Severity::Critical);
        assert_eq!(db.clear_alerts().unwrap(), 2);
    }
}
