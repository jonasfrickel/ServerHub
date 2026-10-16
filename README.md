# ServerHub

Local-first macOS SSH client and homelab dashboard. ServerHub combines SSH
terminal tabs, SFTP file browsing, agentless Linux monitoring, notification
rules, a menu-bar status icon and a keyboard launcher. **No cloud backend,
telemetry or account is required.**

> Status: development build. Use the included Docker test server first.
> The app is not signed or notarized, macOS UI integrations need the
> [manual tests](docs/MANUAL_TEST_MACOS.md), and the final license has not
> been selected.

## Features

- Unlimited servers with ordered LAN / WireGuard / public addresses, network
  context and optional import/sync from `~/.ssh/config` (read-only).
- One persistent SSH connection per server, password or OpenSSH private key
  authentication (ed25519, ECDSA, RSA), passphrase prompt and optional Keychain
  storage. TOFU fingerprint verification; changed keys are blocked.
- Multiple integrated `xterm.js` PTY tabs; launch Terminal.app, iTerm2 or
  Ghostty; SFTP upload/download/rename/delete with progress, cancel and
  confirmation for overwrite/delete.
- Combined agentless SSH metrics: CPU, RAM/swap, temperature, disks, network,
  Raspberry Pi throttling, Docker and WireGuard peers. Capability hints,
  three-tier reachability, uPlot charts and seven-day configurable SQLite
  retention (default 24 h).
- HTTP(S) checks with expected status codes, latency, optional self-signed
  TLS and certificate-expiry warnings. Offline, recovery and threshold
  notifications with debounce; notification history.
- WireGuard control via administrator prompt (`osascript`) or restricted
  sudoers rule, status in the sidebar and menu bar; Spotlight-like launcher
  (default `Alt+Space`), link tiles and audit log with CSV export.

## Requirements

- macOS 12+ (Apple Silicon; Intel/universal builds are not verified).
- Xcode Command Line Tools: `xcode-select --install` (or full Xcode).
- Rust stable (tested with 1.99.0): [rustup.rs](https://rustup.rs/);
  install `rustfmt` and `clippy` via `rustup component add rustfmt clippy`.
- Node.js **22+** (tested with 24.20.0) and npm **11+**.
- Docker Desktop, only for integration tests.

## Build on macOS

```sh
git clone <your-repository-url> serverhub
cd serverhub
npm ci
npm run tauri dev
# In a second step, make the release build:
npm run tauri build
```

The unsigned `.app` is at
`src-tauri/target/release/bundle/macos/ServerHub.app`; the `.dmg` is at
`src-tauri/target/release/bundle/dmg/`. macOS Gatekeeper may block an unsigned
app: right-click → **Open** and confirm. Alternatively, for a build you
personally produced and trust, remove the quarantine attribute:

```sh
xattr -dr com.apple.quarantine "src-tauri/target/release/bundle/macos/ServerHub.app"
```

Do not disable Gatekeeper globally. For distribution, sign and notarize the
app under your own Apple Developer identity first.

The app creates a commented config in
`~/Library/Application Support/ServerHub/config.yaml` on first start.
Its database, host keys and rolling logs are in the app data directory
(shown in Settings). A full, **non-secret example** is
[`config.example.yaml`](config.example.yaml). Copy/import it, then replace
the placeholder addresses, domains, users and key paths with your own.
Never put passwords, key passphrases, API tokens or private keys in YAML.
HTTP check and link URLs with embedded credentials or query parameters are
rejected to avoid accidental token storage in URLs.
Secrets are stored in the macOS Keychain under service `ServerHub`
(account = server ID or `ID:passphrase`), or held only in memory when
“Remember” is left unchecked. macOS may ask to allow Keychain access;
canceling it prevents authentication until the secret is entered again.
To bypass an inaccessible Keychain entirely, use the **key button** beside
SSH on a server card. Enter the SSH password (or protected-key passphrase)
before connecting; it is kept in memory only until ServerHub exits and is
never written to config, SQLite or Keychain. A normal SSH attempt can also
offer session-only entry if Keychain access is denied.
If the Keychain's **login** password is not accepted, it may still be the
previous macOS account password after a password change. Do not reset the
Keychain without a backup: doing so can lose other stored credentials.
ServerHub's isolated Docker demo does not access Keychain at all.

**Local Network permission:** macOS may ask to allow access to LAN servers.
Grant access to ServerHub (or to the app launching `tauri dev`) in System
Settings → Privacy & Security → Local Network. If a server fails despite
being visible in the router/ARP table, independently test SSH from
Terminal.app before assuming an application bug. We do not run automated
tests against your actual servers.

### Network context

Configure your router's gateway MAC (Settings → “Detect current gateway as
home”) and/or a LAN home-probe server. Home prefers LAN; VPN prefers LAN over
the full tunnel, falling back to the WireGuard address; away prefers public
or shows “Requires VPN”. Public-only servers can opt out of network awareness.
Use a private address for the LAN entry, not `public`.

### WireGuard

Specify the local `.conf` in Settings. The default commands use Homebrew
`/opt/homebrew/bin/wg-quick` and require administrator privileges. The
`osascript` mode prompts for an admin password; ServerHub never captures it.
The `sudoers` mode uses `sudo -n` and requires an administrator-installed,
**exactly scoped** sudoers rule. Replace the path and user in the example
below, then validate via `visudo`:

```text
# /etc/sudoers.d/serverhub (example only; never grant blanket NOPASSWD)
your_local_user ALL=(root) NOPASSWD: /opt/homebrew/bin/wg-quick up /Users/your_local_user/wireguard/home.conf
your_local_user ALL=(root) NOPASSWD: /opt/homebrew/bin/wg-quick down /Users/your_local_user/wireguard/home.conf
your_local_user ALL=(root) NOPASSWD: /opt/homebrew/bin/wg show interfaces
```

If `wg-quick` is somewhere else, use its actual absolute path in both
Settings and sudoers. Always confirm before bringing a production tunnel
down. Pi Docker collectors may require the SSH user to join the Docker
group; on a test machine: `sudo usermod -aG docker <user>`, then sign out and
back in. Docker group membership is effectively root-equivalent: only grant
it to trusted users.

## Testing

```sh
# Backend, frontend, formatting and lint checks
cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
cd .. && npm run lint && npm run format:check && npm run typecheck && npm test

# Local throw-away sshd (generates random test-only credentials in
# .test-sshd/, which is git-ignored); never targets real servers
scripts/test-sshd.sh test
scripts/test-sshd.sh down
```

For a fully isolated interactive demo (no macOS Keychain access, no real
server connections), run `scripts/dev-local.sh` after installing dependencies.
It uses a separate git-ignored profile under `.test-sshd/isolated` and rejects
non-loopback server addresses and HTTP checks. Secrets entered there exist
only in memory for the current process. To connect to your own servers later,
run `npm run tauri dev` **without** `SERVERHUB_HOME` and check the macOS
manual-test checklist first.

`npm run gen:types` exports IPC types from Rust into
`src/types/generated/`; do not edit generated files. Use a dedicated
feature branch and a reviewed pull request to merge changes. See
[`docs/PLAN.md`](docs/PLAN.md) for architecture and decisions and
[`docs/ROADMAP.md`](docs/ROADMAP.md) for deliberately deferred features.

## Screenshots

Screenshot placeholders (dark dashboard, server details, integrated terminal,
SFTP browser and launcher). Capture after completing the macOS manual test
checklist.

## Current limitations

- No signing/notarization, Intel build verification or automatic updates.
- OpenSSH host certificates are not fully validated as certificates (see
  roadmap); verify their underlying public key by fingerprint.
- UI-saved YAML loses comments; edit the file by hand if comment preservation
  is important. The config is kept in memory on a validation failure.
- Linked `~/.ssh/config` imports support common directives, not all OpenSSH
  `Match` and glob `Include` semantics.
- The mock secret store used on Linux is **memory-only** and must not be used
  for production secrets. Native features are macOS-specific.
- Certificate expiry requires `/usr/bin/openssl` on macOS (Linux: `openssl`
  on `PATH`). If unavailable, HTTP status checking still works but certificate
  days remain `n/a`.
- URL query parameters are currently not supported for HTTP checks or link tiles
  (to avoid persisting tokens in the configuration).
- WireGuard uses `wg-quick` and an already-configured tunnel; it does not
  provision a VPN or edit WireGuard configurations.

**License:** `LICENSE` is a placeholder. The owner must select a real license
before public distribution.
