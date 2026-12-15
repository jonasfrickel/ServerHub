# Changelog

All notable changes to ServerHub will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - Initial Public Preview

### Added

- Local-first macOS desktop application (Tauri 2, Rust, React/TypeScript, Tailwind CSS) with zero cloud backend or telemetry.
- Multi-server management with ordered LAN / WireGuard / public addresses, automatic network-context detection, and read-only `~/.ssh/config` import/sync.
- Persistent SSH connection pool supporting password, OpenSSH private key (with passphrase), and SSH-agent authentication.
- Strict TOFU host-key verification with mismatch hard-blocking and explicit host-scoped `@cert-authority` host-certificate verification.
- Multiple integrated `xterm.js` PTY tabs plus external launch support for Terminal.app, iTerm2, and Ghostty.
- SFTP browser with upload, download, multi-entry download, recursive folder exports, native macOS Finder file-promise dragging, rename, mkdir, progress, cancellation, and overwrite/delete confirmations.
- Agentless SSH Linux monitoring (CPU, RAM/swap, temperature, disks, network, Raspberry Pi throttling, Docker, WireGuard peers, uptime/load average, optional cached APT update reports) with SQLite history and uPlot charts.
- HTTP(S) checks with expected status codes, latency, optional self-signed TLS, and certificate-expiry warnings.
- Debounced offline, recovery, and threshold alerts with notification history.
- WireGuard tunnel control via `osascript` admin prompt, scoped `sudoers`, or macOS `sudo/PAM` Touch ID, plus custom menu-bar popover and Spotlight-style keyboard launcher (`Alt+Space`).
- English and German UI, launcher, tray menu, and notification localization (`settings.language: en | de`).
- Optional Bitwarden/Vaultwarden CLI credential provider, optional macOS owner/Touch ID credential gate, manual iCloud/shared-folder config sync, and local Raycast Script Command.
- Isolated Docker `sshd` integration tests and local demo profile (`scripts/dev-local.sh`), plus automated Apple Silicon `.dmg` + `SHA256SUMS.txt` GitHub Releases.

### Notes

- Preview builds are Apple Silicon (`aarch64-apple-darwin`) only and are currently unsigned and not notarized.
