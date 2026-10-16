# Manual macOS test checklist

The Rust core and React frontend compile and run on an Apple Silicon Mac, and automated
tests use a local Docker sshd. The following features need an interactive manual check
before release. **Never use real credentials in logs or bug reports.**

## Permissions and packaging

- [ ] Run `npm run tauri build`; open `src-tauri/target/release/bundle/macos/ServerHub.app` (unsigned: right-click → Open). Check the menu-bar icon appears and the main window opens.
- [ ] On the first LAN connection, grant **Local Network** permission to ServerHub. In development, grant permission to the launching app (Terminal/Devin); verify from Terminal.app independently. A previously observed Raspberry Pi on the LAN could be resolved by ARP but neither pinged nor contacted on port 22 from the development process; this remains **unverified**, not a confirmed macOS privacy bug.
- [ ] Close the main window: it must hide, continue monitoring and stay in the menu bar; select “Open ServerHub” to restore it; “Quit” must terminate it.
- [ ] Check menu-bar icon colors for all-OK, degraded, offline and unknown states, status menu values, VPN toggle and SSH actions.
- [ ] Give Notification permission when macOS asks. Check offline after two polls, recovery, debounce, thresholds and notification history.
- [ ] `Alt+Space` opens/closes the floating launcher. Check shortcut conflict message, changing the shortcut in settings, focus, arrow keys, Enter, ⌘Enter and Esc. Also try ⌘K in the main window.
- [ ] Open the Settings view using ⌘,; new terminal tab with ⌘T; close a terminal tab with ⌘W.

## SSH and secrets

- [ ] Enter a test password and a test key passphrase; choose “Remember” and verify items are in the **ServerHub** macOS Keychain service. Restart the app, reconnect and confirm no secret reappears in UI/config/SQLite/logs. Cancel a Keychain access prompt and confirm safe error handling.
- [ ] Verify the first-connection fingerprint against the server by an independent channel. Decline TOFU: connection must stay blocked. Accept: connection succeeds. Replace the server host key: it must **hard block** until the stored key is explicitly removed and the new fingerprint reconfirmed.
- [ ] Import from a harmless test `~/.ssh/config` host. Edit HostName/User/Port/IdentityFile there and verify linked fields update without the file being written by ServerHub.
- [ ] Open multiple integrated PTY tabs, type and paste, resize window, disconnect/reconnect. Test copy/paste and web links. Open Terminal.app, iTerm2 and Ghostty (if installed); test custom port and `-i` path. For password auth the external terminal must ask for the password rather than receiving it on its command line.
- [ ] SFTP: browse folders, sort, upload by picker and Finder drag/drop, download, rename, mkdir. Delete and overwrite must each require confirmation. Cancel a transfer and verify an existing destination file is unchanged.

## Network and WireGuard

- [ ] Verify `/sbin/ping` latency and TCP/SSH tier indicators independently for a local test host, including ICMP-blocked hosts.
- [ ] Detect the current gateway MAC in settings, save it and switch Wi-Fi networks; check Home / Away contexts. Test LAN probe and 60-second re-evaluation. Check VPN tunnel address on `utun*` and LAN-over-full-tunnel routing.
- [ ] Verify `wg-quick` path and `.conf` without committing the config. “Start WireGuard” should show the **osascript administrator prompt**; “Stop” must show the in-app confirmation first. Never test against an active production tunnel without a rollback plan.
- [ ] For sudoers mode, use a rule **restricted to the exact `wg-quick up/down` and `wg show interfaces` commands**. Check `sudo -n` returns an error cleanly if no matching rule exists.
- [ ] Test a self-signed HTTPS endpoint with “ignore TLS errors” enabled and disabled, certificate expiry warning, address-aware LAN/public URLs and no redirects for HTTP checks.
- [ ] Verify on an Intel Mac if available; no Intel or universal build is claimed as tested.

Only connect to the **local Docker test container** during automated tests. Real-server connectivity is an owner-run manual check.
