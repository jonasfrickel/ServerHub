//! Network context detection.
//!
//! - `home`: default gateway MAC equals the configured home router MAC, or (if
//!   no tunnel is up) the probe server's LAN address answers on its SSH port
//!   within 500 ms.
//! - `vpn`: a WireGuard tunnel is up and the configured check host (or the
//!   first configured WireGuard server address) answers.
//! - `away`: otherwise.

use std::time::Duration;

use super::NetworkContext;
use crate::checks;
use crate::platform::{Platform, parse::normalize_mac};
use crate::storage::config::{AddressType, Config};
use crate::wireguard::{self, TunnelState};

pub fn decide(
    mac_match: bool,
    tunnel_up: bool,
    vpn_host_ok: bool,
    probe_ok: bool,
) -> NetworkContext {
    if mac_match {
        NetworkContext::Home
    } else if tunnel_up && vpn_host_ok {
        NetworkContext::Vpn
    } else if !tunnel_up && probe_ok {
        NetworkContext::Home
    } else {
        NetworkContext::Away
    }
}

pub async fn detect(platform: &dyn Platform, cfg: &Config) -> (NetworkContext, TunnelState) {
    let s = &cfg.settings;
    let tunnel = wireguard::status(platform, &s.wireguard).await;

    let configured_mac = s
        .home_network
        .gateway_mac
        .as_deref()
        .and_then(normalize_mac);
    let mac_match = match &configured_mac {
        Some(want) => platform.gateway_mac().await.as_ref() == Some(want),
        None => false,
    };
    if mac_match {
        return (NetworkContext::Home, tunnel);
    }

    let tunnel_up = tunnel == TunnelState::Up;
    let vpn_host = if s.wireguard.check_host.is_empty() {
        cfg.servers
            .iter()
            .flat_map(|server| &server.addresses)
            .find(|addr| addr.kind == AddressType::Wireguard)
            .map(|addr| addr.host.as_str())
    } else {
        Some(s.wireguard.check_host.as_str())
    };
    let vpn_host_ok = if let Some(host) = vpn_host.filter(|_| tunnel_up) {
        checks::tcp(host, 22, Duration::from_secs(1))
            .await
            .is_some()
            || platform.ping(host, Duration::from_secs(1)).await.is_some()
    } else {
        false
    };

    let probe_ok = if tunnel_up {
        false
    } else {
        let probe = s
            .home_network
            .probe_server
            .as_deref()
            .and_then(|id| cfg.servers.iter().find(|x| x.id == id))
            .and_then(|srv| {
                srv.addresses
                    .iter()
                    .find(|a| a.kind == AddressType::Lan)
                    .map(|a| (a.host.clone(), srv.port))
            });
        match probe {
            Some((host, port)) => checks::tcp(&host, port, Duration::from_millis(500))
                .await
                .is_some(),
            None => false,
        }
    };
    (decide(false, tunnel_up, vpn_host_ok, probe_ok), tunnel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::MockPlatform;
    use NetworkContext::*;

    #[test]
    fn decision_table() {
        assert_eq!(decide(true, true, true, true), Home);
        assert_eq!(decide(false, true, true, true), Vpn);
        assert_eq!(decide(false, true, false, true), Away);
        assert_eq!(decide(false, false, false, true), Home);
        assert_eq!(decide(false, false, false, false), Away);
    }

    #[tokio::test]
    async fn mac_match_means_home() {
        let mut cfg = Config::default();
        cfg.settings.home_network.gateway_mac = Some("AA:BB:CC:DD:EE:0F".into());
        let p = MockPlatform::default();
        *p.mac.lock() = Some("aa:bb:cc:dd:ee:0f".into());
        assert_eq!(detect(&p, &cfg).await.0, Home);
        *p.mac.lock() = Some("11:22:33:44:55:66".into());
        assert_eq!(detect(&p, &cfg).await.0, Away);
    }

    #[tokio::test]
    async fn probe_server_lan_reachable_means_home() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let yaml = format!(
            "version: 1\nsettings:\n  home_network:\n    probe_server: pi\nservers:\n  - {{ id: pi, name: Pi, user: jo, port: {port}, auth: password, addresses: [{{ type: lan, host: 127.0.0.1 }}] }}\n"
        );
        let cfg = crate::storage::config::parse(&yaml).unwrap();
        let p = MockPlatform::default();
        assert_eq!(detect(&p, &cfg).await.0, Home);
        drop(listener);
        assert_eq!(detect(&p, &cfg).await.0, Away);
    }
}
