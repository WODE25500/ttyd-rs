# Unsigned local release packaging

This milestone produces local, unsigned release candidates only. It does not
create a signing key, sign with a repository secret, upload an artifact, or
publish a GitHub release.

## Package contents

The packaging scripts create:

```text
ttyd-rs-0.2.0-<target>/
  bin/ttyd-rs[.exe]
  docs/compatibility.md
  docs/governance.md
  docs/governance/branch-protection-main.json
  docs/release.md
  docs/signing.md
  licenses/LICENSE.ttyd.txt
  licenses/LICENSE.xterm.txt
  BUILD-INFO.json
  LICENSE
  README.md
  THIRD_PARTY_NOTICES.md
ttyd-rs-0.2.0-<target>.zip          # Windows host
ttyd-rs-0.2.0-<target>.tar.gz       # GNU/Linux and other Unix hosts
ttyd-rs-0.2.0-<target>.release.json
SHA256SUMS.txt
```

`BUILD-INFO.json` records the version, target triple, commit, source-date
epoch, binary path, and binary SHA-256. The external release metadata records
the archive SHA-256 and whether an explicit signing hook was run.

## Build an unsigned package

PowerShell on Windows:

```powershell
.\scripts\package-release.ps1 -OutputDirectory F:\CODEX\ttyd-rs-dist
```

Cross-target packaging uses the same explicit target on the build and path:

```powershell
.\scripts\package-release.ps1 `
  -Target x86_64-pc-windows-msvc `
  -OutputDirectory F:\CODEX\ttyd-rs-dist
```

Ubuntu/Unix with GNU tar:

```bash
./scripts/package-release.sh --output-directory /tmp/ttyd-rs-dist
```

The scripts run:

```text
cargo build --release --locked [--target <triple>]
```

They reject a dirty working tree unless the explicit local-development
override `-AllowDirty` / `--allow-dirty` is supplied. That override is never
used by CI.

Output directories must be fresh per package attempt. The scripts refuse to
overwrite an existing archive, metadata file, or checksum file.

## Reproducible build properties

The packaging path is designed for comparison rather than guaranteed
bit-for-bit identity across unrelated operating systems:

- dependency resolution uses committed `Cargo.lock` files and `--locked`;
- CI pins Rust `1.101.0`;
- package content is sorted before archiving;
- timestamps use `SOURCE_DATE_EPOCH`, derived from the commit timestamp;
- GNU tar uses sorted entries, numeric ownership, fixed mtime, and `gzip -n`;
- PowerShell uses fixed ZIP entry timestamps and stable entry ordering;
- every package includes the target, commit, and binary SHA-256.

To check reproducibility on one host, package the same clean commit into two
fresh directories and compare `archive_sha256` in both release metadata files.

```powershell
.\scripts\package-release.ps1 -OutputDirectory F:\tmp\ttyd-rs-a
.\scripts\package-release.ps1 -OutputDirectory F:\tmp\ttyd-rs-b
```

Compiler, linker, C runtime, and archive implementation versions can still
change bytes across runner images. Production release work must validate
reproducibility with a pinned toolchain plus container or VM image.

## Signing hook

The scripts never embed a signing key. Production signing is owner-controlled
and offline: ECDSA P-256 with SHA-256, encrypted PKCS#8 private key, and a
detached DER signature over the exact archive bytes at `<archive>.sig`. The
full algorithm, public-key distribution, custody, rotation, and revocation
decision is in [`signing.md`](signing.md).

The signing command runs before release metadata and checksums are finalized.

PowerShell:

```powershell
$output = 'F:\tmp\ttyd-rs-signed'
$archive = Join-Path $output 'ttyd-rs-0.2.0-x86_64-pc-windows-msvc.zip'
.\scripts\package-release.ps1 `
  -OutputDirectory $output `
  -SignCommand 'C:\Program Files\Git\usr\bin\openssl.exe' `
  -SignArgument @(
    'dgst', '-sha256', '-sign',
    'F:\offline\ttyd-rs-release-p256-2026.private.pem',
    '-out', "$archive.sig"
  )
```

The signing command receives the archive path as its final argument. The
private key stays on the offline signing media, OpenSSL prompts for the
passphrase interactively, and neither key nor passphrase enters the
repository, CI, or logs.

Bash uses the same convention through a signer wrapper:

```bash
./scripts/package-release.sh \
  --output-directory /tmp/ttyd-rs-signed \
  --sign-command /usr/local/bin/openssl-sha256-sign-release
```

The wrapper receives the archive path as its final argument and may invoke,
for example, `openssl dgst -sha256 -sign <private-key> -out "${archive}.sig"
"${archive}"`. The hook must exit nonzero on failure. Checksums and release
metadata are written after the hook returns, so they describe the signed
archive and record `signed: true` with `hook_executed: true`.

The repository contains only the production public key; it contains no
production private key, certificate, timestamp authority, or signature. The
completed local staging ceremony, custody status, and future offline procedure
are in [`signing.md`](signing.md). No release-signing secret may be added to
GitHub Actions.

## Verify a release

`scripts/verify-release.ps1` and `scripts/verify-release.sh` are fail-closed
entry points for the deterministic archives. Both require an explicit
OpenSSL-compatible verifier path, a trusted PEM public key outside the
untrusted release directory, and `<archive>.sig` (or an explicit signature
path). They validate the release manifest, exact `SHA256SUMS.txt` contents,
archive/manifest hashes, manifest/archive binding, clean-tree and signing-hook
metadata, and then invoke:

```text
openssl dgst -sha256 -verify <release-public.pem> -signature <archive.sig> <archive>
```

PowerShell:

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
./scripts/verify-release.sh \
  --release-directory /tmp/ttyd-rs-signed \
  --archive ttyd-rs-0.2.0-x86_64-unknown-linux-gnu.tar.gz \
  --public-key release/keys/ttyd-rs-release-p256-2026.pem \
  --verifier /usr/bin/openssl \
  --signature /tmp/ttyd-rs-signed/ttyd-rs-0.2.0-x86_64-unknown-linux-gnu.tar.gz.sig
```

Missing verifier, key, signature, or malformed metadata is always an error;
an unsigned release is never silently accepted. The P-256 test uses only
temporary generated material and does not create a production key. The
production public key, fingerprint, custody, rotation, revocation, and
Authenticode requirements are in [`signing.md`](signing.md).

## Remaining release requirements

The local P-256 staging ceremony and public-key commit are complete, but these
packages are not production-ready until the owner transfers both encrypted-key
staging copies to separate physical offline devices and creates a separate
offline passphrase recovery record, the protected-main enforcement blocked by
the current GitHub plan is enabled, scheduled runtime-fuzz findings are
reviewed, and dependency/license exceptions have a documented process. Broad
public Windows distribution additionally requires Microsoft-trusted
Authenticode signing and timestamping. The exact remaining security and
compatibility gaps are maintained in [`compatibility.md`](compatibility.md).
