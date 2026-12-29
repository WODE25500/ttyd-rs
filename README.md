# ttyd-rs prototype

A small, real, end-to-end Rust web terminal compatible with a deliberate
subset of [tsl0922/ttyd](https://github.com/tsl0922/ttyd). It runs a command in
a Unix PTY or Windows ConPTY, serves an embedded upstream ttyd/xterm.js page,
and streams terminal I/O over a `tty` WebSocket.

This is a **development prototype**, not a public-internet-ready product. It
speaks cleartext HTTP/WebSocket and has no TLS listener. Keep the default
loopback binding or put it behind a trusted TLS reverse proxy that you
operate. See [`docs/compatibility.md`](docs/compatibility.md) for the exact
compatibility and security report.

## What works

- Real PTY on Unix and real ConPTY on Windows through `portable-pty 0.9.0`
- Upstream command, argument, working-directory, inherited environment, and
  `TERM` propagation
- Terminal input/output, resize, pause/resume flow control, read-only mode,
  and success/failure close status
- Upstream route layout: `<base>/`, `<base>/token`, and `<base>/ws`
- Embedded ttyd/xterm.js frontend with MIT attribution
- HTTP Basic authentication on the page, token endpoint, and WebSocket
  upgrade; constant-time token comparison
- Loopback-only default, mandatory credentials for a non-loopback bind, and
  mandatory WebSocket same-origin and `tty` subprotocol checks
- Bounded WebSocket messages and strict validation of resize/control frames
- Windows smoke tests and cross-platform test commands below

## Build and test

The project was validated with Rust 1.101.0:

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

The regular test suite includes:

- CLI parsing and policy validation
- Basic authentication rejection and success
- upstream route and base-path behavior
- WebSocket authentication, origin, and subprotocol enforcement
- malformed and oversized WebSocket frame rejection
- real ConPTY/PTY input-output and resize round trips
- read-only input discard
- working-directory, argument, and inherited-environment forwarding
- non-zero process exit reporting
- a separate `ttyd-rs` binary process smoke test

## Run on Windows

Use Windows 10 version 1809 or later for ConPTY. From PowerShell in this
repository:

```powershell
cargo run --release -- `
  --port 9080 `
  --interface 127.0.0.1 `
  --credential alice:change-me `
  --writable `
  --cwd F:\CODEX\ttyd-rs-prototype `
  --base-path /terminal `
  powershell.exe -NoLogo
```

Open <http://127.0.0.1:9080/terminal/> and enter `alice` /
`change-me` in the browser's Basic authentication prompt. Omit `--writable`
for the upstream-compatible read-only default.

With a built binary:

```powershell
.\target\release\ttyd-rs.exe -p 8080 -i 127.0.0.1 -c alice:change-me -W powershell.exe
```

## Run on Unix

Use the shell or command you want as the final arguments:

```bash
cargo run --release -- \
  -p 8080 \
  -i 127.0.0.1 \
  -c alice:change-me \
  -W \
  -b /terminal \
  /bin/bash -l
```

Open <http://127.0.0.1:8080/terminal/>. The Unix code path uses the same
`portable-pty` abstraction as ConPTY, but this milestone was executed only on
Windows; add Unix runtime CI before release.

## Security boundary

- The default listener is `127.0.0.1:7681`.
- Binding to a non-loopback address is refused unless `--credential` is set.
  That override still sends Basic credentials and the terminal stream in
  cleartext; do not expose it directly.
- `--credential USER:PASSWORD` protects `/`, `/token`, `/ws`, and all
  base-path variants. The plaintext argument is not retained, debug output is
  redacted, and the Basic token is compared in constant time.
- WebSocket upgrades always require a same-origin `Origin`, a matching `Host`,
  and the `tty` subprotocol. The upstream `-O/--check-origin` option is
  accepted, but the check is not disableable in this prototype.
- Frames are capped at 64 KiB; input payloads at 32 KiB; resize JSON at 1 KiB;
  terminal dimensions at 1 through 1000. Unknown commands, text frames after
  startup, and malformed JSON close the connection with a protocol error.
- Credentials, authorization headers, and terminal contents are not logged.
- Upstream ttyd exposes client options and proxy-based auth in broader
  deployments. This prototype does not trust forwarding headers or proxy
  identity headers.

## Compatibility summary

Implemented upstream-compatible flags:

`-p/--port`, `-i/--interface`, `-c/--credential`, `-W/--writable`,
`-w/--cwd`, `-T/--terminal-type`, `-b/--base-path`,
`-O/--check-origin`, `-h/--help`, and `-v/--version`.

The complete list of upstream options that are not implemented, protocol
details, upstream security-history findings, and the public-release gap list
are in [`docs/compatibility.md`](docs/compatibility.md). Local validation
evidence is recorded in [`docs/validation.md`](docs/validation.md).

## Attribution

The complete upstream ttyd web UI is embedded verbatim from upstream
revision `2922cb89f518bae4d0fcf4d757a7419638fc71fc`; see
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) and
[`frontend/LICENSE.ttyd.txt`](frontend/LICENSE.ttyd.txt).
