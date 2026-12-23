# Contributing

Before opening a pull request, run what CI runs:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
```

Changes to `src/heap.rs` should also pass Miri; the command is in the README.

- Every `unsafe` block needs a `SAFETY` comment saying why it is sound.
- Bug fixes need a test that fails without the fix.
- Changes to speed or layout need `cargo bench` output from before and after.

To release, update the version and `CHANGELOG.md`, then push a `vX.Y.Z` tag.
