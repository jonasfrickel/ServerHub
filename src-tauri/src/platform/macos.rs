//! macOS implementation. All external programs are invoked with absolute paths
//! and argument vectors – never through a shell with interpolated input.

use std::net::Ipv4Addr;
use std::time::Duration;

use async_trait::async_trait;

use super::{CommandOutput, DefaultRoute, Platform, parse, run_command, shell_join};
use crate::error::{AppError, AppResult};
use crate::storage::config::{ExternalTerminal, PrivilegeMode, is_valid_host};

const OSASCRIPT: &str = "/usr/bin/osascript";

pub struct MacPlatform;

#[async_trait]
impl Platform for MacPlatform {
    async fn ping(&self, host: &str, timeout: Duration) -> Option<f64> {
        if !is_valid_host(host) {
            return None;
        }
        let secs = timeout.as_secs().max(1).to_string();
        let out = run_command(
            "/sbin/ping",
            &["-c", "1", "-t", &secs, "-n", host],
            timeout + Duration::from_secs(1),
        )
        .await
        .ok()?;
        if out.status != 0 {
            return None;
        }
        parse::ping_latency(&out.stdout)
    }

    async fn default_route(&self) -> Option<DefaultRoute> {
        let out = run_command(
            "/sbin/route",
            &["-n", "get", "default"],
            Duration::from_secs(3),
        )
        .await
        .ok()?;
        parse::default_route(&out.stdout)
    }

    async fn gateway_mac(&self) -> Option<String> {
        let route = self.default_route().await?;
        if route.gateway.parse::<Ipv4Addr>().is_err() {
            return None;
        }
        let out = run_command(
            "/usr/sbin/arp",
            &["-n", &route.gateway],
            Duration::from_secs(3),
        )
        .await
        .ok()?;
        parse::arp_mac(&out.stdout)
    }

    async fn launch_terminal(&self, kind: ExternalTerminal, argv: &[String]) -> AppResult<()> {
        let cmdline = shell_join(argv);
        let out = match kind {
            // The command is passed as an AppleScript argument (`argv`), so no
            // AppleScript string escaping of user data is needed.
            ExternalTerminal::TerminalApp => {
                run_command(
                    OSASCRIPT,
                    &[
                        "-e",
                        "on run argv",
                        "-e",
                        "tell application \"Terminal\"",
                        "-e",
                        "activate",
                        "-e",
                        "do script (item 1 of argv)",
                        "-e",
                        "end tell",
                        "-e",
                        "end run",
                        &cmdline,
                    ],
                    Duration::from_secs(15),
                )
                .await?
            }
            ExternalTerminal::Iterm2 => {
                run_command(
                    OSASCRIPT,
                    &[
                        "-e",
                        "on run argv",
                        "-e",
                        "tell application \"iTerm\"",
                        "-e",
                        "activate",
                        "-e",
                        "set w to (create window with default profile)",
                        "-e",
                        "tell current session of w to write text (item 1 of argv)",
                        "-e",
                        "end tell",
                        "-e",
                        "end run",
                        &cmdline,
                    ],
                    Duration::from_secs(15),
                )
                .await?
            }
            ExternalTerminal::Ghostty => {
                let mut args: Vec<&str> = vec!["-na", "Ghostty", "--args", "-e"];
                args.extend(argv.iter().map(String::as_str));
                run_command("/usr/bin/open", &args, Duration::from_secs(15)).await?
            }
        };
        if out.status != 0 {
            tracing::warn!(status = out.status, stderr = %out.stderr.trim(), "terminal launch failed");
            return Err(AppError::Platform(
                "The terminal application could not be started.".into(),
            ));
        }
        Ok(())
    }

    async fn run_privileged(
        &self,
        argv: &[String],
        mode: PrivilegeMode,
    ) -> AppResult<CommandOutput> {
        match mode {
            PrivilegeMode::Osascript => {
                let cmdline = shell_join(argv);
                run_command(
                    OSASCRIPT,
                    &[
                        "-e",
                        "on run argv",
                        "-e",
                        "do shell script (item 1 of argv) with administrator privileges",
                        "-e",
                        "end run",
                        &cmdline,
                    ],
                    Duration::from_secs(120),
                )
                .await
            }
            PrivilegeMode::Sudoers => {
                let mut args: Vec<&str> = vec!["-n", "--"];
                args.extend(argv.iter().map(String::as_str));
                run_command("/usr/bin/sudo", &args, Duration::from_secs(60)).await
            }
        }
    }

    async fn tunnel_has_ipv4(&self, addr: Ipv4Addr) -> bool {
        match run_command("/sbin/ifconfig", &[], Duration::from_secs(3)).await {
            Ok(out) => parse::tunnel_has_ipv4(&out.stdout, addr),
            Err(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Native smoke test (non-interactive commands only).
    #[tokio::test]
    async fn native_route_and_ping_localhost() {
        let p = MacPlatform;
        let lat = p.ping("127.0.0.1", Duration::from_secs(2)).await;
        assert!(lat.is_some(), "ping to localhost should succeed");
        // default route may be absent on offline CI machines; just must not panic
        let _ = p.default_route().await;
        let _ = p.gateway_mac().await;
        assert!(!p.tunnel_has_ipv4("192.0.2.123".parse().unwrap()).await);
        assert!(p.ping("-oBad", Duration::from_secs(1)).await.is_none());
    }
}
