# Validation evidence

Validation date: 2026-12-30

Implementation: `ttyd-rs 0.2.0`

Repository: private `WODE25500/ttyd-rs`

Default branch: `main`

## Environment

- OS: Windows 11 Pro for Workstations, 10.0.26100.0
- Rust: `rustc 1.101.0 (4fe83d837 2026-12-22)`
- Cargo: `1.101.0 (5b7f47922 2026-12-16)`
- OpenSSL: `3.5.7` (Git for Windows)
- gitleaks: `8.30.1`
- Git: `2.55.0.windows.3`
- `cargo-audit 0.22.1` and `cargo-deny 0.22.3` locally; `cargo-fuzz 0.13.2`
  and Rust `nightly-2026-12-29` in the GitHub Ubuntu fuzz job
- Portable Zig `0.17.1` as the Windows-host C compiler for the Linux
  cross-target compile check

## Local gates

All Rust commands ran from `F:\CODEX\ttyd-rs-prototype` against a clean
worktree after release-hardening commit `900cf87`. Commits after that point
only update this validation record; they do not change code or packages.

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --locked --all-targets --all-features -- -D warnings` | Passed |
| `cargo test --locked --all-targets -- --test-threads=1` | Passed: 45 tests, 0 failures |
| `cargo build --release --locked` | Passed |
| Linux `cargo check --locked --all-targets --target x86_64-unknown-linux-gnu` | Passed with the Zig C wrapper |
| `cargo check --locked --manifest-path fuzz/Cargo.toml --bins` | Passed; all three fuzz targets compile |
| `cargo audit --file Cargo.lock --deny warnings` | Passed: 186 dependencies, 1,711 advisories loaded |
| `cargo audit --file fuzz/Cargo.lock --deny warnings` | Passed: 158 dependencies |
| `cargo deny --offline --all-features check` | Passed: advisories, bans, licenses, sources |
| `cargo deny --offline --all-features --manifest-path fuzz/Cargo.toml check` | Passed |
| PowerShell and Bash script syntax checks | Passed |
| gitleaks history scan (`--log-opts --all`, 12 commits) | Passed: no leaks |
| gitleaks export scan of 46 tracked/non-ignored files | Passed: no leaks |

The 45 tests are:

- 3 library unit tests;
- 7 Host/Origin and proxy-identity policy tests;
- 4 credential/trusted-proxy configuration tests;
- 11 CLI/config policy tests;
- 4 injectable-clock rate-limit tests;
- 1 release-verifier test with generated test signing material;
- 15 HTTP/TLS/WSS/WebSocket/PTY/ConPTY/binary integration tests.

The release binary was:

```text
Path:   F:\CODEX\ttyd-rs-prototype\target\release\ttyd-rs.exe
Size:   5,860,864 bytes
SHA256: 4F0A26BCA7707DE074ED9D293CCBDA02C30465245A643A5CD76D2634A1815335
```

## Release verification and packaging

Two fresh, clean-tree Windows packages were created with a temporary RSA-2048
test key outside the release directories. The PowerShell packaging hook
produced detached OpenSSL SHA-256 signatures before metadata and checksums
were finalized. Both archives and checksum manifests were identical:

```text
Archive: ttyd-rs-0.2.0-x86_64-pc-windows-msvc.zip
Run A:   0a3383e8160f90e802201e2b14728a3123d77ae6a3e2f361c8f1aec830fd4743
Run B:   0a3383e8160f90e802201e2b14728a3123d77ae6a3e2f361c8f1aec830fd4743
```

`scripts/verify-release.ps1` and `scripts/verify-release.sh` both verified the
package with the public key and OpenSSL 3.5.7. The automated Rust test uses a
temporary key/signature pair and proves that the verifier rejects:

- a missing detached signature;
- a missing public key;
- a missing verifier executable;
- a key placed inside the untrusted release directory;
- a manifest hash that disagrees with the archive even after checksums are
  recomputed;
- a modified archive.

No private signing key, public key, or signature was committed, pushed,
printed, or uploaded.

## Remote CI evidence

The pushed `main` commit `7772262c8e74e9f3be6d0920997461891f9e3128` completed
GitHub Actions run
[`52632391123`](https://github.com/WODE25500/ttyd-rs/actions/runs/52632391123)
with `success`. All nine jobs completed successfully:

- `lint (ubuntu-latest)`
- `lint (windows-latest)`
- `lint (macos-latest)`
- `Linux real PTY runtime smoke (ubuntu-latest)`
- `Windows ConPTY runtime smoke (windows-latest)`
- `macOS compile-only coverage (macos-latest)`
- `dependency, fuzz-compile, and secret gates`
- `linux-x86_64 artifact`
- `windows-x86_64 artifact`

The earlier post-rename run
[`52631347170`](https://github.com/WODE25500/ttyd-rs/actions/runs/52631347170)
on `174741e` also completed with all nine jobs successful.

## Bounded runtime-fuzz evidence

Manual dispatch run
[`52632396694`](https://github.com/WODE25500/ttyd-rs/actions/runs/52632396694)
completed with `success` on `main`. It installed `nightly-2026-12-29` and
`cargo-fuzz 0.13.2`, ran each target with a fixed 20-second budget, and
uploaded artifact `runtime-fuzz-52632396694` (342,683 bytes, expires
2027-01-12):

```text
protocol: 1,342,123 executions, 3,587 new units, 545 MiB peak RSS
auth:     1,600,136 executions,   868 new units, 506 MiB peak RSS
cli:         72,482 executions,   444 new units, 403 MiB peak RSS
```

No crash artifact was produced. This was a bounded regression pass, not a
long-running fuzzing campaign.

## Repository governance checks

- GitHub reports `main` as the repository default branch, and local
  `origin/main` tracks it.
- Dependabot alerts and automated security fixes are enabled; the open alert
  query returned `[]`.
- Dependabot PR #1 and #2 were refreshed against `main` and completed their
  checks; both remain open at `failure` solely because of the supply-chain
  jobs documented in [`governance.md`](governance.md#open-dependency-pr-review-on-2026-12-30).
- Repository actions default workflow permissions are `read`, and no
  repository secrets or variables are configured.
- No tags or releases exist.
- GitHub API reads for branch protection and rulesets returned HTTP 403:
  `Upgrade to GitHub Pro or make this repository public to enable this feature.`
  The exact response, prepared payload, and apply command are in
  [`governance.md`](governance.md).

The private-repository plan limit means protected-main enforcement is not
active. This is recorded as a release gap and was not bypassed by making the
repository public or by granting broader permissions.

## Browser and PTY/ConPTY evidence

The terminal/WebSocket implementation was not changed in the governance-only
follow-up. The full local 45-test suite, including real Windows ConPTY and
terminal integration tests, passed again; Ubuntu and Windows runtime CI also
passed on both verified `main` commits.

The earlier isolated headless-Chrome checks on the same release binary
established:

- `https://localhost:19081/secure/` negotiated HTTP/2 and upgraded to
  `wss://localhost:19081/secure/ws`, accepted Basic auth, ran a PowerShell
  command, and rendered `FINAL_TLS_BROWSER_OK`;
- plaintext `http://127.0.0.1:19080/terminal/` connected to
  `ws://127.0.0.1:19080/terminal/ws`, ran a PowerShell command, and rendered
  `FINAL_PLAIN_BROWSER_OK`;
- no HTTP 4xx/5xx responses or browser log errors were observed.

The local screenshot is outside the repository at
`F:\CODEX\.tmp\ttyd-rs-tls-browser\tls-terminal.png`.

## Unavailable or unexecuted checks

- `cargo-fuzz` runtime execution was performed on the Ubuntu GitHub Actions
  runner; local Windows does not claim runtime libFuzzer coverage.
- Branch protection/ruleset enforcement could not be activated because the
  private repository's GitHub plan returns HTTP 403. The prepared exact
  configuration is not represented as active.
- The browser smoke was not repeated after the governance-only documentation
  changes; the terminal and protocol code are unchanged from the verified
  browser run and current local/remote PTY tests.

No skipped, queued, cancelled, unavailable, or unexecuted check is represented
as passed.
