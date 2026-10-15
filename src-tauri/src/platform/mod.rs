//! Platform abstraction. Everything OS-specific (ICMP, routing table, terminal
//! apps, privilege escalation, interface inspection) goes through [`Platform`]
//! so the rest of the app is testable with [`MockPlatform`].

#[cfg(target_os = "macos")]
mod macos;
mod mock;
pub mod parse;

#[cfg(target_os = "macos")]
pub use macos::MacPlatform;
pub use mock::MockPlatform;

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;

use crate::error::{AppError, AppResult};
use crate::storage::config::{ExternalTerminal, PrivilegeMode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultRoute {
    pub interface: String,
    pub gateway: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

#[async_trait]
pub trait Platform: Send + Sync {
    /// ICMP echo; returns round-trip latency in ms, `None` on timeout/failure.
    async fn ping(&self, host: &str, timeout: Duration) -> Option<f64>;
    async fn default_route(&self) -> Option<DefaultRoute>;
    /// MAC address of the default gateway, normalized to `aa:bb:cc:dd:ee:ff`.
    async fn gateway_mac(&self) -> Option<String>;
    /// Launch an external terminal running `argv` (already validated, e.g. `ssh -p 22 user@host`).
    async fn launch_terminal(&self, kind: ExternalTerminal, argv: &[String]) -> AppResult<()>;
    /// Run a privileged command (argv form) using the configured mode.
    async fn run_privileged(
        &self,
        argv: &[String],
        mode: PrivilegeMode,
    ) -> AppResult<CommandOutput>;
    /// Whether a tunnel-like interface (`utun*`, `wg*`) carries this IPv4 address.
    async fn tunnel_has_ipv4(&self, addr: Ipv4Addr) -> bool;
}

pub fn platform_default() -> Arc<dyn Platform> {
    #[cfg(target_os = "macos")]
    {
        Arc::new(MacPlatform)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Arc::new(MockPlatform::default())
    }
}

/// POSIX single-quote escaping for one argument.
pub fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "@%+=:,./_-~".contains(c))
        && !s.starts_with('~')
    {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}

pub fn shell_join(argv: &[String]) -> String {
    argv.iter()
        .map(|a| shell_quote(a))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Split a configured command template on whitespace and substitute `{conf}`
/// with `conf` as a single argument (spaces in the path stay intact).
pub fn split_command(template: &str, conf: Option<&str>) -> AppResult<Vec<String>> {
    let argv: Vec<String> = template
        .split_whitespace()
        .map(|part| match conf {
            Some(c) => part.replace("{conf}", c),
            None => part.to_string(),
        })
        .collect();
    if argv.is_empty() {
        return Err(AppError::InvalidInput("empty command".into()));
    }
    if template.contains("{conf}") && conf.is_none() {
        return Err(AppError::InvalidInput(
            "WireGuard config path is not set".into(),
        ));
    }
    Ok(argv)
}

/// Run a command with a timeout, without a shell.
pub async fn run_command(
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> AppResult<CommandOutput> {
    let fut = tokio::process::Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .output();
    let out = tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| AppError::Timeout)?
        .map_err(|e| AppError::Platform(format!("failed to run {program}: {e}")))?;
    Ok(CommandOutput {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("abc"), "abc");
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
        assert_eq!(shell_quote(""), "''");
        assert_eq!(shell_quote("$(rm -rf /)"), "'$(rm -rf /)'");
        assert_eq!(shell_quote("~/x"), "'~/x'");
    }

    #[test]
    fn split_with_conf() {
        let v = split_command(
            "/opt/homebrew/bin/wg-quick up {conf}",
            Some("/Users/x/my wg.conf"),
        )
        .unwrap();
        assert_eq!(
            v,
            vec!["/opt/homebrew/bin/wg-quick", "up", "/Users/x/my wg.conf"]
        );
        assert!(split_command("wg-quick up {conf}", None).is_err());
        assert!(split_command("   ", None).is_err());
    }
}
