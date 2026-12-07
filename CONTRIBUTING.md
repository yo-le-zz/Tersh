# Contributing

1. `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` must pass.
2. Keep security-relevant logic in `tersh-core` with unit tests.
3. Versions are sequential (`1.0.9` -> `1.0.10`). Update `Cargo.toml`, `CHANGELOG.md` and `RELEASE_NOTES.md` together.
4. Do not show a metric or feature that is not backed by real data.
