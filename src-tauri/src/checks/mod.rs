//! Reachability checks: ICMP (via the platform), TCP connect, HTTP(S) (see `http`).

pub mod http;

use std::time::{Duration, Instant};

use tokio::net::TcpStream;

/// TCP connect check; returns the connect latency in ms on success.
pub async fn tcp(host: &str, port: u16, timeout: Duration) -> Option<f64> {
    let start = Instant::now();
    match tokio::time::timeout(timeout, TcpStream::connect((host, port))).await {
        Ok(Ok(_)) => Some(start.elapsed().as_secs_f64() * 1000.0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tcp_open_and_closed() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(
            tcp("127.0.0.1", port, Duration::from_secs(1))
                .await
                .is_some()
        );
        drop(listener);
        assert!(
            tcp("127.0.0.1", port, Duration::from_millis(500))
                .await
                .is_none()
        );
    }
}
