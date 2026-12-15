# ServerHub – Plan & Architecture

ServerHub is a local-only macOS desktop app (Tauri 2 + Rust + React/TS) that combines an SSH
client (integrated terminal, external terminal launch, SFTP), an agentless live dashboard for a
handful of Linux servers, and a quick launcher with link tiles.

## 1. Environment & deviations from the original brief

| Topic         | Brief                                | Decision                                                                                                                                                                                                                              | Reason                                                                                                                                                  |
| ------------- | ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dev machine   | Linux VM, macOS untestable           | Development happens **on macOS (Apple Silicon)**. macOS implementations are compiled and, where non-interactive, tested natively. The platform abstraction with mock implementations is kept so all logic stays testable on Linux/CI. | Actual environment. Interactive pieces (Keychain prompts, osascript admin dialog, tray, notifications, global shortcut) remain on the manual checklist. |
| YAML          | `serde_yaml` or maintained successor | **`serde-saphyr` 1.3**                                                                                                                                                                                                                | `serde_yaml` is deprecated; `serde-saphyr` is maintained, panic-free, no `unsafe`, serializer + deserializer.                                           |
| Keychain      | `keyring` crate                      | **`keyring-core` 1.0 + `apple-native-keyring-store` 1.0 (feature `keychain`)**                                                                                                                                                        | The `keyring` 4.x crate is an all-in-one wrapper over exactly these crates and pulls in Windows/Linux stores we do not need. Same project, same API.    |
| ssh config    | crate or own parser                  | **Own parser** (`ssh/ssh_config.rs`) with tests                                                                                                                                                                                       | Available crates resolve a single host; we need to enumerate all `Host` blocks and map a subset of keys.                                                |
| TS types      | `ts-rs` or `specta`                  | **`ts-rs` 12**                                                                                                                                                                                                                        | Stable release (specta 2 is still RC). Types are exported to `src/types/generated/` via `cargo test`.                                                   |
| Fuzzy search  | –                                    | Own small scorer in TS (`src/lib/fuzzy.ts`)                                                                                                                                                                                           | Tiny, tested, avoids a dependency.                                                                                                                      |
| Tauri version | Tauri 2 stable                       | **2.12.x** (Tauri 3 is alpha only)                                                                                                                                                                                                    | –                                                                                                                                                       |

All dependency versions are pinned exactly (`=x.y.z` in Cargo, exact in `package.json`) and were
at least 7 days old when added.

## 2. Architecture

```
src/                         React + TS frontend (Vite, Tailwind 4, Zustand)
  i18n/                      typed English/German string keys, t() helper
  lib/                       ipc wrappers, fuzzy search, formatting
  store/                     Zustand stores (config, status, metrics, terminals, ui)
  components/                UI building blocks (cards, sparkline, dialogs…)
  views/                     Dashboard, ServerDetail, Terminal, Sftp, Settings, AuditLog, Launcher
  types/generated/           ts-rs output (do not edit)
src-tauri/src/
  commands.rs                Tauri IPC commands (thin, map errors centrally)
  error.rs                   AppError (thiserror) + user-facing mapping
  state.rs                   AppState (config, pool, db, secrets, platform…)
  ssh/                       pool, auth (AuthMethod trait), host_keys (TOFU), pty, sftp, ssh_config import
  collectors/                Collector trait, combined script builder, parsers per collector
  checks/                    icmp, tcp, http (+TLS expiry)
  network_context/           context detection + address selection
  wireguard/                 up/down/status with privilege modes
  storage/                   config (YAML), sqlite (history, alerts), audit log
  secrets/                   SecretStore trait, keychain, memory mock, bitwarden CLI provider, device auth
  notify/                    alert rules, debounce, history
  monitor/                   poll scheduler, reachability aggregation, event emission
  platform/                  Platform trait: macOS impl + mock impl
  logging.rs                 tracing setup, rolling file, secret redaction
```

### Key design points

- **Platform abstraction**: `trait Platform` covers ICMP ping, default gateway + MAC, external
  terminal launch, privileged command execution, WireGuard interface detection. `MacPlatform`
  (cfg macOS) and `MockPlatform` (tests, Linux).
- **Secrets**: `trait SecretStore { get, set, delete, has }`. `KeychainStore` (service `ServerHub`,
  account = `<server_id>` / `<server_id>:passphrase`), `MemoryStore` (tests/Linux),
  `BitwardenStore` (CLI provider with native hidden-input unlock — see Section 6). Secrets are wrapped in `SecretString` (zeroize, redacted
  Debug/Display) and never cross the IPC boundary; the frontend only sees `has_secret`.
- **Auth**: `trait AuthMethod` with `Password`, `KeyFile { path, passphrase }`, and `Agent` (see Section 5).
- **Host keys**: own OpenSSH-format `known_hosts` in the app data dir; `~/.ssh/known_hosts`
  optionally used as a read-only trusted source (incl. hashed entries). Unknown key → connection
  is aborted with `HostKeyUnknown { fingerprint }`; the UI asks, then calls `trust_host_key` and
  retries. Mismatch → hard `HostKeyMismatch` error; only an explicit "remove stored key" unlocks.
  Host certificates never fall back to TOFU and require explicit host-scoped `@cert-authority`
  CA trust plus full principal, signature and validity verification (see Section 6).
- **Connection pool**: one persistent russh session per server, keepalive, reconnect with
  exponential backoff (2 s … 5 min). Metric polls, PTYs and SFTP all multiplex channels over it.
- **Metrics**: one combined script per poll in one exec channel with `@@SECTION:<name>@@`
  delimiters, every sub-command `2>/dev/null || true`. `trait Collector { id, script_fragment,
parse }`; delta-based metrics (CPU, network) keep previous counters in the monitor.
- **Events**: backend → frontend via Tauri events `metrics:update`, `status:update`, `alert`,
  `context:update`, `wireguard:update`, `terminal:data`, `sftp:progress`.
- **Storage**: SQLite (`rusqlite` bundled): `samples(server_id, ts, metric, value)` with retention
  pruning (hourly) and bucketed downsampling for ranges > 1 h; `audit_log` append-only (UPDATE is
  blocked by trigger; DELETE only via the explicit, confirmed "clear audit log" action which
  itself writes an `audit_cleared` entry); `alerts` notification history.
- **Config**: `config.yaml` in the Tauri app config dir, commented template on first creation,
  validated on load; on errors the last valid config stays active and the error is shown.
  UI saves re-serialize the file (comments are not preserved after the first UI save – documented).
- **Logging**: `tracing` + rolling daily file in the app log dir (7 files kept), with a
  redacting writer as a second line of defence.

### Decisions on platform details

- **Network change detection**: the default route (interface + gateway) is sampled every 10 s via
  `route -n get default`; a change triggers an immediate context re-evaluation, plus a full
  re-evaluation every 60 s. (SCDynamicStore callbacks would need Objective-C bindings.)
- **WireGuard status without root**: `wg show interfaces` needs root on macOS. Status is therefore
  determined unprivileged by checking whether a `utun*` interface carries the `Address` from the
  configured `.conf` (works for wg-quick and the WireGuard.app). In `sudoers` mode the configured
  `status_cmd` is used via `sudo -n` instead.
- **Reachability states**: `online` (ping+port+login ok), `degraded` (ping fails but SSH ok,
  port open but login fails, or host pings but SSH port is closed), `offline`, `requires VPN`.
  The "pings but port closed" case is classified as degraded (deviation: brief only lists two
  degraded cases) because the host is demonstrably up.
- **WireGuard dump secrets**: `wg show all dump` prints the interface private key; the parser
  skips interface lines and preshared keys, nothing raw is stored or logged.
- **macOS Local Network privacy**: LAN connections need the "Local Network" permission
  (`NSLocalNetworkUsageDescription` in `src-tauri/Info.plist`). Without it, connects fail with
  `No route to host`. Dev builds inherit the permission of the launching app (Terminal/IDE).
- **External terminals**: user/host/port/key path are validated against a strict allowlist before
  building the `ssh` command; nothing user-controlled reaches a shell unescaped; passwords are
  never passed.

## 3. Milestones

| #   | Milestone                                                                                                                                                     | Status                                                                                                       |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| 1   | Skeleton: Tauri + React/TS/Tailwind, config load/validate/save, example config, server list, settings, i18n, platform abstraction + mocks                     | ✅ done – app starts natively on macOS; Rust + Vitest tests green                                            |
| 2   | SSH core: pool, password/key/passphrase auth, Keychain store, host key TOFU/mismatch, ssh-config import + watcher, audit log, integration tests vs. test sshd | ✅ done – 8 integration tests vs. Docker sshd green; Keychain roundtrip verified natively                    |
| 3   | Monitoring: tiered reachability, collectors/parsers/capabilities, network context, SQLite history, dashboard cards + sparklines, detail view                  | ✅ done – collectors with fixture tests, end-to-end poll vs. test sshd with fake vcgencmd/docker/wg          |
| 4   | Terminal & SFTP: xterm.js tabs, external terminal launch, SFTP browser with confirmations                                                                     | done – PTY and SFTP roundtrip tested against local sshd; macOS terminal apps need manual testing             |
| 5   | Alerts, HTTP checks, WireGuard control                                                                                                                        | done – local HTTP and alert-rule tests, mock WireGuard commands; interactive macOS test pending              |
| 6   | Tray & launcher, link tiles                                                                                                                                   | done – compiled natively, fuzzy search and keyboard tests; menu/shortcut manual test pending                 |
| 7   | Polish & release prep, README, docs                                                                                                                           | done – Apple Silicon `.app` and `.dmg` build, tests/lints green; signing and interactive macOS tests pending |

## 4. Quality gates

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`
- `npm run lint` (ESLint), `npm run format:check` (Prettier), `npm run typecheck` (`tsc --noEmit`), `npm test` (Vitest)
- Integration tests: `scripts/test-sshd.sh` (Docker) then `cargo test --test integration_ssh -- --ignored`

## 5. Follow-Up Work (2026-10-16)

- Reviewed the current implementation against this plan, the roadmap, the original brief
  and the manual macOS checklist. M1-M7 are implemented; release signing, license selection
  and owner-run interactive macOS checks remain open.
- Closed the unsafe host-certificate fallback: the SSH handler rejects certificates before
  reading trusted keys, does not expose an accept/trust action, and returns an actionable error.
  A regression test covers unknown and already-trusted embedded keys.
- Added German frontend/launcher localization with a complete, typed dictionary and matching
  interpolation parameters. `settings.language` accepts `en` or `de`, defaults to English for
  older configs and survives YAML roundtrips. Saving/importing config updates the main window
  and the launcher without remounting terminal sessions.
- Native Rust-owned menu-bar text and notification templates now follow the selected
  language. Raw backend and third-party diagnostics may remain English.
  No signing identity or license was chosen, and no real servers or production tunnels were used.
- Authentication rejection and interruption now block forced as well as background
  reconnects until credentials/configuration are explicitly updated. Transport failures
  before authentication retain exponential backoff; missing secrets can still be loaded
  from Keychain on a user-initiated connection.
- Added SFTP-to-Finder dragging for individual files with native `NSFilePromiseProvider`.
  Only the drop starts a download, using the existing no-overwrite SFTP downloader,
  transfer progress/cancellation and audit log. Native Finder interaction is on the
  manual checklist; recursive folder downloads are not implemented.
- Added `auth: agent` with optional public `.pub` identity selection. Only one
  unambiguous plain key is offered; private material stays in the system agent.
  Ed25519/ECDSA/RSA signing is tested with a disposable agent against local sshd.
  Hardware-provider prompts still require manual verification.
- Native tray and notification templates use a shared typed English/German text
  layer. Config updates rebuild the tray immediately; alert state keys remain stable.
- Added optional `system` and `updates` collectors. System reads Linux `/proc`;
  updates reads the existing update-notifier report and its timestamp, never APT
  commands. Missing data is not represented as a healthy zero-update result.

## 6. Final Feature Follow-Ups (2026-10-17)

- Added recursive SFTP downloads, multi-selection folder exports and native folder
  promises. Bounded preflight rejects symlinks/special files; cancellation/error
  cleans only the newly created local directory. Existing destinations stay intact.
- Enabled host certificates only through explicit host-scoped CA trust, full signature
  and validity validation, Host certificate type and exact principal matching.
  Revoked keys and unsupported critical options block access without TOFU fallback.
- Replaced the Bitwarden stub with an optional CLI provider and native hidden-input
  unlock. Session/master-password values stay outside config/IPC/log arguments;
  write bodies use stdin. Duplicate items fail closed; existing metadata is preserved.
- Added optional macOS owner authentication for credential storage, via Touch ID or
  password fallback. It gates Keychain and Bitwarden operations and cached reads,
  with explicit session locking. It does not terminate existing SSH connections.
- Added manual opt-in shared-folder/iCloud configuration synchronization with baseline
  comparison, import preview and conflict detection. Provider/security choices stay
  local. Cloud/account operations are owner-managed; there is no background upload.
- Added a local Raycast Script Command and native cold/warm `--launcher` routing.
  Interactive OS/provider checks, stable signing and license selection remain release
  gates rather than being marked done by mocked UI tests.

## 7. WireGuard Biometric Authentication (2026-10-19)

- Added an explicit `touch_id` privilege mode for user-initiated WireGuard actions.
  It runs fresh sudo authentication in the macOS `script` PTY with stdin closed,
  a Homebrew-first command environment and no AppleScript/password storage.
- Checks existing PAM Touch ID configuration and biometric availability; the app
  never installs PAM modules or changes sudoers. Status checks remain unprivileged.
- Tests exercise argument preservation, PTY availability, exit-status forwarding,
  EOF instead of password entry and prompt-free status polling without invoking
  privileged commands. Actual sudo/PAM Touch ID approval remains owner-run.
