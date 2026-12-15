## Summary

<!-- Describe what changed and why. -->

## Related Issue

<!-- Fixes # -->

## Checklist

- [ ] `npm run lint`, `npm run format:check`, `npm run typecheck`, `npm test`, and `npm run build` pass
- [ ] `cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` pass
- [ ] If Rust IPC types changed, regenerated bindings via `npm run gen:types` (without editing `src/types/generated/` manually)
- [ ] If macOS-native behavior changed, noted which items in `docs/MANUAL_TEST_MACOS.md` were tested
- [ ] Confirmed no secrets, private keys, real server configs, or local databases are included
