# Fuzz targets

This directory contains `cargo-fuzz` harnesses for the untrusted parsing
boundaries:

- `protocol`: WebSocket start JSON and control-frame parsing
- `auth`: credential, Basic authorization, and base-path parsing
- `cli`: Clap argument parsing for the compatibility CLI

With `cargo-fuzz` and a nightly toolchain installed:

```text
cargo +nightly fuzz run protocol
cargo +nightly fuzz run auth
cargo +nightly fuzz run cli
```

The stable-toolchain compile gate used by this milestone is:

```text
cargo check --manifest-path fuzz/Cargo.toml --bins
```

The scheduled `runtime-fuzz` workflow runs on `main` every Monday and can be
started manually:

```text
gh workflow run runtime-fuzz.yml --repo WODE25500/ttyd-rs --ref main
gh run list --repo WODE25500/ttyd-rs --workflow runtime-fuzz.yml
```

It pins Rust nightly `2026-12-29` and `cargo-fuzz 0.13.2`, then runs each of
the three targets for exactly 20 seconds with a 5-second per-input timeout.
Corpus and crash artifacts are retained for 14 days. The workflow is
schedule/manual only and never publishes packages or releases.

Compile-checking a fuzz target is not the same as running libFuzzer. A single
20-second pass is a regression smoke check rather than a comprehensive fuzzing
campaign.
