//! Append-only audit log of user-initiated actions. Never contains secrets.

use std::io::Write;
use std::path::Path;

use rusqlite::{ToSql, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::db::{Db, now_ms};
use crate::error::AppResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AuditAction {
    TerminalOpen,
    TerminalClose,
    ExternalTerminal,
    SftpUpload,
    SftpDownload,
    SftpMkdir,
    SftpRename,
    SftpDelete,
    WireguardUp,
    WireguardDown,
    Command,
    HostKeyTrusted,
    HostKeyRemoved,
    SecretSet,
    SecretDeleted,
    SshImport,
    MetricError,
    HistoryCleared,
    AuditCleared,
}

impl AuditAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TerminalOpen => "terminal_open",
            Self::TerminalClose => "terminal_close",
            Self::ExternalTerminal => "external_terminal",
            Self::SftpUpload => "sftp_upload",
            Self::SftpDownload => "sftp_download",
            Self::SftpMkdir => "sftp_mkdir",
            Self::SftpRename => "sftp_rename",
            Self::SftpDelete => "sftp_delete",
            Self::WireguardUp => "wireguard_up",
            Self::WireguardDown => "wireguard_down",
            Self::Command => "command",
            Self::HostKeyTrusted => "host_key_trusted",
            Self::HostKeyRemoved => "host_key_removed",
            Self::SecretSet => "secret_set",
            Self::SecretDeleted => "secret_deleted",
            Self::SshImport => "ssh_import",
            Self::MetricError => "metric_error",
            Self::HistoryCleared => "history_cleared",
            Self::AuditCleared => "audit_cleared",
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct AuditEntry {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub ts: i64,
    pub server_id: Option<String>,
    pub action: String,
    pub detail: Option<String>,
    pub result: String,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct AuditFilter {
    pub server_id: Option<String>,
    pub action: Option<String>,
    pub search: Option<String>,
    #[ts(type = "number | null")]
    pub since: Option<i64>,
    #[ts(type = "number | null")]
    pub until: Option<i64>,
    pub limit: Option<u32>,
}

const MAX_DETAIL: usize = 2000;

impl Db {
    pub fn audit(
        &self,
        server_id: Option<&str>,
        action: AuditAction,
        detail: Option<&str>,
        result: &str,
        exit_code: Option<i32>,
    ) {
        let detail = detail.map(|d| {
            let d = crate::logging::redact(d);
            if d.len() > MAX_DETAIL {
                let mut cut = MAX_DETAIL;
                while !d.is_char_boundary(cut) {
                    cut -= 1;
                }
                format!("{}…", &d[..cut])
            } else {
                d
            }
        });
        let res = self.conn.lock().execute(
            "INSERT INTO audit_log (ts, server_id, action, detail, result, exit_code) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![now_ms(), server_id, action.as_str(), detail, result, exit_code],
        );
        if let Err(e) = res {
            tracing::error!("audit log write failed: {e}");
        }
    }

    pub fn audit_query(&self, f: &AuditFilter) -> AppResult<Vec<AuditEntry>> {
        let mut sql = String::from(
            "SELECT id, ts, server_id, action, detail, result, exit_code FROM audit_log WHERE 1=1",
        );
        let mut args: Vec<Box<dyn ToSql>> = Vec::new();
        if let Some(s) = &f.server_id {
            sql.push_str(" AND server_id = ?");
            args.push(Box::new(s.clone()));
        }
        if let Some(a) = &f.action {
            sql.push_str(" AND action = ?");
            args.push(Box::new(a.clone()));
        }
        if let Some(q) = f.search.as_ref().filter(|q| !q.is_empty()) {
            sql.push_str(" AND (detail LIKE ? ESCAPE '\\' OR result LIKE ? ESCAPE '\\')");
            let esc = q
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            let pat = format!("%{esc}%");
            args.push(Box::new(pat.clone()));
            args.push(Box::new(pat));
        }
        if let Some(s) = f.since {
            sql.push_str(" AND ts >= ?");
            args.push(Box::new(s));
        }
        if let Some(u) = f.until {
            sql.push_str(" AND ts <= ?");
            args.push(Box::new(u));
        }
        sql.push_str(" ORDER BY id DESC LIMIT ?");
        args.push(Box::new(f.limit.unwrap_or(1000).min(100_000)));

        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&sql)?;
        let refs: Vec<&dyn ToSql> = args.iter().map(|b| b.as_ref()).collect();
        let rows = stmt.query_map(refs.as_slice(), |r| {
            Ok(AuditEntry {
                id: r.get(0)?,
                ts: r.get(1)?,
                server_id: r.get(2)?,
                action: r.get(3)?,
                detail: r.get(4)?,
                result: r.get(5)?,
                exit_code: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Delete all audit entries (explicit user action) and record that it happened.
    pub fn audit_clear(&self) -> AppResult<usize> {
        let n = {
            let mut conn = self.conn.lock();
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO meta(key, value) VALUES ('audit_unlock', '1') ON CONFLICT(key) DO UPDATE SET value = '1'",
                [],
            )?;
            let n = tx.execute("DELETE FROM audit_log", [])?;
            tx.execute("UPDATE meta SET value = '0' WHERE key = 'audit_unlock'", [])?;
            tx.commit()?;
            n
        };
        self.audit(
            None,
            AuditAction::AuditCleared,
            Some(&format!("{n} entries removed")),
            "ok",
            None,
        );
        Ok(n)
    }
}

fn csv_field(s: &str) -> String {
    // Neutralise spreadsheet formula injection.
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

pub fn to_csv(entries: &[AuditEntry]) -> String {
    let mut out = String::from("timestamp,server_id,action,detail,result,exit_code\n");
    for e in entries {
        let ts = chrono::DateTime::from_timestamp_millis(e.ts)
            .map(|d| d.to_rfc3339())
            .unwrap_or_default();
        let fields = [
            ts,
            e.server_id.clone().unwrap_or_default(),
            e.action.clone(),
            e.detail.clone().unwrap_or_default(),
            e.result.clone(),
            e.exit_code.map(|c| c.to_string()).unwrap_or_default(),
        ];
        out.push_str(
            &fields
                .iter()
                .map(|f| csv_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push('\n');
    }
    out
}

pub fn write_csv(path: &Path, entries: &[AuditEntry]) -> AppResult<()> {
    let mut f = std::fs::File::create(path)?;
    f.write_all(to_csv(entries).as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_query_and_filter() {
        let db = Db::open_in_memory().unwrap();
        db.audit(
            Some("pi"),
            AuditAction::TerminalOpen,
            Some("session 1"),
            "ok",
            None,
        );
        db.audit(
            Some("oracle"),
            AuditAction::SftpDelete,
            Some("/tmp/x"),
            "ok",
            Some(0),
        );
        db.audit(
            Some("pi"),
            AuditAction::Command,
            Some("password=hunter2"),
            "error",
            Some(1),
        );

        let all = db.audit_query(&AuditFilter::default()).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].action, "command"); // newest first
        assert_eq!(all[0].detail.as_deref(), Some("password=[REDACTED]"));

        let pi = db
            .audit_query(&AuditFilter {
                server_id: Some("pi".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(pi.len(), 2);

        let search = db
            .audit_query(&AuditFilter {
                search: Some("/tmp".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(search.len(), 1);
        assert_eq!(search[0].server_id.as_deref(), Some("oracle"));
    }

    #[test]
    fn is_append_only_except_explicit_clear() {
        let db = Db::open_in_memory().unwrap();
        db.audit(None, AuditAction::Command, Some("x"), "ok", None);
        {
            let conn = db.conn.lock();
            assert!(
                conn.execute("UPDATE audit_log SET result = 'x'", [])
                    .is_err()
            );
            assert!(conn.execute("DELETE FROM audit_log", []).is_err());
        }
        assert_eq!(db.audit_clear().unwrap(), 1);
        let all = db.audit_query(&AuditFilter::default()).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].action, "audit_cleared");
        // lock is re-armed
        assert!(db.conn.lock().execute("DELETE FROM audit_log", []).is_err());
    }

    #[test]
    fn csv_escaping() {
        let e = AuditEntry {
            id: 1,
            ts: 0,
            server_id: Some("pi".into()),
            action: "command".into(),
            detail: Some("=cmd|' /C calc'!A0, \"q\"".into()),
            result: "ok".into(),
            exit_code: Some(0),
        };
        let csv = to_csv(&[e]);
        let line = csv.lines().nth(1).unwrap();
        assert!(
            line.contains("\"'=cmd|' /C calc'!A0, \"\"q\"\"\""),
            "{line}"
        );
    }
}
