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
  docs/release.md
  licenses/LICENSE.ttyd.txt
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

The scripts never embed a signing key. A trusted local operator or CI secret
boundary may append its own executable:

PowerShell:

```powershell
.\scripts\package-release.ps1 `
  -OutputDirectory F:\tmp\ttyd-rs-signed `
  -SignCommand 'C:\Program Files\YourSigner\sign-tool.exe' `
  -SignArgument @('sign', '--policy', 'release-policy.json')
```

Bash:

```bash
./scripts/package-release.sh \
  --output-directory /tmp/ttyd-rs-signed \
  --sign-command /usr/local/bin/cosign-sign-release
```

The archive path is appended as the final argument to the signing command.
The hook must exit nonzero on failure. Checksums and release metadata are
written after the hook returns, so they describe the signed archive.

The repository intentionally provides no fake key, certificate, timestamp
authority, or signature. Public release still requires:

- a production signing identity and key held outside this repository;
- an HSM, cloud KMS, or isolated CI secret store;
- timestamping and certificate-chain requirements where applicable;
- independent signature verification after packaging;
- documented key rotation, revocation, and incident response;
- a protected release job and immutable artifact retention policy.

## Remaining release requirements

These packages are not production-ready until CI has exercised Windows,
Ubuntu, and macOS, runtime fuzzing has been scheduled, dependency and license
gates have a reviewed exception process, and the signed artifacts have an
independent verification step. The exact remaining security and compatibility
gaps are maintained in [`compatibility.md`](compatibility.md).
