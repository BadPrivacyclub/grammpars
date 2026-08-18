# Contributing

Use only synthetic authorization keys and temporary directories in tests. Run
the local quality gates before submitting a change:

```console
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo test --test stress_test -- --ignored
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
cargo package --allow-dirty
```

Compatibility changes should include a round-trip test and a malformed-input
test. Do not add fixtures copied from a real Telegram account.

## Release checklist

1. Replace placeholder repository links and add `repository`/`homepage` fields
   to `Cargo.toml` once the canonical public repository exists.
2. Review dependency licenses and run the full quality-gate list above.
3. Verify CI on Linux, macOS, Windows, stable Rust, and Rust 1.74.
4. Inspect `cargo package --list`; it must contain no credentials, generated
   sessions, caches, debug utilities, or local scripts.
5. Run `cargo publish --dry-run` and test the packed crate from a clean project.
6. Update this changelog and the version, commit, tag `vX.Y.Z`, then run
   `cargo publish` from that exact commit.
