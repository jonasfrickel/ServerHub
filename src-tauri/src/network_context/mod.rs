//! Network context (home / VPN / away) and address selection.

pub mod detect;

use serde::Serialize;
use ts_rs::TS;

use crate::storage::config::{Address, AddressType, ServerConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum NetworkContext {
    Unknown,
    Home,
    Vpn,
    Away,
}

fn first_of(server: &ServerConfig, kind: AddressType) -> Option<&Address> {
    server.addresses.iter().find(|a| a.kind == kind)
}

/// Choose the address to use for a server in the given context.
/// `None` means the server is only reachable via VPN ("requires VPN").
pub fn select_address(server: &ServerConfig, ctx: NetworkContext) -> Option<&Address> {
    use AddressType::*;
    if !server.network_aware {
        return server.addresses.first();
    }
    let order: &[AddressType] = match ctx {
        NetworkContext::Home => &[Lan, Public],
        // Full tunnel routes the LAN through WireGuard; fall back to the tunnel address.
        NetworkContext::Vpn => &[Lan, Wireguard, Public],
        NetworkContext::Away => &[Public],
        NetworkContext::Unknown => &[Lan, Wireguard, Public],
    };
    order
        .iter()
        .find_map(|k| first_of(server, *k))
        .or_else(|| match ctx {
            NetworkContext::Away => None,
            _ => server.addresses.first(),
        })
}

/// True if the server cannot be reached in this context without VPN.
pub fn requires_vpn(server: &ServerConfig, ctx: NetworkContext) -> bool {
    select_address(server, ctx).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::config::{AuthKind, ServerConfig};

    fn srv(aware: bool, addrs: &[(AddressType, &str)]) -> ServerConfig {
        ServerConfig {
            id: "s".into(),
            name: "s".into(),
            icon: None,
            color: None,
            group: None,
            user: "u".into(),
            port: 22,
            auth: AuthKind::Password,
            key_path: None,
            network_aware: aware,
            addresses: addrs
                .iter()
                .map(|(k, h)| Address {
                    kind: *k,
                    host: (*h).into(),
                })
                .collect(),
            collectors: vec![],
            wireguard_cmd: None,
            poll_interval_s: None,
            http_checks: vec![],
            links: vec![],
            tags: vec![],
            alerts: Default::default(),
            linked: None,
        }
    }

    use AddressType::*;
    use NetworkContext::*;

    #[test]
    fn pi_lan_and_wireguard() {
        let pi = srv(true, &[(Lan, "192.168.56.10"), (Wireguard, "10.20.30.1")]);
        assert_eq!(select_address(&pi, Home).unwrap().host, "192.168.56.10");
        assert_eq!(select_address(&pi, Vpn).unwrap().host, "192.168.56.10");
        assert!(select_address(&pi, Away).is_none());
        assert!(requires_vpn(&pi, Away));
        assert_eq!(select_address(&pi, Unknown).unwrap().host, "192.168.56.10");
    }

    #[test]
    fn vpn_falls_back_to_wireguard() {
        let s = srv(true, &[(Wireguard, "10.20.30.1"), (Public, "203.0.113.5")]);
        assert_eq!(select_address(&s, Vpn).unwrap().host, "10.20.30.1");
        assert_eq!(select_address(&s, Away).unwrap().host, "203.0.113.5");
        assert_eq!(select_address(&s, Home).unwrap().host, "203.0.113.5");
    }

    #[test]
    fn away_uses_public() {
        let s = srv(
            true,
            &[(Lan, "192.168.56.10"), (Public, "home.example.com")],
        );
        assert_eq!(select_address(&s, Away).unwrap().host, "home.example.com");
        assert_eq!(select_address(&s, Home).unwrap().host, "192.168.56.10");
    }

    #[test]
    fn not_network_aware_uses_first() {
        let oracle = srv(false, &[(Public, "203.0.113.10")]);
        for ctx in [Home, Vpn, Away, Unknown] {
            assert_eq!(select_address(&oracle, ctx).unwrap().host, "203.0.113.10");
        }
        let lan_only = srv(false, &[(Lan, "192.168.56.10")]);
        assert_eq!(
            select_address(&lan_only, Away).unwrap().host,
            "192.168.56.10"
        );
    }
}
