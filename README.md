# ttyd-rs 0.2.0

ttyd-rs is an independent, experimental Rust reimplementation of a documented
subset of [tsl0922/ttyd](https://github.com/tsl0922/ttyd). It is not the
official upstream ttyd project and is not affiliated with or endorsed by the
upstream maintainers. The project is MIT-licensed; its embedded web UI comes
from upstream ttyd with the third-party notices recorded in
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).

Version 0.2.0 adds release-hardening controls: native rustls TLS/WSS,
CIDR-scoped reverse-proxy authentication, bounded authentication-failure
throttling, strict Host/Origin policy, dependency/fuzz gates, CI, and
reproducible local packaging.

This repository is locally runnable and packageable, but no binary release is
published or signed. Review [`docs/compatibility.md`](docs/compatibility.md)
before exposing it outside a controlled environment.

## What works

- Real Unix PTY and Windows ConPTY sessions through `portable-pty 0.9.0`
- Command, arguments, working directory, inherited environment, `TERM`, and
  trusted-proxy `TTYD_USER` propagation
- Terminal input/output, resize, pause/resume, read-only mode, and exit status
- Native HTTPS and WSS through rustls (`--ssl --ssl-cert --ssl-key`)
- HTTP Basic authentication with constant-time token comparison
- Proxy identity authentication only from explicit trusted-proxy CIDRs
- Bounded authentication-failure rate limiting with deterministic
  `Retry-After` responses
- Strict Host allowlisting and exact WebSocket `Origin`/`Host` validation
- Embedded upstream ttyd/xterm.js frontend and MIT attribution
- Bounded WebSocket frames with malformed/oversized control rejection
- Windows/Ubuntu runtime CI, macOS compile coverage, RustSec audit,
  cargo-deny, compile-checked fuzz targets, a bounded scheduled runtime-fuzz
  smoke, and local unsigned packaging
- Fail-closed OpenSSL-compatible release verification and prepared branch
  protection configuration

## Security and issue reporting

Report suspected vulnerabilities privately through GitHub Security Advisories:
<https://github.com/WODE25500/ttyd-rs/security/advisories/new>. Do not put
credentials, private keys, credentials-bearing logs, or unredacted terminal
transcripts in a public issue, pull request, or CI log.

Use the public issue tracker for reproducible non-sensitive bugs and
compatibility reports. The reporting scope, supported development line, and
disclosure process are in [`SECURITY.md`](SECURITY.md); the enforced security
boundaries are in [`docs/compatibility.md`](docs/compatibility.md).

## Build and validate

The release-hardening milestone pins Rust 1.101.0:

```text
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets
cargo build --release --locked
cargo check --locked --target x86_64-unknown-linux-gnu
cargo check --locked --manifest-path fuzz/Cargo.toml --bins
cargo audit --file Cargo.lock --deny warnings
cargo deny fetch
cargo deny --offline --all-features check
```

Release-verifier tests generate a temporary P-256 key and detached signature,
then prove that valid packages pass while missing signatures, missing keys or
verifiers, manifest/checksum mismatches, and modified archives fail.

The local test suite covers CLI/config validation, TLS with generated
certificates, HTTPS/WSS, trusted/untrusted/spoofed proxy identities,
authentication throttling with an injectable clock, Host/Origin abuse,
malformed frames, real PTY/ConPTY I/O and resize, and a separate binary smoke
test. See [`docs/validation.md`](docs/validation.md) for recorded evidence.

## Plaintext development

Windows with ConPTY:

```powershell
.\target\release\ttyd-rs.exe `
  -p 9080 `
  -i 127.0.0.1 `
  -c alice:change-me `
  -W `
  -b /terminal `
  powershell.exe -NoLogo
```

Open <http://127.0.0.1:9080/terminal/> and complete the Basic prompt. Omit
`-W` for read-only mode.

Unix:

```bash
./target/release/ttyd-rs \
  -p 8080 -i 127.0.0.1 -c alice:change-me -W -b /terminal \
  /bin/bash -l
```

Plaintext remains the default when TLS is not enabled.

## Native TLS/WSS

Prefix the same command with TLS options:

```powershell
.\target\release\ttyd-rs.exe `
  -S -C C:\secure\fullchain.pem -K C:\secure\private-key.pem `
  -p 9443 -i 127.0.0.1 -c alice:change-me -W `
  powershell.exe -NoLogo
```

Open <https://127.0.0.1:9443/>. The certificate must be valid for the Host
used by the browser (for example `localhost`, an IP SAN, or a public DNS name).
TLS is enabled only when `-S`, `-C`, and `-K` are all present. Invalid or
unreadable PEM material fails before startup. Certificate reload is not
implemented; restart after replacing certificate material.

The server does not implement client certificates (`-A`) or HSTS.

## Trusted reverse-proxy authentication

`-H/--auth-header` is rejected unless at least one direct peer CIDR is supplied
with `--trusted-proxy`. Basic credentials and proxy-header authentication are
mutually exclusive.

```text
ttyd-rs \
  -i 127.0.0.1 -p 7681 \
  -H X-Auth-Request-User \
  --trusted-proxy 127.0.0.1/32 \
  --allowed-host terminal.example.test \
  -b /terminal -W \
  /bin/bash -l
```

The reverse proxy must:

- terminate verified TLS/WSS or provide an equivalently protected private hop;
- preserve the public `Host` header and send the browser's matching `Origin`;
- strip client-supplied identity headers and set exactly one configured
  identity header from its authenticated session;
- connect from an IP inside `--trusted-proxy`;
- apply its own per-client limits where necessary.

The configured identity must be 1-128 ASCII bytes using only letters, digits,
`.`, `_`, `@`, and `-`. Repeated headers, commas, whitespace, and other
characters are rejected. The normalized identity is exported as `TTYD_USER`.

Only the explicitly configured header is consumed. `Forwarded`,
`X-Forwarded-For`, `X-Forwarded-Host`, `X-Forwarded-Proto`, and `X-Real-IP` are
never used to authenticate or to prove transport security. The backend cannot
tell whether a proxy hop really used TLS; that trust decision belongs to the
operator's proxy boundary.

## Host, Origin, and rate limiting

- On the default loopback listener, `localhost` and loopback IP literals are
  accepted.
- An explicit non-loopback IP accepts that IP as Host. DNS names and reverse
  proxy public hosts require one or more `--allowed-host` values.
- An unspecified bind accepts IP-literal Hosts only unless DNS names are
  explicitly allowed.
- WebSocket upgrades require exactly one Origin whose canonical host and
  effective port match exactly one valid Host. `null`, paths, commas,
  duplicates, and cross-host values are rejected.
- `X-Forwarded-*` headers do not affect Host or transport checks.
- The upstream `-O/--check-origin` option is accepted, but protection cannot be
  disabled.

Authentication failures are limited per canonical IPv4 address or IPv6 /64.
Defaults are 10 failures per 60 seconds with at most 4,096 tracked sources.
Throttled responses are HTTP 429 with `Retry-After`. Configure them with:

```text
--auth-failure-limit 10
--auth-failure-window-seconds 60
--auth-rate-limit-max-entries 4096
```

`--disable-auth-rate-limit` is explicit and allowed only on a loopback
listener. The table is bounded; expired entries are swept before admitting a
new source.

## CI, supply chain, fuzzing, and packaging

[`.github/workflows/ci.yml`](.github/workflows/ci.yml) defines:

- formatting and warnings-denied Clippy on Ubuntu, Windows, and macOS;
- full runtime tests on Ubuntu and Windows;
- explicit compile-only coverage on macOS (runtime PTY coverage is not claimed
  for that job);
- unsigned Linux and Windows artifact packaging;
- RustSec audit, cargo-deny, stable fuzz-target compilation, and secret scan.

Fuzz harnesses are in [`fuzz/`](fuzz/README.md).
`.github/workflows/runtime-fuzz.yml` runs each target for a fixed 20 seconds
on a weekly schedule and by manual dispatch, pinned to a dated nightly Rust
toolchain and `cargo-fuzz 0.13.2`. Corpus and crash artifacts are retained for
14 days; nothing is published.

Unsigned local packages are built with:

```powershell
.\scripts\package-release.ps1 -OutputDirectory F:\tmp\ttyd-rs-dist
```

or, with GNU tar:

```bash
./scripts/package-release.sh --output-directory /tmp/ttyd-rs-dist
```

See [`docs/release.md`](docs/release.md) for archive layout, reproducibility,
checksums, release metadata, signing hooks, and fail-closed OpenSSL detached
signature verification. See [`docs/signing.md`](docs/signing.md) for the
production P-256 algorithm, public-key distribution, offline custody,
rotation, revocation, and Authenticode requirements. See
[`docs/governance.md`](docs/governance.md) for the branch-protection payload,
Dependabot policy, and scheduled fuzz operation. No production signing key is
created or embedded by this repository.

## Documentation

- [Security policy](SECURITY.md)
- [Compatibility and security report](docs/compatibility.md)
- [Validation evidence](docs/validation.md)
- [Release packaging and verification](docs/release.md)
- [Production signing and key custody](docs/signing.md)
- [Production signing and key custody (Simplified Chinese)](docs/signing.zh-CN.md)
- [Repository governance and recurring security](docs/governance.md)
- [Fuzz targets](fuzz/README.md)

## Compatibility and attribution

Implemented upstream-compatible flags are:

`-p/--port`, `-i/--interface`, `-c/--credential`, `-H/--auth-header`,
`-S/--ssl`, `-C/--ssl-cert`, `-K/--ssl-key`, `-W/--writable`, `-w/--cwd`,
`-T/--terminal-type`, `-b/--base-path`, `-O/--check-origin`,
`-h/--help`, and `-v/--version`.

Proxy trust, allowed hosts, rate limiting, and Host/Origin enforcement are
intentional hardening additions. The complete implemented/unimplemented flag
matrix, protocol differences, deployment requirements, and remaining release
gaps are in [`docs/compatibility.md`](docs/compatibility.md).

The embedded UI is upstream revision
`2922cb89f518bae4d0fcf4d757a7419638fc71fc`; see
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) and
[`frontend/LICENSE.ttyd.txt`](frontend/LICENSE.ttyd.txt).
