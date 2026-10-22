//! Host key verification (TOFU with hard block on change).
//!
//! The app keeps its own OpenSSH-format `known_hosts` in the data dir. The
//! user's `~/.ssh/known_hosts` can optionally be consulted as a read-only
//! trusted source (hashed entries supported).
//!
//! Policy:
//! - key matches a stored key → trusted
//! - app store has *any* key for host:port but none matches → **mismatch**
//!   (also when the algorithm differs – russh negotiates a stable algorithm, so
//!   a different one is treated as a change; the user can remove the old key)
//! - system file has a same-algorithm key that differs → mismatch
//! - otherwise → unknown (UI must ask; nothing is trusted implicitly)

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

use parking_lot::Mutex;
use russh::keys::ssh_key::{
    Certificate,
    certificate::CertType,
    known_hosts::{HostPatterns, KnownHosts, Marker},
};
use russh::keys::{HashAlg, PublicKey};
use serde::Serialize;
use ts_rs::TS;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Trusted,
    Unknown,
    Mismatch,
}

#[derive(Debug, Clone, Serialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct HostKeyEntry {
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
}

pub fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

pub fn algorithm(key: &PublicKey) -> String {
    key.algorithm().as_str().to_string()
}

fn host_pattern(host: &str, port: u16) -> String {
    if port == 22 {
        host.to_string()
    } else {
        format!("[{host}]:{port}")
    }
}

fn parse_host_pattern(p: &str) -> Option<(String, u16)> {
    if let Some(rest) = p.strip_prefix('[') {
        let (h, port) = rest.split_once("]:")?;
        Some((h.to_string(), port.parse().ok()?))
    } else {
        Some((p.to_string(), 22))
    }
}

struct Line {
    host: String,
    port: u16,
    key: PublicKey,
}

pub struct HostKeyStore {
    path: PathBuf,
    system: Mutex<Option<PathBuf>>,
    lock: Mutex<()>,
}

impl HostKeyStore {
    pub fn new(path: PathBuf, system: Option<PathBuf>) -> Self {
        Self {
            path,
            system: Mutex::new(system),
            lock: Mutex::new(()),
        }
    }

    pub fn set_system(&self, system: Option<PathBuf>) {
        *self.system.lock() = system;
    }

    fn read_lines(&self) -> AppResult<Vec<Line>> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e.into()),
        };
        let mut out = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.split_whitespace();
            let (Some(hosts), Some(_alg), Some(b64)) = (parts.next(), parts.next(), parts.next())
            else {
                tracing::warn!(line = n + 1, "ignoring malformed known_hosts line");
                continue;
            };
            let Ok(key) = russh::keys::parse_public_key_base64(b64) else {
                tracing::warn!(line = n + 1, "ignoring unparseable known_hosts key");
                continue;
            };
            for h in hosts.split(',') {
                if let Some((host, port)) = parse_host_pattern(h) {
                    out.push(Line {
                        host,
                        port,
                        key: key.clone(),
                    });
                }
            }
        }
        Ok(out)
    }

    pub fn check(&self, host: &str, port: u16, key: &PublicKey) -> AppResult<Verdict> {
        let _g = self.lock.lock();
        let own: Vec<Line> = self
            .read_lines()?
            .into_iter()
            .filter(|l| l.host == host && l.port == port)
            .collect();
        if own.iter().any(|l| &l.key == key) {
            return Ok(Verdict::Trusted);
        }
        if !own.is_empty() {
            return Ok(Verdict::Mismatch);
        }
        let system = self.system.lock().clone();
        if let Some(sys) = &system {
            match russh::keys::known_hosts::known_host_keys_path(host, port, sys) {
                Ok(keys) => {
                    if keys.iter().any(|(_, k)| k == key) {
                        return Ok(Verdict::Trusted);
                    }
                    if keys.iter().any(|(_, k)| k.algorithm() == key.algorithm()) {
                        return Ok(Verdict::Mismatch);
                    }
                }
                Err(e) => tracing::warn!("could not read system known_hosts: {e}"),
            }
        }
        Ok(Verdict::Unknown)
    }

    pub fn check_certificate(
        &self,
        host: &str,
        port: u16,
        certificate: &Certificate,
    ) -> AppResult<()> {
        let invalid = || {
            AppError::InvalidInput(
            "The SSH host certificate could not be verified. Check its trusted CA, hostname, validity and revocation status.".into()
        )
        };
        if certificate.cert_type() != CertType::Host
            || !certificate.critical_options().is_empty()
            || !certificate
                .valid_principals()
                .iter()
                .any(|principal| principal.eq_ignore_ascii_case(host))
        {
            return Err(invalid());
        }
        let _guard = self.lock.lock();
        let mut paths = vec![self.path.clone()];
        if let Some(system) = self.system.lock().clone() {
            paths.push(system);
        }
        let mut authorities = Vec::new();
        let target = host_pattern(host, port).to_ascii_lowercase();
        for path in paths {
            let contents = match std::fs::read_to_string(path) {
                Ok(contents) => contents,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => return Err(invalid()),
            };
            for entry in KnownHosts::new(&contents) {
                let entry = entry.map_err(|_| invalid())?;
                match entry.marker() {
                    Some(Marker::Revoked)
                        if entry.public_key().key_data() == certificate.signature_key()
                            || entry.public_key().key_data() == certificate.public_key() =>
                    {
                        return Err(invalid());
                    }
                    Some(Marker::CertAuthority) => {
                        if let HostPatterns::Patterns(patterns) = entry.host_patterns() {
                            let mut matched = false;
                            let mut excluded = false;
                            for pattern in patterns {
                                let (negated, pattern) = match pattern.strip_prefix('!') {
                                    Some(pattern) => (true, pattern),
                                    None => (false, pattern.as_str()),
                                };
                                if super::ssh_config::glob_match(
                                    &pattern.to_ascii_lowercase(),
                                    &target,
                                ) {
                                    if negated {
                                        excluded = true;
                                    } else {
                                        matched = true;
                                    }
                                }
                            }
                            if matched && !excluded {
                                authorities.push(entry.public_key().fingerprint(HashAlg::Sha256));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        certificate
            .validate(authorities.iter())
            .map_err(|_| invalid())
    }

    pub fn trust(&self, host: &str, port: u16, key: &PublicKey) -> AppResult<()> {
        let _g = self.lock.lock();
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let b64 = key.to_openssh().map_err(|e| AppError::Ssh(e.to_string()))?;
        // `to_openssh` yields "<alg> <base64> [comment]" – drop the comment.
        let mut it = b64.split_whitespace();
        let (alg, data) = (it.next().unwrap_or_default(), it.next().unwrap_or_default());
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(f, "{} {alg} {data}", host_pattern(host, port))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    /// Remove all stored keys for host:port from the app store. Returns the number removed.
    pub fn remove(&self, host: &str, port: u16) -> AppResult<usize> {
        let _g = self.lock.lock();
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(e.into()),
        };
        let pat = host_pattern(host, port);
        let mut removed = 0;
        let kept: Vec<&str> = text
            .lines()
            .filter(|l| {
                let first = l.split_whitespace().next().unwrap_or("");
                let hit = first.split(',').any(|h| h == pat);
                if hit {
                    removed += 1;
                }
                !hit
            })
            .collect();
        let mut out = kept.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        std::fs::write(&self.path, out)?;
        Ok(removed)
    }

    pub fn list(&self) -> AppResult<Vec<HostKeyEntry>> {
        let _g = self.lock.lock();
        Ok(self
            .read_lines()?
            .into_iter()
            .map(|l| HostKeyEntry {
                algorithm: algorithm(&l.key),
                fingerprint: fingerprint(&l.key),
                host: l.host,
                port: l.port,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Public test keys (not secrets).
    const ED1: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
    const ED2: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIA6rWI3G1sz07DnfFlrouTcysQlj2P+jpNSOEWD9OJ3X";

    fn key(b64: &str) -> PublicKey {
        russh::keys::parse_public_key_base64(b64).unwrap()
    }

    #[test]
    fn tofu_flow_and_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let store = HostKeyStore::new(dir.path().join("known_hosts"), None);
        let k1 = key(ED1);
        let k2 = key(ED2);
        assert_eq!(store.check("h", 2222, &k1).unwrap(), Verdict::Unknown);
        store.trust("h", 2222, &k1).unwrap();
        assert_eq!(store.check("h", 2222, &k1).unwrap(), Verdict::Trusted);
        assert_eq!(store.check("h", 2222, &k2).unwrap(), Verdict::Mismatch);
        // other port is independent
        assert_eq!(store.check("h", 22, &k2).unwrap(), Verdict::Unknown);

        let list = store.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].port, 2222);
        assert!(list[0].fingerprint.starts_with("SHA256:"));
        assert_eq!(list[0].algorithm, "ssh-ed25519");

        assert_eq!(store.remove("h", 2222).unwrap(), 1);
        assert_eq!(store.check("h", 2222, &k2).unwrap(), Verdict::Unknown);
    }

    #[test]
    fn system_known_hosts_is_consulted() {
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("system_known_hosts");
        std::fs::write(&sys, format!("# comment\nexample.org ssh-ed25519 {ED1}\n")).unwrap();
        let store = HostKeyStore::new(dir.path().join("kh"), Some(sys));
        assert_eq!(
            store.check("example.org", 22, &key(ED1)).unwrap(),
            Verdict::Trusted
        );
        assert_eq!(
            store.check("example.org", 22, &key(ED2)).unwrap(),
            Verdict::Mismatch
        );
        assert_eq!(
            store.check("other.org", 22, &key(ED2)).unwrap(),
            Verdict::Unknown
        );
    }

    #[test]
    fn malformed_lines_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("kh");
        std::fs::write(
            &p,
            format!("garbage\n[h]:2222 ssh-ed25519 notbase64\nh ssh-ed25519 {ED1}\n"),
        )
        .unwrap();
        let store = HostKeyStore::new(p, None);
        assert_eq!(store.check("h", 22, &key(ED1)).unwrap(), Verdict::Trusted);
    }
}
