//! HTTP(S) checks via reqwest + rustls. Certificate expiry is parsed from
//! reqwest's peer DER using the OS `openssl x509` tool (no second connection).

use std::time::{Duration, Instant};

use serde::Serialize;
use ts_rs::TS;

use crate::network_context::NetworkContext;
use crate::storage::config::HttpCheck;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HttpResult {
    pub name: String,
    pub url: Option<String>,
    pub ok: bool,
    pub status: Option<u16>,
    pub response_ms: Option<f64>,
    pub cert_days_left: Option<i64>,
    pub error: Option<String>,
    #[ts(type = "number")]
    pub ts: i64,
}

pub fn choose_url(check: &HttpCheck, ctx: NetworkContext, aware: bool) -> Option<String> {
    let url = match (aware, ctx) {
        (false, _) | (_, NetworkContext::Away) => check.public_url.as_ref().or(check.url.as_ref()),
        _ => check
            .lan_url
            .as_ref()
            .or(check.url.as_ref())
            .or(check.public_url.as_ref()),
    };
    url.cloned()
}

pub fn status_ok(status: u16, expected: &[u16]) -> bool {
    if expected.is_empty() {
        (200..400).contains(&status)
    } else {
        expected.contains(&status)
    }
}

/// Parse `notAfter=Oct 15 12:00:00 2027 GMT`.
pub fn parse_not_after(text: &str, now: chrono::DateTime<chrono::Utc>) -> Option<i64> {
    use chrono::{NaiveDateTime, TimeZone};
    let raw = text.trim().strip_prefix("notAfter=")?;
    let date = NaiveDateTime::parse_from_str(raw, "%b %e %H:%M:%S %Y GMT").ok()?;
    let end = chrono::Utc.from_utc_datetime(&date);
    Some((end - now).num_days())
}

pub async fn cert_days(der: &[u8]) -> Option<i64> {
    use tokio::io::AsyncWriteExt;
    if der.len() > 64 * 1024 {
        return None;
    }
    let program = if cfg!(target_os = "macos") {
        "/usr/bin/openssl"
    } else {
        "openssl"
    };
    let mut child = tokio::process::Command::new(program)
        .args(["x509", "-inform", "DER", "-noout", "-enddate"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(der).await.ok()?;
    let output = tokio::time::timeout(Duration::from_secs(3), child.wait_with_output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_not_after(
        std::str::from_utf8(&output.stdout).ok()?,
        chrono::Utc::now(),
    )
}

pub async fn check(item: &HttpCheck, ctx: NetworkContext, aware: bool) -> HttpResult {
    let ts = chrono::Utc::now().timestamp_millis();
    let url = choose_url(item, ctx, aware);
    let mut result = HttpResult {
        name: item.name.clone(),
        url: url.clone(),
        ok: false,
        status: None,
        response_ms: None,
        cert_days_left: None,
        error: None,
        ts,
    };
    let Some(url) = url else {
        result.error = Some("No URL is available in this network context.".into());
        return result;
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(item.timeout_s.into()))
        .redirect(reqwest::redirect::Policy::none())
        .danger_accept_invalid_certs(item.ignore_tls_errors)
        .tls_info(true)
        .build();
    let Ok(client) = client else {
        result.error = Some("Could not initialize HTTP client.".into());
        return result;
    };
    let start = Instant::now();
    match client.get(&url).send().await {
        Ok(response) => {
            result.response_ms = Some(start.elapsed().as_secs_f64() * 1000.0);
            result.status = Some(response.status().as_u16());
            result.ok = status_ok(response.status().as_u16(), &item.expect);
            if url.starts_with("https://")
                && let Some(tls) = response.extensions().get::<reqwest::tls::TlsInfo>()
                && let Some(der) = tls.peer_certificate()
            {
                result.cert_days_left = cert_days(der).await;
            }
        }
        Err(e) => {
            // Transport errors often include URL credentials. Do not pass
            // them to logs, notifications or the frontend.
            result.error = Some(
                if e.is_timeout() {
                    "HTTP request timed out."
                } else if e.is_connect() {
                    "HTTP connection failed."
                } else {
                    "HTTP check failed."
                }
                .into(),
            );
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::config::parse;

    #[test]
    fn url_and_status_selection() {
        let cfg = parse(include_str!("../../../config.example.yaml")).unwrap();
        let check = &cfg.servers[0].http_checks[1];
        assert!(choose_url(check, NetworkContext::Home, true).is_some());
        assert!(choose_url(check, NetworkContext::Away, true).is_none());
        assert!(status_ok(299, &[]));
        assert!(!status_ok(404, &[]));
        assert!(status_ok(404, &[404]));
    }

    #[test]
    fn expiry_parser() {
        use chrono::TimeZone;
        let now = chrono::Utc
            .with_ymd_and_hms(2026, 10, 15, 12, 0, 0)
            .unwrap();
        assert_eq!(
            parse_not_after("notAfter=Oct 25 12:00:00 2026 GMT\n", now),
            Some(10)
        );
        assert_eq!(parse_not_after("invalid", now), None);
    }

    #[tokio::test]
    async fn local_http_check() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let task = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0; 2048];
            let _ = sock.read(&mut buf).await.unwrap();
            sock.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        });
        let item = HttpCheck {
            name: "local".into(),
            url: Some(format!("http://127.0.0.1:{port}")),
            lan_url: None,
            public_url: None,
            expect: vec![],
            timeout_s: 2,
            ignore_tls_errors: false,
            cert_warn_days: None,
        };
        let r = check(&item, NetworkContext::Home, true).await;
        assert!(r.ok, "{r:?}");
        assert_eq!(r.status, Some(204));
        task.await.unwrap();
    }
}
