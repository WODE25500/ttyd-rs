# Validation evidence

Validation date: 2026-12-30

Implementation: `ttyd-rs 0.2.0`

Repository: <https://github.com/WODE25500/ttyd-rs> (public since 2026-12-30;
private during the original local hardening work)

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
worktree at implementation commit
`ce43b140a6c54b73f5c404d3a1ffcf38b16f9350`. Subsequent commits only update
this validation record and do not change code or packages.

| Command/check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --locked --all-targets --all-features -- -D warnings` | Passed |
| `cargo test --locked --all-targets -- --test-threads=1` | Passed: 45 tests, 0 failures |
| `cargo build --release --locked` | Passed |
| Linux `cargo check --locked --all-targets --target x86_64-unknown-linux-gnu` | Passed with the Zig cross C wrapper |
| `cargo check --locked --manifest-path fuzz/Cargo.toml --bins` | Passed; all three fuzz targets compile |
| `cargo audit --file Cargo.lock --deny warnings` | Passed: 200 dependencies, 1,711 advisories loaded |
| `cargo audit --file fuzz/Cargo.lock --deny warnings` | Passed: 161 dependencies |
| `cargo deny --offline --all-features check` | Passed |
| `cargo deny --offline --all-features --manifest-path fuzz/Cargo.toml check` | Passed |
| `cargo tree --locked -e features -i base64@0.23.1` | Only `alloc`/`std`; `simd-unsafe` absent |
| PowerShell and Bash script syntax checks | Passed |
| Dependabot YAML validation against SchemaStore schema | Passed |
| gitleaks history scan (`--log-opts --all`) | Passed: no leaks |
| gitleaks tracked-file export scan (48 files) | Passed: no leaks; no tracked key/credential files |

The 45 tests are:

- 3 library unit tests;
- 7 Host/Origin and proxy-identity policy tests;
- 4 credential/trusted-proxy configuration tests;
- 11 CLI/config policy tests;
- 4 injectable-clock rate-limit tests;
- 1 P-256 release-verifier test with generated temporary signing material;
- 15 HTTP/TLS/WSS/WebSocket/PTY/ConPTY/binary integration tests.

The release binary was:

```text
Path:   F:\CODEX\ttyd-rs-prototype\target\release\ttyd-rs.exe
Size:   5,862,400 bytes
SHA256: AE4212D7CA9AC512B247C422462E6869A7568B9D7883B438C076E4AD582C2D24
```

## Release verification and packaging

Two fresh clean-tree Windows packages were created at commit
`ce43b140a6c54b73f5c404d3a1ffcf38b16f9350` using a temporary ECDSA P-256 test
key outside the release directories. The PowerShell packaging hook produced
detached OpenSSL SHA-256 signatures before metadata and checksums were
finalized. Both archives and checksum manifests were identical:

```text
Archive: ttyd-rs-0.2.0-x86_64-pc-windows-msvc.zip
Run A:   8c5d08b5b6b53028c0bea5b158836a6391edb87bca67438b334d22972206780c
Run B:   8c5d08b5b6b53028c0bea5b158836a6391edb87bca67438b334d22972206780c
```

`scripts/verify-release.ps1` and `scripts/verify-release.sh` both verified the
P-256 package with OpenSSL 3.5.7. The automated Rust test uses a temporary
P-256 key/signature pair and proves that the verifier rejects:

- a missing detached signature;
- a missing public key;
- a missing verifier executable;
- a key placed inside the untrusted release directory;
- a manifest hash that disagrees with the archive even after checksums are
  recomputed;
- a modified archive.

The temporary P-256 test package above was not signed with a production key.
On 2026-12-30 the local production staging ceremony created the encrypted
P-256 private key and DPAPI escrow outside the repository and committed only
the public key (`release/keys/ttyd-rs-release-p256-2026.pem`, fingerprint
`87c303f689395079b38979c9aa67da9c87f9d76121f6361acd306f9acb5750d5`). No
production private key, passphrase, or encrypted backup is in the repository;
physical offline media copies and an offline passphrase recovery record remain
owner actions in [`signing.md`](signing.md).

## Remote CI evidence

The final implementation commit
`ce43b140a6c54b73f5c404d3a1ffcf38b16f9350` completed GitHub Actions run
[`52640120087`](https://github.com/WODE25500/ttyd-rs/actions/runs/52640120087)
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

## Bounded runtime-fuzz evidence

Manual dispatch run
[`52640127458`](https://github.com/WODE25500/ttyd-rs/actions/runs/52640127458)
completed with `success` on `ce43b14` after the Actions and Cargo upgrades.
It installed `nightly-2026-12-29` and `cargo-fuzz 0.13.2`, ran each target for
20 seconds, and uploaded artifact `runtime-fuzz-52640127458` (330,727 bytes,
expires 2027-01-12):

```text
protocol:   988,029 executions, 3,148 new units, 511 MiB peak RSS
auth:     1,008,589 executions,   859 new units, 494 MiB peak RSS
cli:         55,221 executions,   345 new units, 395 MiB peak RSS
```

No crash artifact was produced. This was a bounded regression pass, not a
long-running fuzzing campaign.

## Dependency and PR resolution

- PR [#1](https://github.com/WODE25500/ttyd-rs/pull/1) was recreated after
  granting only the supply-chain job `pull-requests: read`, passed both full
  runs, and merged as `a754395`.
- PR [#2](https://github.com/WODE25500/ttyd-rs/pull/2) was closed as
  superseded after Dependabot confirmed the old grouped `/fuzz` entry could
  not be recreated.
- PR [#3](https://github.com/WODE25500/ttyd-rs/pull/3) (`base64 0.23.1`,
  both lockfiles), [#4](https://github.com/WODE25500/ttyd-rs/pull/4)
  (`nix 0.32.0`, both lockfiles), and
  [#5](https://github.com/WODE25500/ttyd-rs/pull/5)
  (`tokio-tungstenite 0.30.0`, root development lockfile) all passed both
  push and PR CI runs and merged as `71ae6f1`, `c37ab36`, and `2d86465`.
- `base64 0.23.1` now uses the scalar `std` engine only; the new default
  `simd-unsafe` feature is disabled in commit `8759f54`. Upstream transitive
  pins such as `base64 0.22.1`, `nix 0.28.0`, and `tokio-tungstenite 0.29.0`
  remain where `axum` or `portable-pty` require them and pass all audits.

## Repository governance checks

Verified on 2026-12-30 after the owner-authorized public transition:

- GitHub reports public visibility, `main` as the default branch, and local
  `origin/main` agrees with the branch head.
- Classic branch protection for `main` is active: pull requests are required,
  all nine CI contexts are required with strict branch freshness, linear
  history and conversation resolution are required, and force-pushes and
  deletion are blocked.
- `enforce_admins` is false so the repository owner retains documented
  break-glass recovery; `required_approving_review_count` is 0 because there
  is no second maintainer to approve a solo-owner pull request.
- The prepared payload had to be corrected for a user-owned repository: the
  first `PUT` returned HTTP 422 for an organization-only
  `dismissal_restrictions` field. Removing that field made the `PUT` succeed;
  the verified payload is
  [`governance/branch-protection-main.json`](governance/branch-protection-main.json).
- Dependabot vulnerability alerts and automated security updates are enabled;
  the open Dependabot alert count is zero.
- Secret scanning and push protection are enabled, private vulnerability
  reporting is enabled, and the open secret-scanning alert count is zero.
  Non-provider patterns and validity checks remain disabled rather than
  enabling additional paid features.
- Repository actions default workflow permissions remain `read`; only the
  supply-chain job has the additional `pull-requests: read` permission needed
  by gitleaks v3, and PR commenting is disabled. Full-length commit-SHA
  action pinning is required.
- Repository secrets, repository variables, environments, and outside
  collaborators are all zero. No tags or releases exist.

## Public-release preflight evidence

Before changing visibility, commit `bdab183` added the explicit independent
experimental-project disclaimer to `README.md`, added `SECURITY.md` and
issue-reporting guidance, preserved the xterm.js MIT notice, and included it
in release packages. The exact clean tree had 52 files, and gitleaks 8.30.1
(the downloaded release zip matched official SHA-256
`d29144deff3a68aa93ced33dddf84b7fdc26070add4aa0f4513094c8332afc4e`)
reported no findings under the repository policy across all 30 commits and the
exported current tree. Running the default rule set directly also produced
only the known deterministic test token, minified xterm.js `FourKeyMap`, and
historical-prose `key rotation,` false positives already covered by
`.gitleaks.toml`; no private-key PEM block, credential file, or production
private key was present.

## Public CI transition evidence

The preflight push created workflow run
[`52657474783`](https://github.com/WODE25500/ttyd-rs/actions/runs/52657474783)
for `bdab183` while the repository was still private. Attempt 1 failed all
three lint jobs before any steps executed because GitHub reported an account
billing/spending-limit block; downstream jobs were skipped.

After the owner-authorized visibility change, run attempt 2 was started and
completed with `success`. All nine jobs completed successfully:

- `lint (ubuntu-latest)`
- `lint (windows-latest)`
- `lint (macos-latest)`
- `Linux real PTY runtime smoke (ubuntu-latest)`
- `Windows ConPTY runtime smoke (windows-latest)`
- `macOS compile-only coverage (macos-latest)`
- `dependency, fuzz-compile, and secret gates`
- `linux-x86_64 artifact`
- `windows-x86_64 artifact`

This confirms that the prior account billing/spending-limit block did not
prevent these standard GitHub-hosted runner jobs once the repository was
public; attempt 1 remains recorded as failed rather than rewritten.

## Browser and PTY/ConPTY evidence

The terminal/WebSocket source was not changed in this task. The full 45-test
local suite, including real Windows ConPTY and terminal integration tests,
passed with the upgraded dependencies, and the Ubuntu and Windows runtime CI
jobs passed.

The earlier isolated headless-Chrome checks (predating these dependency
updates) established:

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

- The production P-256 key was generated in a local staging ceremony on a
  non-air-gapped workstation. Physical air-gapped backup copies and an offline
  passphrase recovery record have not been created; these remain owner actions
  in [`signing.md`](signing.md).
- Microsoft-trusted Authenticode signing and RFC 3161 timestamping have not
  been performed. They are required before broad public Windows distribution.
- SignPath Foundation sponsorship has not been submitted or accepted. The
  factual application dossier is at
  `F:\CODEX\ttyd-rs-signpath-application.md`; it records the missing release
  and reputation evidence that may affect eligibility.
- Runtime libFuzzer execution was performed on the Ubuntu GitHub Actions
  runner; local Windows does not claim runtime fuzz coverage.
- The browser smoke was not repeated after the dependency and documentation
  updates; it is not represented as evidence for the updated binary.

No skipped, queued, cancelled, unavailable, or unexecuted check is represented
as passed.
