# Repository governance and recurring security

## Branch and merge model

`main` is the sole default branch and contains the complete bootstrap and
release-hardening history. The earlier `prototype/rust-compat` branch was
renamed without rewriting commits, and local tracking was updated to
`origin/main`.

The repository is public at <https://github.com/WODE25500/ttyd-rs>. The merge
policy for `main` is enforced with classic branch protection:

- pull requests only for `main`;
- linear history, with no force-pushes or branch deletion;
- all CI and supply-chain check contexts required before merge;
- dependency and release changes reviewed as code, never auto-merged.

On 2026-12-30, before the repository was made public, GitHub rejected both
classic branch protection and repository rulesets with HTTP 403:

```text
GET /repos/WODE25500/ttyd-rs/branches/main/protection
HTTP 403:
{"message":"Upgrade to GitHub Pro or make this repository public to enable this feature.","documentation_url":"https://docs.github.com/rest/branches/branch-protection#get-branch-protection","status":"403"}

GET /repos/WODE25500/ttyd-rs/rulesets
HTTP 403:
{"message":"Upgrade to GitHub Pro or make this repository public to enable this feature.","documentation_url":"https://docs.github.com/rest/repos/rules#get-all-repository-rulesets","status":"403"}
```

After the owner-authorized public transition, the repository owner applied
the prepared payload:

```text
PUT /repos/WODE25500/ttyd-rs/branches/main/protection
```

The first attempt returned HTTP 422 because the payload included an empty
`dismissal_restrictions` object:

```text
{"message":"Validation Failed","errors":["Only organization repositories can have users and team restrictions"],"documentation_url":"https://docs.github.com/rest/branches/branch-protection#update-branch-protection","status":422}
```

That organization-only field was removed from the final payload, and the
`PUT` then succeeded. The authoritative payload is
[`governance/branch-protection-main.json`](governance/branch-protection-main.json).
Reproduce or update it with:

```text
gh api --method PUT \
  repos/WODE25500/ttyd-rs/branches/main/protection \
  --header "Accept: application/vnd.github+json" \
  --input docs/governance/branch-protection-main.json
```

The active classic protection has `strict` required status checks for all
nine CI contexts, requires a pull request, requires linear history and
conversation resolution, and blocks force-pushes and branch deletion.
`enforce_admins` is false so the repository owner retains break-glass
recovery; normal changes must not bypass the checks. The solo-owner setup
uses zero required approving reviews because GitHub does not count a
self-approval; add a second maintainer and raise the review count when one is
available. `GET /repos/WODE25500/ttyd-rs/rulesets` returns an empty list;
enforcement is the classic protection above.

## Public repository security settings

Verified on 2026-12-30 after the visibility transition:

- GitHub reports `visibility: public`, `private: false`, default branch
  `main`, and repository owner `WODE25500`.
- Vulnerability alerts and Dependabot automated security updates are
  enabled; the open Dependabot alert count is zero.
- Secret scanning and secret scanning push protection are enabled; the open
  secret-scanning alert count is zero.
- Private vulnerability reporting is enabled and is the reporting path linked
  from `SECURITY.md`.
- Secret-scanning non-provider patterns and validity checks remain disabled;
  this milestone did not enable additional paid secret-protection features.
- The default GitHub Actions token permission is `read`, with approval of
  pull-request reviews disabled. Individual workflows retain `contents: read`,
  and the supply-chain job adds only `pull-requests: read`.
- Full-length commit-SHA action pinning is enforced for repository Actions.
- Repository secrets, repository variables, environments, and outside
  collaborators are all zero. There are no tags or releases.

## Dependabot policy

GitHub reports vulnerability alerts and Dependabot security updates as
enabled. `.github/dependabot.yml` checks Cargo updates weekly for both `/` and
`/fuzz` through one `directories` block, and checks GitHub Actions weekly with
bounded open-PR groups.

The Cargo block uses `groups.rust-dependencies.group-by: dependency-name`.
Dependabot therefore opens one PR per dependency and updates the root and
fuzz lockfiles together whenever both manifests require that dependency.
Dependencies that only exist in a development graph, such as
`tokio-tungstenite`, correctly change only the root lockfile.

No automatic merge is configured. Every Dependabot PR must pass the exact
`main` workflow and be reviewed for:

- semantic-version boundary: every `0.x` minor update is treated as breaking;
- GitHub Actions major updates, including Node runtime and input changes;
- advisory, license, and source-policy impact;
- workflow permissions and whether the update changes published artifacts.

Patch/minor updates may be merged only when their checks are complete and
green. Major or behavior-changing updates stay open for deliberate migration.

### Dependency PR resolution on 2026-12-30

- PR
  [#1](https://github.com/WODE25500/ttyd-rs/pull/1) updated
  `actions/checkout` 4.4.0→7.0.1, `actions/cache` 4.3.0→6.1.0,
  `actions/upload-artifact` 4.6.2→7.0.2, and
  `gitleaks/gitleaks-action` 2.3.9→3.0.0. Its original PR run
  [`52632713608`](https://github.com/WODE25500/ttyd-rs/actions/runs/52632713608)
  failed only the secret-scan step because v3.0.0 calls
  `GET /repos/WODE25500/ttyd-rs/pulls/1/commits` and receives HTTP 403 under
  `contents: read`. Main now grants only the supply-chain job
  `pull-requests: read` alongside `contents: read`, and disables PR comments.
  Dependabot recreated the PR; runs `52636397971` (push) and
  `52636405468` (PR) passed all nine jobs, and the update merged as
  `a754395`.
- PR
  [#2](https://github.com/WODE25500/ttyd-rs/pull/2) grouped `base64`, `nix`,
  and `tokio-tungstenite`, but the old separate `/fuzz` block did not update
  `fuzz/Cargo.lock`, so `cargo fetch --locked` failed. After the configuration
  changed, Dependabot confirmed it could not recreate this old entry. The PR
  was closed as superseded, and Dependabot created:
  - PR [#3](https://github.com/WODE25500/ttyd-rs/pull/3), `base64`
    0.22.1→0.23.1, including both lockfiles; push/PR runs `52636397245` and
    `52636408659` passed; merged as `71ae6f1`;
  - PR [#4](https://github.com/WODE25500/ttyd-rs/pull/4), `nix`
    0.28.0→0.32.0, including both lockfiles; push/PR runs `52636414010` and
    `52636420293` passed; merged as `c37ab36`;
  - PR [#5](https://github.com/WODE25500/ttyd-rs/pull/5),
    `tokio-tungstenite` 0.29.0→0.30.0, changing only the root development
    lockfile; Dependabot rebased it after the other merges and push/PR runs
    `52638360706` and `52638366550` passed; merged as `2d86465`.

The `base64` 0.23 update adds a default `simd-unsafe` feature; the follow-up
hardening commit selects `std` only because the project uses Base64 solely for
short, bounded auth tokens. The upgraded direct dependencies are `base64
0.23.1` (scalar `std` engine), `nix 0.32.0`, and `tokio-tungstenite 0.30.0`.
Older transitive pins retained by upstream crates remain in the lockfiles and
passed the advisory and license gates.

No dependency PR is auto-merged.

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
detached ASN.1 DER signature over the exact archive. The public key is
committed at `release/keys/ttyd-rs-release-p256-2026.pem` with SubjectPublicKeyInfo
DER SHA-256 fingerprint
`87c303f689395079b38979c9aa67da9c87f9d76121f6361acd306f9acb5750d5`.
The completed local staging status, custody, distribution, rotation,
revocation, and Authenticode decision is in [`signing.md`](signing.md).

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

The signature is produced by the owner-controlled packaging signing hook
before metadata and checksums are finalized. The 2026 local staging ceremony
was executed on a non-air-gapped Windows workstation with the DPAPI escrow and
byte-verified staging copies documented in [`signing.md`](signing.md). The
repository tests generate temporary P-256 test keys and signatures, then prove
acceptance of a valid package and rejection of a missing signature, missing
key, missing verifier, manifest mismatch, and modified archive. Test keys are
deleted with their temporary directory and never enter the repository.

The owner `WODE25500` is the sole key custodian. The encrypted key, DPAPI
CurrentUser escrow, and two byte-verified staging copies are held in owner-only
local ACL-restricted directories outside this repository. No GitHub Actions
secret or contributor path may sign production releases. The remaining
human-only custody actions are to copy each staging copy to a separate
physical offline device and create a separate offline passphrase recovery
record. Before broad public Windows distribution, the owner must also apply
Microsoft-trusted Authenticode with an RFC 3161 timestamp before archive
signing; archive signatures alone do not satisfy SmartScreen or Windows
application-control policy.
