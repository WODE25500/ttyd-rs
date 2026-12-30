# ttyd compatibility and security report

Report date: 2026-12-30

Implementation milestone: `ttyd-rs 0.2.0`

Upstream baseline: `tsl0922/ttyd`
commit `2922cb89f518bae4d0fcf4d757a7419638fc71fc`
(2026-08-12).

The upstream repository was inspected from a temporary checkout outside this
deliverable. Relevant files included `src/server.c`, `src/http.c`,
`src/protocol.c`, `src/pty.c`, `README.md`, `man/ttyd.man.md`, and the browser
terminal implementation.

## Release status

This is a locally hardened, tested, and packageable prototype, not a
public-release-complete product. The implemented boundaries are enforced in
code and covered by tests. Remaining release risks are listed at the end and
must not be described as complete.

## CLI compatibility matrix

### Upstream-compatible options implemented

| Upstream option | Prototype behavior |
| --- | --- |
| `-p, --port` | Default `7681`; `0` selects an ephemeral port; values fit `u16`. |
| `-i, --interface` | Binds an explicit IPv4 or IPv6 address. Default `127.0.0.1`. Interface names and Unix socket paths remain unsupported. |
| `-c, --credential USER:PASSWORD` | HTTP Basic auth. Requires a non-empty user and colon; maximum raw length is 512 bytes. |
| `-H, --auth-header HEADER` | Proxy identity auth. Requires at least one `--trusted-proxy` CIDR and cannot be combined with `--credential`. |
| `-S, --ssl` | Enables native TLS for HTTPS and WSS. Requires both `-C` and `-K`. |
| `-C, --ssl-cert PATH` | PEM certificate chain. Invalid/incomplete configuration fails closed. |
| `-K, --ssl-key PATH` | PEM private key. Invalid/incomplete configuration fails closed. |
| `-W, --writable` | Allows browser input writes. Read-only is the default. |
| `-w, --cwd` | Sets and validates the child working directory. |
| `-T, --terminal-type` | Sets `TERM`; default `xterm-256color`, 1-64 safe ASCII bytes. |
| `-b, --base-path` | Normalized route prefix, maximum 128 bytes. |
| `-O, --check-origin` | Accepted for compatibility, but same-origin protection is always enforced and cannot be disabled. |
| `-v, --version`, `-h, --help` | Version/help output. |
| trailing command and arguments | Required argv vector; no shell-string concatenation. |

### Upstream options not implemented

The following current-upstream options are rejected:

- `-U, --socket-owner`
- `-u, --uid`, `-g, --gid`
- `-s, --signal`
- `-a, --url-arg`
- `-t, --client-option`
- `-m, --max-clients` (the prototype has a fixed 64-session cap)
- `-o, --once`, `-q, --exit-no-conn`
- `-B, --browser`
- `-I, --index`
- `-P, --ping-interval`
- `-f, --srv-buf-size`
- `-6, --ipv6` (explicit IPv6 addresses work through `-i`)
- `-A, --ssl-ca` and client-certificate verification
- `-d, --debug`

Unix-domain sockets, privilege dropping, client certificate authentication,
custom index files, URL arguments, and frontend client preferences remain
unavailable.

### Hardening-specific options

| Option | Behavior |
| --- | --- |
| `--trusted-proxy CIDR` | Repeatable direct-peer allowlist for `-H`. Required with `-H`; forbidden without it. IPv4 and IPv6 CIDRs are accepted. |
| `--allowed-host HOST` | Repeatable DNS name or IP literal allowed in Host. Required for public DNS Hosts on a bounded listener. |
| `--auth-failure-limit N` | Failed attempts allowed in the window; default 10, range 1-1000. |
| `--auth-failure-window-seconds N` | Accounting window; default 60, range 1-3600. |
| `--auth-rate-limit-max-entries N` | Memory bound; default 4096, range 64-1,000,000. |
| `--disable-auth-rate-limit` | Explicitly disables failure throttling; rejected on non-loopback listeners. |

Additional policies:

- A non-loopback bind requires Basic or trusted-proxy authentication.
- A fixed maximum of 64 concurrent WebSocket terminal sessions remains.
- Host and Origin validation is unconditional.
- Authentication inputs are bounded at the boundary.

## TLS and secure WebSocket support

TLS uses `axum-server` with rustls and the ring crypto provider. Enabling TLS
requires all of `--ssl`, `--ssl-cert`, and `--ssl-key`. Supplying only one path,
supplying paths without `--ssl`, an unreadable/non-file path, malformed PEM,
or an invalid certificate/key pair fails before the listener is reported
ready. Plaintext behavior is unchanged when TLS is off.

The TLS listener serves HTTPS and WSS with rustls safe default protocol
versions (TLS 1.2 and TLS 1.3 through the selected provider) and accepts
WebSocket upgrades. It does not fall back to cleartext HTTP on the TLS socket.

Certificate hot reload is not implemented. Operators replace certificate
material and restart. This avoids an incomplete signal/reload control path
whose failure mode could retain stale credentials. Client certificates,
custom CA policy, OCSP/CRL controls, and HSTS are not implemented.
Encrypted PEM private keys are not enabled; operators must protect an
unencrypted private-key file with host permissions or a secret-injection
temporary mount.

`X-Forwarded-Proto`, `Forwarded`, and other proxy TLS claims are never treated
as proof that transport security exists. A plaintext backend can remain behind
a trusted TLS-terminating proxy; the operator owns that trust boundary.

## Trusted-proxy authentication

Forwarded identity is disabled by default. A request containing
`X-Forwarded-User`, `X-Auth-Request-User`, or any other identity header has no
authentication effect unless that exact header is configured with `-H` and
the direct TCP peer is inside a configured `--trusted-proxy` CIDR.

Exactly one header name is accepted per process. Reserved transport/routing
headers are rejected as configuration: `Authorization`, `Connection`,
`Content-Length`, `Cookie`, `Forwarded`, `Host`, `Origin`, `Set-Cookie`,
`Transfer-Encoding`, `Upgrade`, `X-Forwarded-For`, `X-Forwarded-Host`,
`X-Forwarded-Proto`, and `X-Real-IP`.

Validation rules for the selected identity header:

- exactly one header occurrence;
- non-empty, no folded value, no comma, no whitespace;
- 1-128 ASCII bytes;
- only ASCII letters, digits, `.`, `_`, `@`, and `-`;
- the value is preserved case-sensitively and exported as `TTYD_USER`.

Repeated headers are not joined into a trusted identity. Because the server
uses the direct TCP peer address, a client cannot become trusted merely by
sending a proxy-related header. Proxy authentication failures return 403, not
a misleading browser Basic challenge.

Required reverse-proxy deployment:

1. Authenticate the browser at the proxy.
2. Strip any client-supplied copy of the configured identity header.
3. Set exactly one normalized identity header.
4. Connect from the configured source address/CIDR.
5. Preserve the public Host and connect the browser Origin unchanged.
6. Terminate verified TLS/WSS or protect the private proxy-to-backend hop.
7. Add per-client proxy limits if a single proxy IP is shared by many users.

## Authentication-failure rate limiting

Authentication failures are tracked atomically with the authentication check
under a short in-memory mutex. The key is:

- exact IPv4 address;
- IPv6 /64 prefix;
- IPv4-mapped IPv6 normalized to its IPv4 address.

The limiter never grows past `--auth-rate-limit-max-entries`. Expired entries
are removed during periodic cleanup and before admitting a new source at
capacity. When storage remains full, a new source fails closed with throttling
until the window permits cleanup rather than evicting or growing without
bound.

Failed Basic or proxy authentication increments the source counter. The
request that reaches the configured maximum still receives 401/403; the next
request inside the window receives HTTP 429 with a positive `Retry-After`.
A successful authentication clears the source counter. A throttled source
cannot bypass the window by presenting the correct credential until the
window expires.

Clock behavior is injectable and unit tested for success reset, expiry,
capacity, IPv4, IPv6 prefix grouping, and mapped addresses. Disabling the
limiter requires `--disable-auth-rate-limit` and is rejected for
non-loopback binds.

When trusted-proxy auth is used, the failure source is the direct peer (the
proxy IP). A production proxy should enforce per-end-user throttling before
the backend because the backend deliberately does not trust
`X-Forwarded-For`.

## Host and browser-Origin protection

Host validation runs before authentication and route dispatch. It requires
one syntactically valid Host header, rejects userinfo, commas, malformed
ports, and non-canonical DNS syntax, and canonicalizes IP literals.

Allowed Host defaults:

- loopback listener: loopback IP literals and `localhost`;
- explicit non-loopback IP listener: that exact IP;
- unspecified listener: IP-literal Hosts only;
- `--allowed-host`: explicitly named DNS or IP Hosts, including public
  reverse-proxy names.

This blocks DNS-rebinding Hosts such as `attacker.example` from reaching the
page or socket merely by resolving the DNS name to the server address.

WebSocket upgrade validation requires:

- a `tty` subprotocol;
- one Origin header;
- `http` or `https` Origin scheme;
- no Origin path/query beyond an optional `/`;
- exact canonical Origin-host equality with the validated Host;
- exact effective-port equality.

For HTTP/2, an absent Host header may use the request `:authority`, but if both
are present they must canonicalize to the same authority.

`null`, comma-concatenated, duplicated, cross-host, and cross-port Origins are
rejected. IPv6 spellings are canonicalized before comparison. An HTTPS public
Origin with a preserved Host works behind a TLS-terminating proxy without
trusting `X-Forwarded-Proto`. Changing Host to a backend name while leaving
the public Origin unchanged correctly fails.

Loopback direct access, explicit interface IP access, and reverse-proxy
deployment with `--allowed-host` are covered by integration or policy tests.

## Protocol compatibility

The upstream endpoint layout remains:

- index: `<base>/`
- token: `<base>/token`
- WebSocket: `<base>/ws`
- redirect: `<base>` to `<base>/`

The browser negotiates `tty`. Its binary command-byte protocol is preserved:

- client `0`: input
- client `1`: resize JSON
- client `2`: pause
- client `3`: resume
- server `0`: output
- server `1`: title
- server `2`: preferences JSON

The initial upstream-compatible session JSON is:

```json
{"AuthToken":"YWxpY2U6c2VjcmV0","columns":80,"rows":24}
```

With Basic auth configured, both the HTTP/WebSocket upgrade credential and
the matching start token are required. With trusted-proxy auth, the token
endpoint returns an empty token and the start message needs no `AuthToken`,
matching the browser's upstream flow while proxy authentication protects the
upgrade.

The prototype sends title `ttyd-rs` and preferences `{}`. Each WebSocket owns
one child PTY/ConPTY. Command arguments, working directory, inherited
environment, `TERM`, and proxy `TTYD_USER` are passed without shell-string
concatenation.

Limits and close behavior:

- 64 KiB WebSocket frame/message maximum
- 32 KiB input payload maximum
- 1 KiB resize JSON maximum
- terminal dimensions 1-1000
- unknown fields/commands/text frames after startup rejected
- success closes with 1000
- non-zero exit/signal closes with 1011 and a status/signal reason
- auth failure 1008, protocol failure 1002, oversized failure 1009, input
  backpressure 1013

Upstream currently maps some failures to reserved code 1006; this prototype
does not emit reserved codes.

Read-only sessions discard browser input. ConPTY's internal cursor-position
query is answered by the server in read-only mode so terminal initialization
does not depend on accepting client input.

## Platform support

- Windows 10 1809 or later: real ConPTY through `portable-pty 0.9.0`
- Unix: real kernel PTY path selected through the same crate and process-group
  shutdown logic
- Linux: full crate compile check and CI runtime job definition
- macOS: CI compile-only job

The current local execution host is Windows. Unix runtime and macOS runtime
smoke tests are CI design requirements, not claims of local execution.

## Upstream security history inspected

- `CVE-2021-34182` (NVD CWE-276, CVSS 3.1 9.8) describes arbitrary code
  execution through ttyd 1.6.3 default configuration exposure. Upstream fixed
  the default network exposure in commit `3920608` by binding loopback.
- GitHub's repository advisory API returned no published repository
  advisories on the inspection date; NVD returned the CVE above.
- WebSocket authentication history includes `9174d61`, `1e5c524`, and
  `f67feeb`; HTTP Basic parsing changed in `8a75364`.
- Upstream TLS cleanup in `8b6b71e` disables obsolete protocols. The Rust
  implementation uses rustls safe defaults.
- Memory-lifetime fixes include `d7db637`, `6cfd9b2`, `efefd56`, `69b63fc`,
  and `4ca49a1`. Rust ownership, bounded channels, RAII drops, and joined
  helper threads replace those manual C lifetime paths.
- `e2819f2` replaced unsafe `sprintf` formatting with bounded formatting.

Current upstream source was also observed to use ordinary string comparison
for auth tokens, print the configured credential at notice level, and log a
rejected token. This prototype uses constant-time comparison, redacted Debug
output, and never logs credentials, identity headers, or terminal contents.

## CI, audit, license, fuzz, and packaging gates

`.github/workflows/ci.yml` defines:

- formatting and warnings-denied Clippy on Windows, Ubuntu, and macOS;
- full PTY/ConPTY runtime tests on Ubuntu and Windows;
- explicit compile-only macOS coverage;
- unsigned artifact packaging on Ubuntu and Windows;
- `cargo audit --deny warnings`;
- `cargo deny` advisory/license/source policy;
- stable compile checking of all `cargo-fuzz` targets;
- gitleaks secret scanning.

`Cargo.lock` and `fuzz/Cargo.lock` are committed. `deny.toml` allows only the
reviewed SPDX families and crates.io sources used by this graph and rejects
unknown registries/git sources and wildcard requirements. Runtime libFuzzer
execution is provided by the separate, bounded
`.github/workflows/runtime-fuzz.yml` schedule/manual workflow; it does not run
on pull requests and is not a long-running fuzz campaign.

`scripts/package-release.ps1` and `scripts/package-release.sh` create
versioned archives with licenses, build metadata, archive/binary SHA-256, and
external checksums. They refuse dirty trees unless explicitly overridden and
accept an external signing executable. No signing key is created or embedded.
See [`release.md`](release.md).

`scripts/verify-release.ps1` and `scripts/verify-release.sh` fail closed on a
missing OpenSSL-compatible verifier, trusted public key, or detached SHA-256
signature. They validate the release manifest and checksums before invoking
the external verifier. Production signing is decided as offline ECDSA P-256
with SHA-256, an encrypted PKCS#8 private key, and an SPKI PEM public key;
see [`signing.md`](signing.md).

The governance model, Dependabot review policy, scheduled fuzz behavior,
branch-protection payload, signing custody, and release steps are documented
in [`governance.md`](governance.md) and [`signing.md`](signing.md). Branch
protection and repository rulesets are currently blocked by the private
repository's GitHub plan; the exact API 403 response and prepared
configuration are recorded there.

## Remaining release risks and gaps

The project must not be represented as public-release-ready until these are
resolved:

- physical transfer of the two encrypted-key staging copies to separate
  physical offline devices and creation of a separate offline passphrase
  recovery record; the public key is committed and the local staging ceremony
  was not air-gapped;
- Microsoft-trusted Authenticode signing and RFC 3161 timestamping before
  broad public Windows distribution;
- a protected signed-artifact publication job that keeps the private key
  offline;
- long-running libFuzzer campaigns and shared corpus management beyond the
  bounded weekly/manual smoke;
- enforced branch protection/rulesets while the private repository remains
  on a plan that returns HTTP 403 for these features;
- certificate hot reload, client-certificate authentication, CA controls, and
  HSTS, encrypted private keys, and enforced operating-system key permissions;
- trusted-proxy client attribution/per-user throttling at the proxy;
- TLS termination verification protocol or mutually authenticated proxy hop;
- process sandboxing, per-session resource quotas, and fixed client-limit
  configurability;
- privilege dropping, Unix socket permissions, signals, URL args, client
  options, custom index, ping tuning, and debug controls from upstream;
- reproducible builds across pinned operating-system/container images;
- SBOM generation and a reviewed vulnerability exception process;
- performance/load testing and long-running WebSocket/PTY leak testing.

Local evidence for completed gates is in [`validation.md`](validation.md).
