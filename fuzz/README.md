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

Compile-checking a fuzz target is not the same as running libFuzzer; runtime
fuzzing remains a separate release gate.
