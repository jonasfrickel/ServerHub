# Security Policy

## Supported Versions

ServerHub is currently in initial public preview (`0.1.x`). Security fixes are
applied to the latest `0.1.x` release on `main`.

| Version | Supported |
| ------- | --------- |
| 0.1.x   | Yes       |

## Reporting a Vulnerability

**Do not open a public GitHub issue for security vulnerabilities.**

Instead, report vulnerabilities privately through GitHub Security Advisories:

- <https://github.com/jonasfrickel/ServerHub/security/advisories/new>

Please include:

- A clear description of the issue and potential impact
- Steps to reproduce or a minimal proof of concept
- Affected ServerHub version, macOS version, and architecture

**Never include real passwords, key passphrases, Bitwarden session tokens,
private SSH keys, unredacted `config.yaml` files, or production host credentials
in any report or log attachment.**

## Security Architecture Notes

- **Local-first design:** ServerHub has no cloud backend, account system, or
  telemetry.
- **Host key verification:** Uses TOFU for plain SSH host keys and blocks
  connections on host key mismatches until explicitly removed. Host
  certificates never fall back to TOFU and require an explicit host-scoped
  `@cert-authority` entry plus full principal, signature, and validity checks.
- **Credential handling:** Secrets are stored in the macOS Keychain, an optional
  Bitwarden/Vaultwarden CLI vault, or in memory for the current session only,
  and are never written to `config.yaml`, SQLite, or logs. An optional macOS
  owner authentication gate (Touch ID / password fallback) can guard credential
  operations.
- **Isolated testing:** Use `scripts/dev-local.sh` for local UI demos; that
  profile enforces loopback-only targets and in-memory-only credentials.
- **Preview builds:** `v0.1.0` DMGs are currently unsigned and not notarized.
  Always verify `SHA256SUMS.txt` before opening a downloaded DMG.
