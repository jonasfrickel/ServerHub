# ServerHub

Local-first macOS SSH client and homelab dashboard. ServerHub combines SSH
terminal tabs, SFTP file browsing, agentless Linux monitoring, notification
rules, a menu-bar status icon and a keyboard launcher. **No cloud backend,
telemetry or account is required.**

> **Preview release (`v0.1.0`, MIT License):** macOS Apple Silicon preview build.
> Prebuilt DMGs are currently **unsigned and not notarized** — see the
> [Install](#install-macos-apple-silicon) section for Gatekeeper instructions,
> and [docs/MANUAL_TEST_MACOS.md](docs/MANUAL_TEST_MACOS.md) for the native
> macOS acceptance checklist. Use `scripts/dev-local.sh` with the included
> Docker test server to try ServerHub safely before adding real hosts.

## Features

- Unlimited servers with ordered LAN / WireGuard / public addresses, network
  context and optional import/sync from `~/.ssh/config` (read-only).
- One persistent SSH connection per server, password, OpenSSH private key or SSH-agent
  authentication (ed25519, ECDSA, RSA), passphrase prompt and optional Keychain
  storage. TOFU fingerprint verification; changed keys are blocked.
- Multiple integrated `xterm.js` PTY tabs; launch Terminal.app, iTerm2 or
  Ghostty; SFTP upload/download/rename/delete with progress, cancel and
  confirmation for overwrite/delete. Download multiple selected entries into one
  chosen folder. Drag individual remote files or directories into Finder
  using native macOS file promises; the download starts after the drop.
- Combined agentless SSH metrics: CPU, RAM/swap, temperature, disks, network,
  Raspberry Pi throttling, Docker, WireGuard peers, uptime and load average.
  Optional cached APT security-update counts with report timestamps. Capability hints,
  three-tier reachability, uPlot charts and seven-day configurable SQLite
  retention (default 24 h).
- HTTP(S) checks with expected status codes, latency, optional self-signed
  TLS and certificate-expiry warnings. Offline, recovery and threshold
  notifications with debounce; notification history.
- WireGuard control via administrator prompt (`osascript`) or restricted
  sudoers rule, status in the sidebar and menu bar; Spotlight-like launcher
  (default `Alt+Space`), link tiles and audit log with CSV export.
- English and German frontend, launcher, native tray menu and notification templates, selected in Settings and saved
  as `settings.language: en | de`. English remains the default for existing configs.
- Optional Bitwarden/Vaultwarden CLI credential storage, native master-password
  prompt, and optional Touch ID/macOS-owner authentication before credential access.
- Manual opt-in configuration synchronization through an iCloud Drive/shared
  folder, with import review and conflict detection. No secrets or history are synced.
- Local Raycast Script Command opens the existing native launcher.
- Left-clicking the menu-bar icon opens a custom ServerHub popover rather than a
  standard macOS menu: a branded header, Server/Links/Actions tabs, metric-bearing
  server rows and a persistent VPN control. Right-click retains the native menu
  with server submenus for dashboard, SSH, SFTP, external terminal and refresh.
  The launcher has a persistent live VPN control, result filters and direct server
  action icons. VPN disconnect still requires the normal confirmation; concurrent
  duplicate VPN requests are ignored. An ICMP-blocked but SSH-reachable server is
  explained as such instead of hiding the warning or treating it as offline.
- Web links open in the macOS default browser using explicitly scoped HTTP/HTTPS
  opener permissions, including the custom tray window. Failed openings show an
  error instead of silently failing. File/program URL schemes remain disabled.

## Install (macOS Apple Silicon)

1. Download `ServerHub_<version>_aarch64.dmg` and `SHA256SUMS.txt` from the
   [GitHub Releases](https://github.com/jonasfrickel/ServerHub/releases) page.
2. Verify the download checksum in Terminal before opening:

   ```sh
   shasum -a 256 -c SHA256SUMS.txt
   ```

3. Open the `.dmg` and drag **ServerHub.app** into `/Applications`.
4. Because preview builds are currently **unsigned and not notarized**, macOS
   Gatekeeper will ask you to confirm before the first launch:
   - Try opening ServerHub once, then open **System Settings → Privacy &
     Security** and click **Open Anyway**, **or**
   - After verifying the `SHA256SUMS.txt` checksum above, remove the quarantine
     attribute:

     ```sh
     xattr -dr com.apple.quarantine /Applications/ServerHub.app
     ```

   Do not disable Gatekeeper globally. Unsigned updates will also prompt macOS
   to re-confirm Keychain and Local Network permissions until signed releases
   are available.

## Requirements

- macOS 12+ (Apple Silicon; Intel/universal builds are not verified).
- Xcode Command Line Tools: `xcode-select --install` (or full Xcode).
- Rust stable (tested with 1.99.0): [rustup.rs](https://rustup.rs/);
  install `rustfmt` and `clippy` via `rustup component add rustfmt clippy`.
- Node.js **22+** (tested with 24.20.0) and npm **11+**.
- Docker Desktop, only for integration tests.

## Build on macOS

```sh
git clone https://github.com/jonasfrickel/ServerHub.git
cd ServerHub
npm ci
npm run tauri dev
# In a second step, make the release build:
npm run tauri build
```

The unsigned `.app` is at
`src-tauri/target/release/bundle/macos/ServerHub.app`; the `.dmg` is at
`src-tauri/target/release/bundle/dmg/`. For a build you personally produced and
trust, confirm via **System Settings → Privacy & Security → Open Anyway** or
remove the quarantine attribute:

```sh
xattr -dr com.apple.quarantine "src-tauri/target/release/bundle/macos/ServerHub.app"
```

Do not disable Gatekeeper globally. For distribution, sign and notarize the
app under your own Apple Developer identity first.

### Releases

GitHub Actions (`.github/workflows/release-macos.yml`) builds Apple Silicon
releases automatically when a matching `v*` tag is pushed (or started manually
via **Actions → macOS release → Run workflow**). Keep the version identical in
`package.json`, `src-tauri/Cargo.toml`, and `src-tauri/tauri.conf.json`, then
push the tag:

```sh
git tag v0.1.0
git push origin v0.1.0
```

The workflow runs frontend and Rust checks, builds the Apple Silicon `.app` and
`.dmg` on `macos-14`, generates `SHA256SUMS.txt`, and publishes both
`ServerHub_<version>_aarch64.dmg` and `SHA256SUMS.txt` to the GitHub Release.
Builds are currently unsigned and not notarized; Apple Developer signing and
notarization remain planned for future non-preview releases.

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

### Optional Vault and Device Authentication

Install the [Bitwarden CLI](https://bitwarden.com/help/cli/) and log in separately
with `bw login`. For Vaultwarden or a regional Bitwarden server, configure the CLI
server before logging in. ServerHub does not change the CLI account/server and does
not collect login credentials or two-factor codes. Select Bitwarden in Settings,
choose the actual absolute `bw` executable path and save, then unlock using the
native macOS hidden-input dialog. The app manages login items in the `ServerHub`
folder, named by server ID or `ID:passphrase`. Existing item metadata is preserved
when updating a password; ambiguous duplicate accounts are rejected.

The master password and `BW_SESSION` token never cross frontend IPC or appear in
command arguments/config/logs. Child processes receive secrets only through their
private environment or standard input. CLI output is bounded and operations time
out after 30 seconds. Only the app's in-memory token is discarded by Lock Bitwarden;
this does not log out or invalidate independent CLI sessions in other applications.
An actual Bitwarden/Vaultwarden account still needs owner-run verification.

The optional device-authentication checkbox adds an app-session gate before reading,
checking, writing or deleting saved credentials. macOS can use Touch ID or its owner
password fallback; absence, cancellation or timeout denies access. Lock credentials
clears credential caches and requires a fresh system approval. Existing SSH/terminal
connections remain open. This app-level gate does not replace macOS Keychain access
controls or stable release signing, and an unlocked gate stays open until explicitly
locked, the relevant settings change or the app exits.

### Configuration Synchronization and Raycast

Synchronization is off by default. In Settings explicitly choose an existing folder
inside iCloud Drive or another user-managed shared location, save, then select
Synchronize now. Only configuration YAML is exported, never credentials, private
keys, SQLite/history or the session token. Credential-provider/device-authentication
settings and the local sync folder remain local and are preserved on import.
Server hostnames and paths are still configuration data: review them before sharing.
Changed shared configuration opens the normal import preview; conflicting changes
are not automatically overwritten. The file-based hash check is best-effort, not a
distributed merge service; review any conflict copies created by the cloud provider.
There is no background upload and no iCloud API/account management in ServerHub.

For Raycast, add the existing `integrations/raycast` directory to Script Commands.
The command opens ServerHub with `--launcher`, including when it is already running.
It expects a stable installation in Applications unless `SERVERHUB_APP_PATH` is set.
The script does not read configuration, credentials or server details itself.

### Host Certificates and Folder Downloads

Host certificates require an explicit `@cert-authority` entry in the app's known
hosts or the optional system known-hosts source. The CA host pattern (including
nondefault port), certificate Host type, exact host principal, signature and validity
must all pass. Unknown critical options and revoked CA/host keys are rejected.
There is no TOFU shortcut for certificates. CA scopes support plain/glob/negated
host patterns; hashed CA patterns are not accepted. Revoked matching key material
is conservatively rejected regardless of its recorded host scope. Ordinary hashed
plain host-key lookup remains supported.

Folder downloads preserve nested and empty directories, report aggregate progress
and remove the newly created destination on cancellation/error. An existing local
destination is never merged into or overwritten. Traversal is limited to 10,000
entries and 64 levels; symlinks/special files inside folders are rejected before the
local directory is created. Finder dragging exports one file or directory per drag;
use selection checkboxes and Download for a multi-entry export.

For SSH-agent authentication, select **SSH agent** in the server editor and load
your identity in your system agent with `ssh-add`. ServerHub reads `SSH_AUTH_SOCK`
and delegates signing; it never exports or stores the agent's private key. With
multiple plain keys loaded, select the matching public `.pub` file in the editor.
Only that identity is attempted, with no password fallback. Agent key certificates
are not selected as plain keys. Signing has a 60-second timeout for external
hardware confirmation; PIN/Touch ID handling belongs to your agent provider.
Hardware-backed keys require a compatible agent and still need manual testing.

New servers enable the lightweight `system` collector for Linux uptime and
1/5/15-minute load averages. Existing explicit collector lists stay unchanged.
The optional `updates` collector only reads
`/var/lib/update-notifier/updates-available` and its modification time. This cache
is commonly provided by `update-notifier` on Ubuntu/Debian; missing, unreadable or
unrecognized reports show no data, not zero updates. ServerHub never runs APT,
refreshes package indexes or installs packages. The displayed report can be stale;
use its timestamp rather than treating it as a live security audit.

Rejected or interrupted SSH authentication pauses further attempts, including
manual refresh, terminal and SFTP actions. Re-enter the SSH secret with the key
button or save the server settings to explicitly allow another attempt. Ordinary
connection failures still use exponential reconnect backoff.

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
`wg-quick` requires Bash 4 or newer; the Bash 3 shipped with macOS is too old.
Install Homebrew Bash with `brew install bash`. In `osascript` mode ServerHub
sets a fixed PATH with `/opt/homebrew/bin` and `/usr/local/bin` before the
system directories, so `wg-quick` finds Homebrew Bash and its helper tools.
This does not change your shell settings or rewrite the configured commands.

For biometric confirmation choose **Touch ID (sudo/PAM)** (`privilege_mode:
touch_id`). This uses the existing macOS sudo PAM policy in a private pseudo-terminal,
not AppleScript. The app checks that `pam_tid.so` is enabled and biometrics are
available, ignores cached sudo authentication and provides no password input.
Cancel/unavailable authentication fails rather than storing a password or switching
to AppleScript. The separate credential-storage Touch ID switch is not required.
Status polling never enters this interactive mode. Configure Touch ID for sudo
yourself if needed; ServerHub does not edit PAM/sudoers, grant administrator rights
or automatically test against your running tunnel. Existing `NOPASSWD` rules can
still bypass authentication according to macOS policy.

The `sudoers` mode uses `sudo -n` and requires an administrator-installed,
**exactly scoped** sudoers rule. Replace the path and user in the example
below, then validate via `visudo`:

```text
# /etc/sudoers.d/serverhub (example only; never grant blanket NOPASSWD)
your_local_user ALL=(root) NOPASSWD: /opt/homebrew/bin/wg-quick up /Users/your_local_user/wireguard/home.conf
your_local_user ALL=(root) NOPASSWD: /opt/homebrew/bin/wg-quick down /Users/your_local_user/wireguard/home.conf
your_local_user ALL=(root) NOPASSWD: /opt/homebrew/bin/wg show interfaces
```

Only use such rules with protected executables, configuration files and parent
directories. A user-writable WireGuard config can execute hooks such as `PostUp`
as root, and Homebrew executables are commonly user-writable. A fixed path alone
is not sufficient protection; prefer authenticated sudo/PAM when these paths
are not managed and protected by an administrator.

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

Screenshots (dark dashboard, server details, integrated terminal, SFTP browser,
and launcher) will be added after completing the macOS manual acceptance
checklist. In the meantime, you can explore the full UI safely using the
isolated Docker demo via `scripts/dev-local.sh`.

## Current limitations

- No signing/notarization, Intel build verification or automatic updates.
- Host certificates require explicit host-CA trust and the checks documented above;
  unsupported critical options or hashed CA scopes fail closed.
- Native menu-bar text and notification templates follow the saved English/German
  language. Raw backend, external-command and HTTP diagnostic messages may remain
  English. Historical notifications retain their original language.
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

## Security and Contributing

- Security policy & private vulnerability reporting: see [SECURITY.md](SECURITY.md).
- Development workflow & pull request guidelines: see [CONTRIBUTING.md](CONTRIBUTING.md).
- Release history: see [CHANGELOG.md](CHANGELOG.md).

## License

MIT — see [LICENSE](LICENSE).
