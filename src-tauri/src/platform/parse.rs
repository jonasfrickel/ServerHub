//! Pure parsers for macOS command output (testable on any OS).

use std::net::Ipv4Addr;

use super::DefaultRoute;

/// `ping -c 1` output → latency in ms.
pub fn ping_latency(out: &str) -> Option<f64> {
    let idx = out.find("time=")?;
    let rest = &out[idx + 5..];
    let num: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    num.parse().ok()
}

/// `route -n get default` output.
pub fn default_route(out: &str) -> Option<DefaultRoute> {
    let mut gateway = None;
    let mut interface = None;
    for line in out.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("gateway:") {
            gateway = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("interface:") {
            interface = Some(v.trim().to_string());
        }
    }
    Some(DefaultRoute {
        interface: interface?,
        gateway: gateway?,
    })
}

/// Normalize `a:b:c:d:e:f` / `AA-BB-…` to `0a:0b:0c:0d:0e:0f`.
pub fn normalize_mac(mac: &str) -> Option<String> {
    let parts: Vec<&str> = mac.trim().split([':', '-']).collect();
    if parts.len() != 6 {
        return None;
    }
    let mut out = Vec::with_capacity(6);
    for p in parts {
        if p.is_empty() || p.len() > 2 || !p.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        out.push(format!("{:0>2}", p.to_ascii_lowercase()));
    }
    Some(out.join(":"))
}

/// `arp -n <ip>` output: `? (192.168.1.1) at a:b:c:d:e:f on en0 ifscope [ethernet]`.
pub fn arp_mac(out: &str) -> Option<String> {
    let idx = out.find(" at ")?;
    let token = out[idx + 4..].split_whitespace().next()?;
    normalize_mac(token)
}

/// `ifconfig` output: is `addr` assigned to a `utun*`/`wg*` interface?
pub fn tunnel_has_ipv4(ifconfig: &str, addr: Ipv4Addr) -> bool {
    let mut current_is_tunnel = false;
    let needle = addr.to_string();
    for line in ifconfig.lines() {
        if !line.starts_with(['\t', ' ']) {
            let name = line.split(':').next().unwrap_or("");
            current_is_tunnel = name.starts_with("utun") || name.starts_with("wg");
            continue;
        }
        if current_is_tunnel {
            let mut it = line.split_whitespace();
            if it.next() == Some("inet") && it.next() == Some(needle.as_str()) {
                return true;
            }
        }
    }
    false
}

/// Extract the first IPv4 `Address = 10.20.30.2/24` from a WireGuard `.conf`.
pub fn wg_conf_address(conf: &str) -> Option<Ipv4Addr> {
    for line in conf.lines() {
        let line = line.trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if !k.trim().eq_ignore_ascii_case("address") {
            continue;
        }
        for item in v.split(',') {
            let ip = item.trim().split('/').next().unwrap_or("");
            if let Ok(ip) = ip.parse::<Ipv4Addr>() {
                return Some(ip);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping() {
        let out = "PING 192.168.56.10 (192.168.56.10): 56 data bytes\n64 bytes from 192.168.56.10: icmp_seq=0 ttl=64 time=4.512 ms\n\n--- 192.168.56.10 ping statistics ---\n1 packets transmitted, 1 packets received, 0.0% packet loss\n";
        assert_eq!(ping_latency(out), Some(4.512));
        assert_eq!(ping_latency("Request timeout for icmp_seq 0\n"), None);
    }

    #[test]
    fn route() {
        let out = "   route to: default\ndestination: default\n       mask: default\n    gateway: 192.168.56.1\n  interface: en0\n      flags: <UP,GATEWAY,DONE,STATIC,PRCLONING,GLOBAL>\n";
        assert_eq!(
            default_route(out),
            Some(DefaultRoute {
                interface: "en0".into(),
                gateway: "192.168.56.1".into()
            })
        );
        assert_eq!(
            default_route("route: writing to routing socket: not in table\n"),
            None
        );
    }

    #[test]
    fn arp() {
        let out = "? (192.168.56.1) at 4:b:c:dd:e:f on en0 ifscope [ethernet]\n";
        assert_eq!(arp_mac(out).as_deref(), Some("04:0b:0c:dd:0e:0f"));
        assert_eq!(
            arp_mac("? (192.168.56.1) at (incomplete) on en0 ifscope [ethernet]"),
            None
        );
        assert_eq!(
            normalize_mac("AA-BB-CC-DD-EE-FF").as_deref(),
            Some("aa:bb:cc:dd:ee:ff")
        );
    }

    #[test]
    fn tunnel() {
        let out = "lo0: flags=8049<UP,LOOPBACK,RUNNING,MULTICAST> mtu 16384\n\tinet 127.0.0.1 netmask 0xff000000\nen0: flags=8863<UP> mtu 1500\n\tinet 10.20.30.2 netmask 0xffffff00 broadcast 192.168.56.255\nutun4: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1420\n\tinet 10.20.30.3 --> 10.20.30.3 netmask 0xffffff00\n";
        assert!(tunnel_has_ipv4(out, "10.20.30.3".parse().unwrap()));
        // same address on a non-tunnel interface does not count
        assert!(!tunnel_has_ipv4(out, "10.20.30.2".parse().unwrap()));
    }

    #[test]
    fn wg_conf() {
        let conf = "[Interface]\nPrivateKey = FAKE-KEY-FOR-TESTING\nAddress = 10.20.30.3/24, fd00::3/64\nDNS = 10.20.30.1\n\n[Peer]\nAllowedIPs = 0.0.0.0/0\n";
        assert_eq!(wg_conf_address(conf), Some("10.20.30.3".parse().unwrap()));
        assert_eq!(wg_conf_address("[Interface]\n"), None);
    }
}
