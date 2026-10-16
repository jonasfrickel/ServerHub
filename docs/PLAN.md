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
  i18n/                      string keys (en), t() helper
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
  secrets/                   SecretStore trait, keychain, memory mock, bitwarden stub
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
  `BitwardenStore` (stub, ROADMAP). Secrets are wrapped in `SecretString` (zeroize, redacted
  Debug/Display) and never cross the IPC boundary; the frontend only sees `has_secret`.
- **Auth**: `trait AuthMethod` with `Password`, `KeyFile { path, passphrase }`; an `Agent`
  variant is prepared (ROADMAP).
- **Host keys**: own OpenSSH-format `known_hosts` in the app data dir; `~/.ssh/known_hosts`
  optionally used as a read-only trusted source (incl. hashed entries). Unknown key → connection
  is aborted with `HostKeyUnknown { fingerprint }`; the UI asks, then calls `trust_host_key` and
  retries. Mismatch → hard `HostKeyMismatch` error; only an explicit "remove stored key" unlocks.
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
