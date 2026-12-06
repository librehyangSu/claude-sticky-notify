# claude-sticky-notify

A zero-dependency Rust binary, run by Claude Code hooks, that shows an always-on-top banner
(one row per session) until it is checked. Native on Windows, macOS and Linux.

## Commands

```sh
cargo test
cargo clippy --release --all-targets -- -D warnings   # also --target aarch64-apple-darwin / x86_64-unknown-linux-gnu
cargo run --release -- install                        # set CLAUDE_CONFIG_DIR to a temp dir to spare ~/.claude
```

## Rules

- No dependencies: OS APIs go through FFI. MSRV is `rust-version` in Cargo.toml.
- English for code, comments, commits, issues and PRs. README.ko.md mirrors README.md.
- No personal data or local-only scripts in the repo.
- The banner never takes focus; hooks must return at once.

See [docs/architecture.md](docs/architecture.md), [docs/testing.md](docs/testing.md)
and [docs/releasing.md](docs/releasing.md).
