# ServerHub Roadmap

Features deliberately not implemented in the first release:

- **Hardware-backed SSH keys**: add an `AgentAuth` implementation of `ssh::auth::AuthMethod` using the system ssh-agent. This enables YubiKey and Secure Enclave keys without exporting private material.
- **Bitwarden / Vaultwarden CLI secrets**: the `BitwardenStore` interface stub is in place. Obtain `BW_SESSION` through a native unlock prompt and keep the session token in memory only; never put it in config, logs or command-line arguments.
- **German localization**: the string-key layer is ready in `src/i18n/`; add a `de.ts` with every key from `en.ts` and a language selector.
- **More collectors**: uptime, load average, apt security updates. Extend the `Collector` trait (script fragment + parser + fixture tests).
- **Touch ID unlock** for credential access, requiring a signed app with the right entitlements.
- **Raycast integration** through a local extension, without a cloud service.
- **iCloud config sync** (explicit opt-in, config only, never secrets or metric history).
- **Host certificates**: presently the underlying public key is verified by TOFU; certificate authorities and principals are not validated as OpenSSH host certificates. Either reject certificates or add proper CA/principal verification before claiming certificate support.

Contributions need tests, dependency vetting, code review and a pull request; the repository currently has no final open-source license.
