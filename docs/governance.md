# Repository governance and recurring security

## Branch and merge model

`main` is the sole default branch and contains the complete bootstrap and
release-hardening history. The earlier `prototype/rust-compat` branch was
renamed without rewriting commits, and local tracking was updated to
`origin/main`.

The intended merge policy is:

- pull requests only for `main`;
- linear history, with no force-pushes or branch deletion;
- all CI and supply-chain check contexts required before merge;
- dependency and release changes reviewed as code, never auto-merged.

The repository is currently private on a plan where GitHub rejects both
classic branch protection and repository rulesets. On 2026-12-30 the exact
API responses were:

```text
GET /repos/WODE25500/ttyd-rs/branches/main/protection
HTTP 403:
{"message":"Upgrade to GitHub Pro or make this repository public to enable this feature.","documentation_url":"https://docs.github.com/rest/branches/branch-protection#get-branch-protection","status":"403"}

GET /repos/WODE25500/ttyd-rs/rulesets
HTTP 403:
{"message":"Upgrade to GitHub Pro or make this repository public to enable this feature.","documentation_url":"https://docs.github.com/rest/repos/rules#get-all-repository-rulesets","status":"403"}
```

The exact prepared classic-protection payload is
[`governance/branch-protection-main.json`](governance/branch-protection-main.json).
After the plan enables the feature, apply it without changing repository
visibility:

```text
gh api --method PUT \
  repos/WODE25500/ttyd-rs/branches/main/protection \
  --header "Accept: application/vnd.github+json" \
  --input docs/governance/branch-protection-main.json
```

The payload requires a pull request, linear history, conversation resolution,
all nine actual CI contexts, and blocks force-pushes and deletion.
`enforce_admins` is false so the repository owner retains break-glass
recovery; normal changes should not bypass the checks. The solo-owner setup
uses zero required approving reviews because GitHub does not count a
self-approval; add a second maintainer and raise the review count when one is
available.

## Dependabot policy

GitHub reports vulnerability alerts and Dependabot security updates as
enabled. `.github/dependabot.yml` checks root Cargo dependencies, fuzz Cargo
dependencies, and GitHub Actions weekly with bounded open-PR groups.

No automatic merge is configured. Every Dependabot PR must pass the exact
`main` workflow and be reviewed for:

- semantic-version boundary: every `0.x` minor update is treated as breaking;
- GitHub Actions major updates, including Node runtime and input changes;
- advisory, license, and source-policy impact;
- workflow permissions and whether the update changes published artifacts.

Patch/minor updates may be merged only when their checks are complete and
green. Major or behavior-changing updates stay open for deliberate migration.

### Open dependency PR review on 2026-12-30

Both PR branches were refreshed with current `main` using GitHub's normal
merge-branch operation; no force-push or history rewrite was used.

- PR
  [#1](https://github.com/WODE25500/ttyd-rs/pull/1) proposes
  `actions/checkout` 4.4.0→7.0.1, `actions/cache` 4.3.0→6.1.0,
  `actions/upload-artifact` 4.6.2→7.0.2, and
  `gitleaks/gitleaks-action` 2.3.9→3.0.0. PR run
  [`52632713608`](https://github.com/WODE25500/ttyd-rs/actions/runs/52632713608)
  failed only the secret-scan step: v3.0.0 calls
  `GET /repos/WODE25500/ttyd-rs/pulls/1/commits` and receives HTTP 403 under
  the repository's `contents: read` workflow permission. The other eight PR
  jobs and push-context run `52632704881` passed. It remains open because
  moving four Actions across major versions and adding a `pull-requests: read`
  permission requirement needs an explicit migration review.
- PR
  [#2](https://github.com/WODE25500/ttyd-rs/pull/2) proposes `base64`
  0.22.1→0.23.1, `nix` 0.28.0→0.32.0, and `tokio-tungstenite`
  0.29.0→0.30.0. Both the PR run
  [`52632714679`](https://github.com/WODE25500/ttyd-rs/actions/runs/52632714679)
  and push-context run
  [`52632705490`](https://github.com/WODE25500/ttyd-rs/actions/runs/52632705490)
  failed only at `cargo fetch --locked --manifest-path fuzz/Cargo.toml` because
  `fuzz/Cargo.lock` was not regenerated. The other eight jobs passed. It
  remains open because the update crosses all three `0.x` boundaries and
  `base64` 0.23 enables its `simd-unsafe` feature by default; those changes
  require a focused review and a matching fuzz lock update.

Neither PR is auto-merged.

## Bounded runtime fuzzing

`.github/workflows/runtime-fuzz.yml` runs every Monday at 03:23 UTC and is
available through `workflow_dispatch`, only on `main`. It has `contents: read`
permission and pins:

- `actions/checkout`, `actions/cache`, and `actions/upload-artifact` by commit;
- Rust nightly by date (`2026-12-29`);
- `cargo-fuzz` by version (`0.13.2`).

Each of `protocol`, `auth`, and `cli` runs for exactly 20 seconds with a
5-second per-input timeout and 2 GiB RSS limit. A crash fails the job after
all three targets run, and the workflow preserves the corpus and crash
artifacts as a GitHub Actions artifact for 14 days. It does not publish any
package, release, or registry entry.

Manual reproduction:

```text
gh workflow run runtime-fuzz.yml \
  --repo WODE25500/ttyd-rs --ref main
gh run list --repo WODE25500/ttyd-rs \
  --workflow runtime-fuzz.yml --limit 5
```

## Release signature verification and signing decision

Production signing is fixed as ECDSA P-256 (`prime256v1`) with SHA-256 using
OpenSSL, an encrypted PKCS#8 private key, an SPKI PEM public key, and a
detached ASN.1 DER signature over the exact archive. The planned public key
path is `release/keys/ttyd-rs-release-p256-2026.pem`; the full ceremony,
custody, distribution, rotation, revocation, and Authenticode decision is in
[`signing.md`](signing.md).

`scripts/verify-release.ps1` and `scripts/verify-release.sh` fail unless the
caller supplies:

- the release directory and archive filename;
- an explicit OpenSSL-compatible verifier executable;
- a trusted PEM public key outside the untrusted release directory;
- a detached signature file (default: `<archive>.sig`).

Before invoking OpenSSL, they validate the exact `schema: 1` release manifest,
clean-tree/commit metadata, the two-entry `SHA256SUMS.txt`, the actual archive
and manifest hashes, and the manifest/archive hash binding. They also require
the manifest to record an executed signing hook (`signed: true`,
`hook_executed: true`). Any missing verifier, key, signature, malformed
manifest, checksum mismatch, or OpenSSL verification failure is fatal.

Windows:

```powershell
.\scripts\verify-release.ps1 `
  -ReleaseDirectory F:\tmp\ttyd-rs-signed `
  -ArchiveName ttyd-rs-0.2.0-x86_64-pc-windows-msvc.zip `
  -PublicKey .\release\keys\ttyd-rs-release-p256-2026.pem `
  -Verifier 'C:\Program Files\Git\usr\bin\openssl.exe' `
  -Signature F:\tmp\ttyd-rs-signed\ttyd-rs-0.2.0-x86_64-pc-windows-msvc.zip.sig
```

Linux:

```bash
scripts/verify-release.sh \
  --release-directory /tmp/ttyd-rs-signed \
  --archive ttyd-rs-0.2.0-x86_64-unknown-linux-gnu.tar.gz \
  --public-key release/keys/ttyd-rs-release-p256-2026.pem \
  --verifier /usr/bin/openssl \
  --signature /tmp/ttyd-rs-signed/ttyd-rs-0.2.0-x86_64-unknown-linux-gnu.tar.gz.sig
```

The signature is produced by the owner-controlled offline packaging signing
hook before metadata and checksums are finalized. The repository tests generate
temporary P-256 test keys and signatures, then prove acceptance of a valid
package and rejection of a missing signature, missing key, missing verifier,
manifest mismatch, and modified archive. Test keys are deleted with their
temporary directory and never enter the repository.

The owner `WODE25500` is the sole key custodian. The encrypted key is kept on
two separate offline media, the passphrase is stored separately, and the
public key plus fingerprint are committed through a reviewed change. No
GitHub Actions secret or contributor path may sign production releases.
Encrypted offline PKCS#8 custody is proportional to this project's size and
avoids a network-exposed signing service.

No production private key has been generated. The remaining human-only
signing action is to execute the offline P-256 ceremony in
[`signing.md`](signing.md), protect the ciphertext/passphrase, and commit only
the public key and fingerprint. Before broad public Windows distribution, the
owner must also apply Microsoft-trusted Authenticode with an RFC 3161
timestamp before archive signing; archive signatures alone do not satisfy
SmartScreen or Windows application-control policy.
