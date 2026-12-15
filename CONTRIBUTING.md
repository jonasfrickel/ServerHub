# Contributing to ServerHub

Thanks for your interest in contributing to ServerHub!

## Prerequisites

- **macOS 12+** (Apple Silicon; Intel/universal builds are not verified)
- **Xcode Command Line Tools:** `xcode-select --install`
- **Rust stable** (with `rustfmt` and `clippy`): `rustup component add rustfmt clippy`
- **Node.js 22+** and **npm 11+**
- **Docker Desktop** (optional, required only for SSH integration tests and the
  isolated local demo)

## Getting Started

1. Clone the repository and install frontend dependencies:

   ```sh
   git clone https://github.com/jonasfrickel/ServerHub.git
   cd ServerHub
   npm ci
   ```

2. Try the isolated local demo against a throw-away Docker `sshd` container (this
   profile rejects non-loopback targets and never touches the macOS Keychain):

   ```sh
   scripts/dev-local.sh
   ```

   Never target real production servers or commit real hostnames, IP addresses,
   keys, or credentials.

## Quality Gates

Before opening a pull request, make sure all checks pass:

```sh
# Rust backend
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test

# Frontend
cd ..
npm run lint
npm run format:check
npm run typecheck
npm test
npm run build
```

When Docker is available, also run the SSH integration suite:

```sh
scripts/test-sshd.sh test
scripts/test-sshd.sh down
```

## Generated IPC Types

TypeScript bindings in `src/types/generated/` are exported from Rust via
`ts-rs`. **Never edit files in `src/types/generated/` by hand.** After
modifying Rust IPC structs or enums, regenerate and format them with:

```sh
npm run gen:types
```

## Dependency Policy

All npm (`.npmrc` `save-exact=true`) and Cargo (`=x.y.z` in
`src-tauri/Cargo.toml`) dependencies are strictly pinned. Keep additions
minimal, well-maintained, and license-compatible with the [MIT License](LICENSE).

## Pull Requests

1. Branch from `main` using a descriptive branch name.
2. Add or update unit/integration tests for any new or changed behavior.
3. Keep changes focused and ensure `git status` contains no local runtime
   configs, keys, logs, or databases.
4. For security-sensitive issues, follow [SECURITY.md](SECURITY.md) instead of
   opening a public issue or PR.
