# ServerHub Roadmap

Remaining release and integration verification:

- **Hardware-backed SSH verification**: SSH-agent signing is implemented and tested with isolated software identities. Verify supported YubiKey/Secure Enclave providers and their PIN/touch prompts manually before claiming hardware support.
- **Native acceptance**: verify real Bitwarden/Vaultwarden, Touch ID/macOS-password dialogs, Finder folder promises, Raycast cold/warm launches and iCloud propagation using the manual checklist. Automated tests deliberately do not use live accounts or real servers.
- **First hosted DMG release**: publish a `vX.Y.Z` tag after committing the release workflow and matching versions in npm, Cargo and Tauri; verify the GitHub Release asset (`ServerHub_<version>_aarch64.dmg` + `SHA256SUMS.txt`) and installation flow.
- **Release identity and signing**: Apple Developer ID signing/notarization and Intel/universal build verification remain open for future non-preview releases. ServerHub is released under the [MIT License](../LICENSE).
- **Optional future extensions**: automatic configuration merging, hashed CA scopes and following symlinks during recursive downloads are deliberately not enabled.

## Completed Follow-Ups

- **German frontend and launcher**: complete typed `de.ts`, language selector, persisted `settings.language`, live updates across both windows, and translation-key/placeholder parity tests. Existing configs default to English.
- **Host-certificate safety**: certificates no longer fall back to TOFU of the embedded key. Rejection happens before trust lookup, with an actionable error and no pending key to accept.
- **SSH retry safety**: rejected and interrupted authentication block automatic and forced reconnects until credentials/configuration are updated. Pre-authentication transport errors keep exponential backoff.
- **SFTP-to-Finder file dragging**: native file promises start the existing SFTP downloader after the drop, with progress, cancellation, audit logging and no overwriting. Native Finder interaction still needs the manual macOS check.
- **SSH-agent authentication**: `auth: agent`, optional public-key identity selection, one unambiguous key per attempt, no private-key export or Keychain lookup, and 60 seconds for external signing confirmation. Isolated local-agent tests cover Ed25519, ECDSA and RSA.
- **Native language selection**: typed English/German tray and notification text, localized network/tunnel labels, and immediate tray rebuilding on configuration changes. Existing alert rules/debounce stay unchanged.
- **System and update collectors**: Linux uptime/load averages, optional cached APT report counts and timestamps, opt-in controls and detail-view summaries. Malformed/unavailable data stays unknown. No APT commands, package changes or elevated privileges are used.
- **Recursive SFTP exports**: directories, empty/nested folders, aggregate progress, cancellation cleanup and multi-selection exports. Finder promises advertise the folder type. Symlinks/special files and oversized/deep trees fail closed; local targets are never overwritten.
- **Host certificates**: explicit host-scoped CA trust, exact principal, signature, Host type and validity verification; revocation/unknown critical options block access. Positive and negative certificate tests retain the no-TOFU guarantee.
- **Bitwarden/Vaultwarden**: optional configured CLI provider, native hidden-input unlock, memory-only session, exact account/folder matching, metadata-preserving updates and bounded noninteractive subprocesses. Unit tests use an isolated fake CLI, not live vaults.
- **Device authentication**: opt-in LocalAuthentication owner approval (Touch ID or macOS password), shared guard for credential reads/writes/deletes, explicit lock and cache clearing; outdated approvals cannot undo a newer lock.
- **Manual iCloud/shared-folder sync**: explicit folder/save/sync steps, local baseline, review/conflict outcomes, local-only credential-provider/security settings and no background uploads. Tests use temporary local folders.
- **Raycast**: local Script Command with an exact native `--launcher` flag, cold/warm launch handling and no credential/cloud access in the script.
- **Structured diagnostics**: stable frontend error kinds follow the selected language in cards/dialogs; raw technical diagnostics remain available as safe fallbacks.
- **GitHub DMG release automation**: pushing a matching `v*` tag runs CI checks, builds the Apple Silicon app and DMG on `macos-15`, generates `SHA256SUMS.txt`, and attaches both to a GitHub Release using the repository-scoped token. No signing secrets are configured.

Contributions need tests, dependency vetting, code review and a pull request under the [MIT License](../LICENSE). See [CONTRIBUTING.md](../CONTRIBUTING.md) and [SECURITY.md](../SECURITY.md).
