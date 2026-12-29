# Validation evidence

Validation date: 2026-12-30

Environment:

- OS: Windows 11 Pro for Workstations, version 10.0.26100.0
- Shell: PowerShell
- Toolchain: `rustc 1.101.0 (4fe83d837 2026-12-22)`,
  `cargo 1.101.0 (5b7f47922 2026-12-16)`
- Host terminal backend exercised: Windows ConPTY through
  `portable-pty 0.9.0`

## Required checks

All commands were run from `F:\CODEX\ttyd-rs-prototype`:

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --all-targets --all-features -- -D warnings` | Passed |
| `cargo test --all-targets` | Passed: 20 tests, 0 failures |
| `cargo build --release` | Passed |
| `cargo check --target x86_64-unknown-linux-gnu` | Passed; compile-only Unix code-path check |

The passing test count is:

- 3 library unit tests: constant-time comparison and protocol validation
- 3 Basic-auth/config helper tests
- 5 CLI parsing and policy tests
- 9 HTTP/WebSocket/real-terminal/binary-smoke tests

The server integration suite specifically verifies:

- Basic-auth 401 rejection, correct-credential success, and `/token`
  protection
- base-path redirect and route isolation
- WebSocket Basic-auth, `Origin`/`Host`, and `tty` subprotocol rejection
- start-message `AuthToken` rejection and success
- malformed and oversized WebSocket control-frame rejection
- a real ConPTY input/output round trip
- a live 100x40 resize observed by the child process
- working-directory, argument-with-spaces, and inherited-environment
  forwarding
- read-only discard of browser input
- non-zero child exit status reported in a WebSocket close frame
- a separately spawned release-compatible binary serving a real child process

## Browser/UI check

The final release binary was started with:

```text
--port 19080 --interface 127.0.0.1 --credential alice:s3cret --writable
--base-path /terminal powershell.exe -NoLogo
```

An isolated headless Chrome profile (without using the user's normal profile)
was driven over the loopback DevTools Protocol. The page at
`http://127.0.0.1:19080/terminal/`:

- loaded the embedded upstream ttyd/xterm.js frontend
- opened `ws://127.0.0.1:19080/terminal/ws`
- displayed a live PowerShell prompt
- accepted typed input through xterm.js
- displayed the output of `Write-Output FINAL_BROWSER_OK`
- produced no HTTP 4xx/5xx response and no browser log error

The observed terminal buffer after input was:

```text
PS C:\Users\...> Write-Output FINAL_BROWSER_OK
FINAL_BROWSER_OK
PS C:\Users\...>
```

This verifies the embedded page, base-path URL construction, WebSocket route,
browser authentication flow, terminal rendering, input, output, and ConPTY
process integration together.

## Local release artifact evidence

The ignored local release artifact produced by the final build was:

```text
Path:   F:\CODEX\ttyd-rs-prototype\target\release\ttyd-rs.exe
Size:   3,192,832 bytes
SHA256: 407B9180B62A2787E1AB788E1D188681D469E86182997FA264C44F8150A5626B
```

No prebuilt binary is committed. The hash identifies the exact local validation
artifact; reproducible release packaging and signing remain later-milestone
work.

## Upstream inspection evidence

- Upstream checkout used only for inspection:
  `F:\CODEX\.tmp\ttyd-upstream-readonly`
- Upstream commit:
  `2922cb89f518bae4d0fcf4d757a7419638fc71fc`
- GitHub repository security-advisory API result: no published repository
  advisories
- NVD keyword search for `ttyd`: one record, `CVE-2021-34182`
- CVE/upstream fix evidence: issue 692 and commit `3920608`
- Embedded frontend SHA-256:
  `c879d97e5ac1697475a59dd7166818a560afec9fd3b18c27fe117d48da805aac`

The real Unix PTY was compile-checked but not executed in this Windows-only
environment. TLS, reverse-proxy trust, fuzzing, dependency-audit automation,
and Unix/macOS runtime CI remain explicitly listed as release gaps in
[`compatibility.md`](compatibility.md).
