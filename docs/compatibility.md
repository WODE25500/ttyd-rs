# ttyd compatibility and security report

Inspection date: 2026-12-30

Upstream baseline: `tsl0922/ttyd`
commit `2922cb89f518bae4d0fcf4d757a7419638fc71fc`
(2026-08-12). The upstream repository was cloned into a temporary directory
outside this deliverable and inspected without source modification. Relevant
files were `src/server.c`, `src/http.c`, `src/protocol.c`, `src/pty.c`,
`README.md`, `man/ttyd.man.md`, and the frontend terminal implementation.

## CLI compatibility

### Implemented flags and behavior

| Upstream flag | Prototype behavior |
| --- | --- |
| `-p, --port` | Same meaning. Default `7681`; `0` selects an ephemeral port. Values must fit `u16`. |
| `-i, --interface` | Binds an explicit IPv4 or IPv6 address. Default `127.0.0.1`. Interface names and Unix-domain socket paths are not supported. |
| `-c, --credential USER:PASSWORD` | Same Basic-auth intent. Requires a non-empty user name and a colon; maximum raw length is 512 bytes. |
| `-W, --writable` | Same meaning. Read-only is the default. |
| `-w, --cwd` | Sets the child working directory and validates that it is an existing directory. |
| `-T, --terminal-type` | Sets `TERM` in the child environment. Default `xterm-256color`; 1-64 safe ASCII bytes. |
| `-b, --base-path` | Same route prefix at or below 128 bytes, with trailing slashes normalized away. |
| `-O, --check-origin` | Accepted for CLI compatibility, but same-origin checking is always enabled in this prototype. |
| `-v, --version` | Prints `ttyd-rs` package version. |
| `-h, --help` | Prints the supported subset. |
| trailing `<command> [args...]` | Required. Arguments are passed directly to the child without shell-string concatenation. |

Additional prototype policies:

- A non-loopback `--interface` is rejected unless credentials are configured.
- At most 128 command arguments and 128 KiB of command data are accepted.
- There is a fixed limit of 64 concurrent WebSocket terminal sessions.
- Upstream `-O` defaults to off; this prototype always enforces same-origin.

### Upstream options not implemented

The following current-upstream options are rejected by this prototype:

- `-U, --socket-owner`: Unix-domain socket ownership
- `-H, --auth-header`: reverse-proxy-supplied authentication
- `-u, --uid`, `-g, --gid`: privilege and group changes
- `-s, --signal`: configurable disconnect signal
- `-a, --url-arg`: command arguments from the browser URL
- `-t, --client-option`: frontend preference injection
- `-m, --max-clients`: configurable client limit (replaced by a fixed cap)
- `-o, --once`, `-q, --exit-no-conn`: lifecycle modes
- `-B, --browser`: automatic browser launch
- `-I, --index`: custom HTML file
- `-P, --ping-interval`: configurable WebSocket ping policy
- `-f, --srv-buf-size`: HTTP buffer tuning
- `-6, --ipv6`: the prototype accepts explicit IPv6 addresses through `-i`
  instead
- `-S, --ssl`, `-C, --ssl-cert`, `-K, --ssl-key`, `-A, --ssl-ca`: TLS and
  client certificates
- `-d, --debug`: upstream log-level control

Unix-domain sockets are also not implemented. Reverse-proxy authentication
headers and all proxy trust decisions are intentionally absent.

## Upstream protocol inspected

The current upstream endpoint layout is:

- index: `<base>/`
- auth token: `<base>/token`
- WebSocket: `<base>/ws`
- redirect: `<base>` to `<base>/`

When credentials are configured, upstream challenges HTTP requests with
`Basic realm="ttyd"` and exposes the Base64-encoded credential at `/token` to
an authenticated caller. The browser uses that value as `AuthToken` in its
first WebSocket JSON message. The WebSocket negotiates the `tty` subprotocol.

The browser sends binary frames whose first byte is:

- `0` (`'0'`): terminal input bytes
- `1` (`'1'`): UTF-8 JSON resize object `{"columns":N,"rows":N}`
- `2` (`'2'`): pause PTY reads
- `3` (`'3'`): resume PTY reads

Before those frames, the browser sends a binary or text JSON object such as:

```json
{"AuthToken":"YWxpY2U6c2VjcmV0","columns":80,"rows":24}
```

Server binary frames begin with:

- `0`: PTY output bytes
- `1`: window title
- `2`: frontend preferences JSON

### Prototype compatibility subset and differences

- Routes, Basic challenge realm, `/token` JSON shape, `tty` subprotocol, and
  command-byte meanings match upstream.
- The browser's first start message is accepted as binary (as sent by the
  upstream browser) or text (for easier non-browser clients).
- Missing `columns`/`rows` default to 80x24, as upstream does. Dimensions must
  be in 1..=1000 and JSON objects reject unknown fields.
- The prototype sends title `ttyd-rs` and preferences `{}`. It does not inject
  upstream `-t` preferences.
- The prototype implements upstream pause/resume flow-control commands.
- Each WebSocket creates its own PTY/ConPTY command, matching upstream's
  per-connection process model.
- The child inherits the parent environment through `portable-pty`, then
  receives the configured `TERM`. Command arguments are passed as an argv
  vector.
- WebSocket frames and messages are limited to 64 KiB. Input payloads are
  limited to 32 KiB, resize payloads to 1 KiB, and a drain window of 250 ms is
  allowed after process exit so final output can flush.
- Success closes with WebSocket code `1000`. Non-zero exit or signal closes
  with standards-compliant `1011` and a reason containing the status or
  signal. Upstream currently maps non-zero exits to reserved code `1006`;
  the prototype deliberately does not emit reserved code `1006`.
- Authentication failure in the start JSON closes with `1008`, malformed
  frames with `1002`, oversized data with `1009`, and saturated input
  backpressure with `1013`.
- If credentials are configured, the WebSocket handshake requires Basic auth
  and the first start message must repeat the matching `AuthToken`, preserving
  both upstream checks rather than treating either as sufficient alone.
- Same-origin validation is mandatory. A missing/mismatched `Origin` or
  `Host` returns HTTP 403. A missing `tty` subprotocol returns HTTP 400.
- Read-only mode discards all browser input frames. For ConPTY initialization
  the server itself answers its `ESC[6n` cursor query with `ESC[1;1R`; this
  prevents a read-only Windows terminal from hanging without accepting client
  input.

## Platform support

Terminal creation and resize use `portable-pty 0.9.0`, the runtime abstraction
used by WezTerm:

- Unix: `UnixPtySystem`, a real kernel pseudo-terminal, with
  `TIOCSWINSZ`-style resizing through the crate.
- Windows: `ConPtySystem`, using ConPTY and `ResizePseudoConsole` through the
  crate. Windows 10 version 1809 or later is required.

The Rust control plane, HTTP/WebSocket tests, and ConPTY process tests were
executed on this Windows host. The complete crate also passed
`cargo check --target x86_64-unknown-linux-gnu`, exercising the Unix code
selected by `cfg(unix)`, but this milestone did not run tests on a Unix host.
Public release should add a Windows/Linux/macOS runtime CI matrix before
claiming production support.

## Security review

### Upstream history and findings

- `CVE-2021-34182` (NVD, CWE-276, CVSS 3.1 9.8) states that ttyd 1.6.3 could
  allow arbitrary code execution through default configuration permissions.
  The linked upstream issue is “Unauthorized remote command execution.”
  Upstream fixed the default exposure in commit `3920608` by binding
  `127.0.0.1` instead of all interfaces.
- GitHub's repository security-advisory API returned no published repository
  advisories on the inspection date; the NVD query returned the CVE above.
- Early authentication history includes commit `9174d61` (WebSocket auth),
  `8a75364` (HTTP Basic parsing), `1e5c524` (enforce Basic auth on the
  WebSocket handshake), and `f67feeb` (fix the start-message auth-token
  check). The current prototype requires both the handshake credential and
  the matching start token.
- Upstream disables TLS 1.0/1.1 in commit `8b6b71e`; this prototype does not
  implement TLS at all.
- Current upstream source still uses `strcmp` for Basic token checks, prints
  the configured credential in `print_config`, and logs a rejected
  start-message token. This prototype avoids all three: comparisons are
  constant-time, `Credential` debug output is redacted, and tokens/headers/
  terminal output are never logged.
- Upstream memory-safety fixes in `d7db637`, `6cfd9b2`, `efefd56`, `69b63fc`,
  and `4ca49a1` addressed null access, buffer leaks, resize-after-free,
  close-time use-after-free, and wait-handle lifetime bugs. The Rust version
  uses owned `Option` state, bounded channels, RAII drops, and joined helper
  threads instead of manual C lifetimes.
- Commit `e2819f2` replaced `sprintf` calls to prevent buffer overflows.
  Rust formatting and bounded protocol values remove those fixed-buffer paths.

### Prototype controls

- Loopback is the default. Non-loopback binding requires `--credential`.
- Authentication checks the `Authorization` header before every HTTP route,
  token lookup, redirect, and WebSocket upgrade.
- Token equality uses `subtle` constant-time byte equality over the maximum of
  both lengths and separately checks length equality, avoiding an early exit.
- Same-origin `Origin`/`Host` validation prevents cross-site browser
  WebSocket use. The upstream `-O` flag cannot weaken this control.
- The WebSocket subprotocol, startup JSON, dimensions, frame command byte,
  payload size, trailing JSON, and unknown fields are all validated at the
  boundary.
- Bounded input/output channels provide backpressure. A 64-session cap limits
  resource exhaustion; disconnect and process exit always trigger kill,
  receiver drop, and helper-thread joins.
- HTTP responses set `Cache-Control: no-store`, `X-Content-Type-Options:
  nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, and a CSP.
  The CSP necessarily permits the upstream single-file UI's inline script and
  style, so it is defense in depth rather than a substitute for treating the
  frontend as trusted code.
- No authorization header, Basic token, credential text, or terminal data is
  written to logs.

### TLS, trust, and proxy boundary

There is no TLS or HTTP redirect to HTTPS. Basic auth, the `/token` response,
shell input, and output are cleartext on the listener. Basic authentication
is therefore suitable only for loopback development or a trusted private
tunnel/reverse proxy that terminates TLS and protects WebSocket upgrades.

The prototype trusts only the inbound `Host`/`Origin` pair for its same-origin
check. It does not trust `Forwarded`, `X-Forwarded-*`, `X-Real-IP`, client
certificate headers, or `--auth-header`. If a reverse proxy changes `Host`, a
future milestone must implement an explicit, reviewed trusted-proxy policy
before relaxing that check. `/token` intentionally returns the reusable Basic
token to an already authenticated browser because the upstream single-file
frontend requires that protocol.

## Known gaps and next milestone

Not ready for public release:

- TLS/WSS, certificate loading, optional client certificates, and HSTS
- trusted reverse-proxy authentication/TLS integration
- Basic-auth brute-force throttling, lockout, or an external identity provider
- Unix runtime CI and macOS-specific PTY verification
- process-level sandboxing, per-user isolation, CPU/memory/output quotas, and
  configurable client limits
- upstream UID/GID privilege dropping, Unix socket permissions, custom signal,
  URL args, client prefs, custom index, ping tuning, debug controls, and
  browser launch
- historical convenience features exposed by the bundled frontend (for
  example ZMODEM/trzsz/Sixel preferences) are not configured by the server
- reproducible frontend rebuild/vendoring beyond the pinned extracted build,
  SBOM generation, dependency audit automation, and fuzzing of protocol
  parsing
- prebuilt binaries, installation packages, code signing, release provenance,
  and update channels

The next milestone should add Windows/Linux CI, TLS or a documented
proxy-termination deployment, authentication rate limiting, fuzz/property
tests, dependency/SBOM checks, reproducible frontend packaging, and signed
release artifacts. Only after those controls are tested should the project
claim public-deployment readiness or adopt a GitHub fork/release identity.

Local command output and browser evidence are recorded in
[`validation.md`](validation.md).
