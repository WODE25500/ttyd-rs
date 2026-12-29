# Validation evidence

Validation date: 2026-12-30

Implementation: `ttyd-rs 0.2.0`

Environment:

- OS: Windows 11 Pro for Workstations, 10.0.26100.0
- Rust: `rustc 1.101.0 (4fe83d837 2026-12-22)`
- Cargo: `1.101.0 (5b7f47922 2026-12-16)`
- Node.js: `v24.19.0` for the isolated Chrome CDP validation
- Git: `2.55.0.windows.3`
- Git Bash GNU tar/gzip for the Unix packaging script validation
- Portable Zig `0.17.1` only as the Windows-host cross C compiler for
  `ring`; CI runs natively on Ubuntu rather than cross-compiling
- `cargo-audit 0.22.1` and `cargo-deny 0.22.3` installed into the
  workspace-local tool directory

## Core commands

All commands ran from `F:\CODEX\ttyd-rs-prototype`.

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --locked --all-targets --all-features -- -D warnings` | Passed |
| `cargo test --locked --all-targets` | Passed: 44 tests, 0 failures |
| `cargo build --release --locked` | Passed |
| Linux `cargo check --locked --all-targets --target x86_64-unknown-linux-gnu` | Passed with the Zig cross C wrapper described below |
| `cargo check --locked --manifest-path fuzz/Cargo.toml --bins` | Passed; all 3 fuzz targets compile |
| `cargo audit --file Cargo.lock --deny warnings` | Passed: 186 dependencies, 1709 advisories loaded |
| `cargo audit --file fuzz/Cargo.lock --deny warnings` | Passed: 158 dependencies |
| `cargo deny --offline --all-features check` | Passed: advisories, bans, licenses, sources |
| `cargo deny --offline --all-features --manifest-path fuzz/Cargo.toml check` | Passed |
| Python/PyYAML parse of `.github/workflows/ci.yml` | Passed; jobs `lint`, `test`, `build`, `supply-chain` |

The 44 tests are:

- 3 library unit tests
- 7 Host/Origin and proxy-identity policy tests
- 4 credential/trusted-proxy configuration tests
- 11 CLI/config policy tests
- 4 injectable-clock rate-limit tests
- 15 HTTP/TLS/WSS/WebSocket/PTY/ConPTY/binary integration tests

The final local Windows release artifact was:

```text
Path:   F:\CODEX\ttyd-rs-prototype\target\release\ttyd-rs.exe
Size:   5,860,864 bytes
SHA256: 4F0A26BCA7707DE074ED9D293CCBDA02C30465245A643A5CD76D2634A1815335
```

## Linux compile check on Windows

The first Linux check correctly failed because the Windows host had no Linux C
compiler for `ring`. A checksum-verified portable Zig `0.17.1` toolchain was
installed under `F:\CODEX\.tools\ttyd-zig`, with wrappers mapping the Rust
target triple to `zig cc -target x86_64-linux-gnu`. The successful command was:

```powershell
$env:CC_x86_64_unknown_linux_gnu='F:\CODEX\.tools\ttyd-zig\x86_64-linux-gnu-cc.cmd'
$env:AR_x86_64_unknown_linux_gnu='F:\CODEX\.tools\ttyd-zig\x86_64-linux-gnu-ar.cmd'
cargo check --locked --all-targets --target x86_64-unknown-linux-gnu
```

This is compile coverage only. Runtime PTY execution remains assigned to the
Ubuntu CI job.

## Browser and PTY/ConPTY evidence

Two isolated headless-Chrome runs used a temporary profile and loopback
DevTools control. No existing Chrome profile or session was used.

### Native TLS/WSS

The final release binary was started with a generated local certificate:

```text
ttyd-rs.exe -S -C cert.pem -K key.pem -p 19081 -i 127.0.0.1
  -c alice:s3cret -W -b /secure powershell.exe -NoLogo
```

Chrome navigated to `https://localhost:19081/secure/`, established
`wss://localhost:19081/secure/ws`, accepted Basic auth, typed:

```text
Write-Output FINAL_TLS_BROWSER_OK
```

and rendered:

```text
PS C:\Users\...> Write-Output FINAL_TLS_BROWSER_OK
FINAL_TLS_BROWSER_OK
PS C:\Users\...>
```

Chrome negotiated HTTP/2 for the page, proving the HTTP/2 `:authority` Host
path, and upgraded to WSS. There were no HTTP 4xx/5xx responses and no browser
log errors.

### Unchanged cleartext path with TLS off

The same final release binary was started without `-S`, using `/terminal`.
Chrome connected to `ws://127.0.0.1:19080/terminal/ws`, ran
`Write-Output FINAL_PLAIN_BROWSER_OK`, rendered the output, and reported zero
HTTP or browser log errors.

The local screenshots are outside the repository under
`F:\CODEX\.tmp\ttyd-rs-tls-browser\tls-terminal.png`; the plaintext run was
verified through the live xterm.js buffer.

## Packaging evidence

Both scripts were exercised on a dirty validation worktree with their explicit
development override. That override records `"dirty": true`; production and CI
packaging reject a dirty tree.

PowerShell ZIP, two fresh output directories:

```text
Archive: ttyd-rs-0.2.0-x86_64-pc-windows-msvc.zip
SHA256 run A: 2df835b91f780fa6ae9f92a712a692b3b5a7be8baea5286e9c909e401bca3b9f
SHA256 run B: 2df835b91f780fa6ae9f92a712a692b3b5a7be8baea5286e9c909e401bca3b9f
```

Git Bash GNU tar/gzip, two fresh output directories:

```text
Archive: ttyd-rs-0.2.0-x86_64-pc-windows-msvc.tar.gz
SHA256 run A: 9f84d9a3550517a07e075b36d6a058eef6834d077e8076ed3a367a3195c7f682
SHA256 run B: 9f84d9a3550517a07e075b36d6a058eef6834d077e8076ed3a367a3195c7f682
```

The PowerShell signing hook was tested with a no-op executable and correctly
recorded `signed: true` after running it. No real signing key or signature was
created. A clean-tree package is generated after the milestone commit and is
not committed because `dist/` and external validation directories are ignored.

## Unavailable or unexecuted tools

- `cargo-fuzz` is not installed locally. All targets were compile-checked with
  Cargo on stable; no libFuzzer runtime campaign is claimed.
- `gitleaks` is not installed locally. Its pinned CI action and allowlist
  configuration are present, but the action could not execute without a
  GitHub remote.
- The GitHub Actions workflow was syntax-checked locally but not executed;
  this milestone did not create or push a GitHub repository.
- OpenSSL is not installed locally. Test certificates were generated in
  process with `rcgen`, and the manual browser TLS certificate used .NET
  `CertificateRequest`.

No remaining validation item is represented as passed when it was unavailable
or unexecuted.
