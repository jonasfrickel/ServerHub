//! macOS implementation. All external programs are invoked with absolute paths
//! and argument vectors – never through a shell with interpolated input.

use std::net::Ipv4Addr;
use std::time::Duration;

use async_trait::async_trait;

use super::{CommandOutput, DefaultRoute, Platform, parse, run_command, shell_join};
use crate::error::{AppError, AppResult};
use crate::storage::config::{ExternalTerminal, PrivilegeMode, is_valid_host};

const OSASCRIPT: &str = "/usr/bin/osascript";
const HOMEBREW_PATH: &str = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin";

fn pam_uses_touch_id(contents: &str) -> bool {
    contents.lines().any(|line| {
        let line = line.split('#').next().unwrap_or("");
        let fields: Vec<_> = line.split_whitespace().collect();
        fields.first() == Some(&"auth")
            && fields
                .get(2)
                .is_some_and(|module| *module == "pam_tid.so" || module.ends_with("/pam_tid.so"))
    })
}

fn sudo_uses_touch_id(pam: &str, local: &str) -> bool {
    pam_uses_touch_id(pam)
        || (pam.lines().any(|line| {
            let fields: Vec<_> = line
                .split('#')
                .next()
                .unwrap_or("")
                .split_whitespace()
                .collect();
            fields.as_slice() == ["auth", "include", "sudo_local"]
        }) && pam_uses_touch_id(local))
}

fn touch_id_command(argv: &[String]) -> AppResult<Vec<String>> {
    let Some(program) = argv
        .first()
        .filter(|program| std::path::Path::new(program).is_absolute())
    else {
        return Err(AppError::InvalidInput(
            "WireGuard must use an absolute executable path without a sudo prefix.".into(),
        ));
    };
    if program.rsplit('/').next() == Some("sudo") {
        return Err(AppError::InvalidInput(
            "Do not include sudo in the WireGuard command; the selected privilege mode adds it."
                .into(),
        ));
    }
    let mut command: Vec<String> = ["/usr/bin/sudo", "-k", "-S", "-p", "", "--", "/usr/bin/env"]
        .iter()
        .map(|argument| (*argument).into())
        .collect();
    command.push(format!("PATH={HOMEBREW_PATH}"));
    command.extend_from_slice(argv);
    Ok(command)
}

async fn run_in_pty(argv: &[String]) -> AppResult<CommandOutput> {
    let mut args = vec!["-q", "/dev/null"];
    args.extend(argv.iter().map(String::as_str));
    let mut output = run_command("/usr/bin/script", &args, Duration::from_secs(120)).await?;
    output.stdout = output.stdout.replace("\r\n", "\n");
    if output.status != 0 {
        if !output.stderr.is_empty() && !output.stdout.is_empty() {
            output.stderr.push('\n');
        }
        output.stderr.push_str(&output.stdout);
    }
    Ok(output)
}

async fn run_with_touch_id(argv: &[String]) -> AppResult<CommandOutput> {
    let command = touch_id_command(argv)?;
    let pam = std::fs::read_to_string("/etc/pam.d/sudo").unwrap_or_default();
    let local = std::fs::read_to_string("/etc/pam.d/sudo_local").unwrap_or_default();
    if !sudo_uses_touch_id(&pam, &local) {
        return Err(AppError::Platform("Touch ID for sudo is not enabled in macOS. Enable pam_tid.so in sudo_local yourself; ServerHub does not change system authentication settings.".into()));
    }
    unsafe extern "C" {
        fn serverhub_biometrics_available() -> i32;
    }
    if unsafe { serverhub_biometrics_available() } != 1 {
        return Err(AppError::Platform("Touch ID is currently unavailable. Check your enrolled fingerprints and unlock the Mac; no administrator password was requested or stored.".into()));
    }
    let mut output = run_in_pty(&command).await?;
    if output.status != 0
        && (output.stderr.contains("no password was provided")
            || output.stderr.contains("a password is required")
            || output.stderr.contains("no password provided"))
    {
        output.stderr = "Touch ID did not authorize sudo. Check the macOS Touch ID/PAM setup; ServerHub does not accept administrator passwords in this mode.".into();
    }
    Ok(output)
}

fn administrator_command(argv: &[String]) -> String {
    format!(
        "export PATH=/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin; {}",
        shell_join(argv)
    )
}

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
                let cmdline = administrator_command(argv);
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
            PrivilegeMode::TouchId => run_with_touch_id(argv).await,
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

    #[test]
    fn touch_id_uses_pam_without_apple_script_or_noninteractive_sudo() {
        assert!(pam_uses_touch_id("auth sufficient pam_tid.so\n"));
        assert!(!pam_uses_touch_id("#auth sufficient pam_tid.so\n"));
        assert!(!pam_uses_touch_id("auth required pam_opendirectory.so\n"));
        assert!(sudo_uses_touch_id(
            "auth include sudo_local\n",
            "auth sufficient pam_tid.so\n"
        ));
        assert!(!sudo_uses_touch_id(
            "# auth include sudo_local\n",
            "auth sufficient pam_tid.so\n"
        ));
        let command = touch_id_command(&[
            "/opt/homebrew/bin/wg-quick".into(),
            "up".into(),
            "/tmp/home tunnel.conf".into(),
        ])
        .unwrap();
        assert_eq!(command[0], "/usr/bin/sudo");
        assert!(command.iter().any(|argument| argument == "-k"));
        assert!(
            !command
                .iter()
                .any(|argument| argument == "-n" || argument.contains("osascript"))
        );
        assert_eq!(command.last().unwrap(), "/tmp/home tunnel.conf");
        assert!(touch_id_command(&["sudo".into(), "wg-quick".into()]).is_err());
        assert!(touch_id_command(&["/usr/bin/sudo".into(), "wg-quick".into()]).is_err());
    }

    #[tokio::test]
    async fn touch_id_pty_preserves_arguments_and_failure_status_without_root() {
        let output = run_in_pty(&["/usr/bin/tty".into()]).await.unwrap();
        assert_eq!(output.status, 0);
        assert!(output.stdout.contains("/dev/"), "{}", output.stdout);
        let argument = "a b; $(printf not-executed)";
        let output = run_in_pty(&["/usr/bin/printf".into(), "%s".into(), argument.into()])
            .await
            .unwrap();
        assert_eq!(output.status, 0);
        assert!(output.stdout.contains(argument));
        let output = run_in_pty(&[
            "/bin/sh".into(),
            "-c".into(),
            "printf test-failure >&2; exit 7".into(),
        ])
        .await
        .unwrap();
        assert_eq!(output.status, 7);
        assert!(output.stderr.contains("test-failure"));
        let command = [
            "/bin/sh".into(),
            "-c".into(),
            "if IFS= read -r password; then exit 20; else exit 9; fi".into(),
        ];
        let output = tokio::time::timeout(Duration::from_secs(3), run_in_pty(&command))
            .await
            .expect("PTY must provide EOF, not wait for an administrator password")
            .unwrap();
        assert_eq!(output.status, 9);
    }

    #[test]
    fn administrator_command_prefers_homebrew_and_quotes_arguments() {
        let argv = vec![
            "/opt/homebrew/bin/wg-quick".into(),
            "up".into(),
            "/Users/test/my tunnel's.conf".into(),
        ];
        assert_eq!(
            administrator_command(&argv),
            "export PATH=/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin; /opt/homebrew/bin/wg-quick up '/Users/test/my tunnel'\\''s.conf'"
        );
    }

    #[tokio::test]
    async fn administrator_command_sets_path_without_interpreting_arguments() {
        let cmdline = administrator_command(&["/usr/bin/printenv".into(), "PATH".into()]);
        let out = run_command(
            "/usr/bin/env",
            &["-i", "PATH=/usr/bin:/bin", "/bin/sh", "-c", &cmdline],
            Duration::from_secs(5),
        )
        .await
        .unwrap();
        assert_eq!(out.status, 0);
        assert_eq!(
            out.stdout.trim(),
            "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
        );

        let argument = "my tunnel's.conf; $(printf injected)";
        let cmdline =
            administrator_command(&["/usr/bin/printf".into(), "%s".into(), argument.into()]);
        let out = run_command("/bin/sh", &["-c", &cmdline], Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(out.status, 0);
        assert_eq!(out.stdout, argument);
    }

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
