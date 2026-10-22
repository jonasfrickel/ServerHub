//! Minimal OpenSSH client config (`~/.ssh/config`) reader for importing hosts.
//! ServerHub never writes to this file.
//!
//! Supported: `Host` blocks with multiple patterns (`*`, `?`, `!negation`),
//! first-match-wins semantics across blocks (so `Host *` defaults apply),
//! `HostName`, `User`, `Port`, `IdentityFile` (with `~`, `%d`, `%h`, `%r`,
//! `%u`, `%%`), `key=value` syntax, quoted values, non-glob `Include`.
//! `Match` blocks are skipped.

use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

use serde::Serialize;
use ts_rs::TS;

use crate::storage::config::{
    Address, AddressType, AuthKind, ServerConfig, SshConfigLink, is_valid_host, is_valid_id,
    is_valid_user,
};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Block {
    patterns: Vec<String>,
    hostname: Option<String>,
    user: Option<String>,
    port: Option<u16>,
    identity_file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct SshHostEntry {
    pub alias: String,
    pub hostname: String,
    pub user: Option<String>,
    pub port: u16,
    pub identity_file: Option<String>,
    /// Already imported (a server is linked to this alias).
    pub imported: bool,
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn split_kv(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let idx = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let key = line[..idx].to_ascii_lowercase();
    let rest = line[idx..].trim_start_matches(|c: char| c.is_whitespace() || c == '=');
    Some((key, rest.trim().to_string()))
}

fn parse_into(text: &str, base: &Path, depth: u8, blocks: &mut Vec<Block>) {
    // Lines before the first Host apply to all hosts.
    if blocks.is_empty() {
        blocks.push(Block {
            patterns: vec!["*".into()],
            ..Default::default()
        });
    }
    let mut skipping_match = false;
    for raw in text.lines() {
        let Some((key, value)) = split_kv(raw) else {
            continue;
        };
        match key.as_str() {
            "host" => {
                skipping_match = false;
                blocks.push(Block {
                    patterns: value.split_whitespace().map(unquote).collect(),
                    ..Default::default()
                });
            }
            "match" => skipping_match = true,
            "include" if depth < 4 => {
                for inc in value.split_whitespace() {
                    let inc = unquote(inc);
                    if inc.contains(['*', '?', '[']) {
                        tracing::debug!("skipping glob Include {inc}");
                        continue;
                    }
                    let p = crate::storage::config::expand_tilde(&inc);
                    let p = if p.is_absolute() { p } else { base.join(p) };
                    if let Ok(t) = std::fs::read_to_string(&p) {
                        parse_into(&t, base, depth + 1, blocks);
                    }
                }
            }
            _ if skipping_match => {}
            _ => {
                let Some(b) = blocks.last_mut() else { continue };
                let v = unquote(&value);
                match key.as_str() {
                    "hostname" if b.hostname.is_none() => b.hostname = Some(v),
                    "user" if b.user.is_none() => b.user = Some(v),
                    "port" if b.port.is_none() => b.port = v.parse().ok(),
                    "identityfile" if b.identity_file.is_none() => b.identity_file = Some(v),
                    _ => {}
                }
            }
        }
    }
}

pub(super) fn glob_match(pattern: &str, s: &str) -> bool {
    fn rec(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(b'*'), _) => rec(&p[1..], s) || (!s.is_empty() && rec(p, &s[1..])),
            (Some(b'?'), Some(_)) => rec(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => rec(&p[1..], &s[1..]),
            _ => false,
        }
    }
    rec(pattern.as_bytes(), s.as_bytes())
}

fn block_matches(b: &Block, alias: &str) -> bool {
    let mut matched = false;
    for p in &b.patterns {
        if let Some(neg) = p.strip_prefix('!') {
            if glob_match(neg, alias) {
                return false;
            }
        } else if glob_match(p, alias) {
            matched = true;
        }
    }
    matched
}

fn is_wildcard(p: &str) -> bool {
    p.contains(['*', '?']) || p.starts_with('!')
}

fn expand_tokens(s: &str, hostname: &str, user: &str) -> String {
    let home = dirs::home_dir()
        .map(|h| h.display().to_string())
        .unwrap_or_default();
    let local = std::env::var("USER").unwrap_or_default();
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.next() {
                Some('d') => out.push_str(&home),
                Some('h') => out.push_str(hostname),
                Some('r') => out.push_str(user),
                Some('u') => out.push_str(&local),
                Some('%') => out.push('%'),
                Some(other) => {
                    out.push('%');
                    out.push(other);
                }
                None => out.push('%'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parse config text and return all concrete (non-wildcard) host aliases with
/// their effective settings.
pub fn parse_hosts(text: &str, base: &Path) -> Vec<SshHostEntry> {
    let mut blocks = Vec::new();
    parse_into(text, base, 0, &mut blocks);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for b in &blocks {
        for alias in &b.patterns {
            if is_wildcard(alias) || !seen.insert(alias.clone()) {
                continue;
            }
            let mut eff = Block::default();
            for blk in blocks.iter().filter(|blk| block_matches(blk, alias)) {
                eff.hostname = eff.hostname.or_else(|| blk.hostname.clone());
                eff.user = eff.user.or_else(|| blk.user.clone());
                eff.port = eff.port.or(blk.port);
                eff.identity_file = eff.identity_file.or_else(|| blk.identity_file.clone());
            }
            let hostname = eff
                .hostname
                .map(|h| expand_tokens(&h, alias, ""))
                .unwrap_or_else(|| alias.clone());
            let user_for_tokens = eff.user.clone().unwrap_or_default();
            out.push(SshHostEntry {
                alias: alias.clone(),
                identity_file: eff
                    .identity_file
                    .map(|f| expand_tokens(&f, &hostname, &user_for_tokens)),
                hostname,
                user: eff.user,
                port: eff.port.unwrap_or(22),
                imported: false,
            });
        }
    }
    out
}

pub fn default_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".ssh").join("config"))
}

pub fn read_hosts(path: &Path) -> Vec<SshHostEntry> {
    let base = path.parent().unwrap_or(Path::new("/")).to_path_buf();
    match std::fs::read_to_string(path) {
        Ok(text) => parse_hosts(&text, &base),
        Err(_) => vec![],
    }
}

fn is_private(host: &str) -> bool {
    match host.parse::<Ipv4Addr>() {
        Ok(ip) => ip.is_private() || ip.is_link_local(),
        Err(_) => host.ends_with(".local") || host.ends_with(".lan") || host.ends_with(".home"),
    }
}

fn slugify(alias: &str) -> String {
    let mut s: String = alias
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    s = s.trim_matches('-').to_string();
    if s.is_empty() || !s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) {
        s = format!("h{s}");
    }
    s.truncate(28);
    s
}

fn default_identity() -> Option<String> {
    let home = dirs::home_dir()?;
    ["id_ed25519", "id_ecdsa", "id_rsa"]
        .iter()
        .find(|n| home.join(".ssh").join(n).exists())
        .map(|n| format!("~/.ssh/{n}"))
}

fn tilde(path: &str) -> String {
    if let Some(home) = dirs::home_dir() {
        let h = home.display().to_string();
        if let Some(rest) = path.strip_prefix(&h) {
            return format!("~{rest}");
        }
    }
    path.to_string()
}

/// Build a new linked server from an ssh config entry. Returns `None` if the
/// entry contains values that fail validation (e.g. exotic hostnames).
pub fn to_server(entry: &SshHostEntry, existing_ids: &HashSet<String>) -> Option<ServerConfig> {
    let base = slugify(&entry.alias);
    let mut id = base.clone();
    let mut n = 2;
    while existing_ids.contains(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    let user = entry
        .user
        .clone()
        .or_else(|| std::env::var("USER").ok())
        .unwrap_or_else(|| "root".into());
    if !is_valid_id(&id) || !is_valid_user(&user) || !is_valid_host(&entry.hostname) {
        return None;
    }
    let key_path = entry
        .identity_file
        .as_deref()
        .map(tilde)
        .or_else(default_identity);
    let private = is_private(&entry.hostname);
    Some(ServerConfig {
        id,
        name: entry.alias.clone(),
        icon: None,
        color: None,
        group: None,
        user,
        port: entry.port,
        auth: if key_path.is_some() {
            AuthKind::Key
        } else {
            AuthKind::Password
        },
        key_path,
        network_aware: private,
        addresses: vec![Address {
            kind: if private {
                AddressType::Lan
            } else {
                AddressType::Public
            },
            host: entry.hostname.clone(),
        }],
        collectors: vec![
            crate::storage::config::CollectorKind::Cpu,
            crate::storage::config::CollectorKind::Memory,
            crate::storage::config::CollectorKind::Temperature,
            crate::storage::config::CollectorKind::Disk,
            crate::storage::config::CollectorKind::Network,
            crate::storage::config::CollectorKind::System,
        ],
        wireguard_cmd: None,
        poll_interval_s: None,
        http_checks: vec![],
        links: vec![],
        tags: vec![],
        alerts: Default::default(),
        linked: Some(SshConfigLink {
            host_alias: entry.alias.clone(),
        }),
    })
}

/// Apply linked fields from the ssh config to a server. Returns true if changed.
pub fn sync_linked(server: &mut ServerConfig, entries: &[SshHostEntry]) -> bool {
    let Some(link) = &server.linked else {
        return false;
    };
    let Some(e) = entries.iter().find(|e| e.alias == link.host_alias) else {
        return false;
    };
    let before = server.clone();
    if is_valid_host(&e.hostname) {
        match server.addresses.first_mut() {
            Some(a) => a.host = e.hostname.clone(),
            None => server.addresses.push(Address {
                kind: AddressType::Public,
                host: e.hostname.clone(),
            }),
        }
    }
    if let Some(u) = &e.user
        && is_valid_user(u)
    {
        server.user = u.clone();
    }
    server.port = e.port;
    if server.auth != AuthKind::Agent
        && let Some(f) = &e.identity_file
    {
        server.key_path = Some(tilde(f));
        server.auth = AuthKind::Key;
    }
    *server != before
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
# global
Host *
    ServerAliveInterval 30
    User fallback

Host pi raspberry
    HostName 192.168.56.10
    User jo
    IdentityFile ~/.ssh/id_ed25519

Host oracle
    HostName=203.0.113.10
    User ubuntu
    Port 2222
    IdentityFile "%d/.ssh/oracle_%r"

Host *.internal !bad.internal
    User internal

Match host foo
    User shouldnotapply

Host plain
"#;

    #[test]
    fn parses_hosts_with_defaults_and_wildcards() {
        let hosts = parse_hosts(SAMPLE, Path::new("/tmp"));
        let names: Vec<_> = hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(names, vec!["pi", "raspberry", "oracle", "plain"]);

        let pi = &hosts[0];
        assert_eq!(pi.hostname, "192.168.56.10");
        // `Host *` comes first, so first-match-wins gives "fallback" for User.
        assert_eq!(pi.user.as_deref(), Some("fallback"));
        assert_eq!(pi.port, 22);
        assert_eq!(pi.identity_file.as_deref(), Some("~/.ssh/id_ed25519"));

        let raspberry = &hosts[1];
        assert_eq!(raspberry.hostname, "192.168.56.10");

        let oracle = &hosts[2];
        assert_eq!(oracle.port, 2222);
        assert!(
            oracle
                .identity_file
                .as_deref()
                .unwrap()
                .ends_with("/.ssh/oracle_fallback")
        );

        let plain = &hosts[3];
        assert_eq!(plain.hostname, "plain");
        assert_eq!(plain.user.as_deref(), Some("fallback"));
    }

    #[test]
    fn specific_before_wildcard_wins() {
        let text = "Host pi\n  User jo\nHost *\n  User other\n  Port 2200\n";
        let hosts = parse_hosts(text, Path::new("/tmp"));
        assert_eq!(hosts[0].user.as_deref(), Some("jo"));
        assert_eq!(hosts[0].port, 2200);
    }

    #[test]
    fn glob_and_negation() {
        assert!(glob_match("*.internal", "a.internal"));
        assert!(glob_match("h?st", "host"));
        assert!(!glob_match("*.internal", "a.external"));
        let b = Block {
            patterns: vec!["*.internal".into(), "!bad.internal".into()],
            ..Default::default()
        };
        assert!(block_matches(&b, "good.internal"));
        assert!(!block_matches(&b, "bad.internal"));
    }

    #[test]
    fn linked_config_preserves_explicit_agent_identity() {
        let mut hosts = parse_hosts(SAMPLE, Path::new("/tmp"));
        let mut server = to_server(&hosts[0], &HashSet::new()).unwrap();
        server.auth = AuthKind::Agent;
        server.key_path = Some("~/.ssh/selected.pub".into());
        hosts[0].hostname = "192.0.2.123".into();
        hosts[0].identity_file = Some("~/.ssh/another-private-key".into());
        assert!(sync_linked(&mut server, &hosts));
        assert_eq!(server.addresses[0].host, "192.0.2.123");
        assert_eq!(server.auth, AuthKind::Agent);
        assert_eq!(server.key_path.as_deref(), Some("~/.ssh/selected.pub"));
    }

    #[test]
    fn to_server_and_sync() {
        let hosts = parse_hosts(
            "Host My Pi\n HostName 192.168.56.10\n User jo\n IdentityFile ~/.ssh/k\n",
            Path::new("/tmp"),
        );
        assert_eq!(hosts.len(), 2); // "My" and "Pi" are two patterns
        let mut ids = HashSet::new();
        ids.insert("pi".to_string());
        let srv = to_server(&hosts[1], &ids).unwrap();
        assert_eq!(srv.id, "pi-2");
        assert_eq!(srv.addresses[0].kind, AddressType::Lan);
        assert!(srv.network_aware);
        assert_eq!(srv.key_path.as_deref(), Some("~/.ssh/k"));

        let mut s2 = srv.clone();
        let changed = vec![SshHostEntry {
            alias: "Pi".into(),
            hostname: "192.168.56.70".into(),
            user: Some("jo2".into()),
            port: 2022,
            identity_file: None,
            imported: true,
        }];
        assert!(sync_linked(&mut s2, &changed));
        assert_eq!(s2.addresses[0].host, "192.168.56.70");
        assert_eq!(s2.user, "jo2");
        assert_eq!(s2.port, 2022);
        assert!(!sync_linked(&mut s2, &changed));
    }

    #[test]
    fn rejects_unsafe_values() {
        let e = SshHostEntry {
            alias: "evil".into(),
            hostname: "-oProxyCommand=x".into(),
            user: None,
            port: 22,
            identity_file: None,
            imported: false,
        };
        assert!(to_server(&e, &HashSet::new()).is_none());
    }

    #[test]
    fn include_is_followed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("extra"), "Host inc\n HostName 10.0.0.5\n").unwrap();
        let hosts = parse_hosts("Include extra\nHost main\n", dir.path());
        let names: Vec<_> = hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(names, vec!["inc", "main"]);
    }
}
