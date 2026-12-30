# Production signing and key custody

Decision date: 2026-12-30

Status: design decided; the production private key has not been generated.

Simplified Chinese translation: [signing.zh-CN.md](signing.zh-CN.md).
This English document is authoritative; if the translation differs, use this
source.

## Decision

ttyd-rs release archives will be signed with ECDSA P-256 (`prime256v1`) and
SHA-256, using the OpenSSL-compatible detached-signature format already
accepted by [`scripts/verify-release.ps1`](../scripts/verify-release.ps1) and
[`scripts/verify-release.sh`](../scripts/verify-release.sh).

| Property | Decision |
| --- | --- |
| Signed object | Exact release archive bytes. `release.json` and `SHA256SUMS.txt` are validated against the archive before the signature check. |
| Algorithm | ECDSA on NIST P-256 (`prime256v1`) with SHA-256. |
| Signature encoding | ASN.1 DER, produced by `openssl dgst -sha256 -sign`. |
| Private-key format | Encrypted PKCS#8 PEM using AES-256-CBC; the passphrase is entered interactively and is never a command-line argument. |
| Public-key format | SubjectPublicKeyInfo PEM; safe to commit after the offline ceremony. |
| Key identifier | `ttyd-rs-release-p256-2026` |
| Planned public-key path | `release/keys/ttyd-rs-release-p256-2026.pem` |
| Signing authority | Repository owner `WODE25500` only, on an offline signing workstation. |
| Private-key custody | Two separate offline hardware-encrypted or write-once media; passphrase in the owner's password manager plus a sealed offline recovery record. |
| Planned lifetime | Through 2028-12-31, or sooner on custody-device replacement, compromise, or loss. |
| Rotation/revocation | Versioned key IDs; status and revocation list in this document plus a public security advisory/release notice. |
| Verifier | OpenSSL 3.0 or later; release validation is performed with OpenSSL 3.5.7 on Windows and the Ubuntu OpenSSL 3 package. |
| Windows distribution | P-256 archive signature now; Microsoft-trusted Authenticode plus RFC 3161 timestamp required before broad public distribution. |

P-256 is supported by OpenSSL on Windows, Linux, and macOS without adding a
custom signature format or changing the existing `dgst -sha256` verification
command. The key is compact, standards-based, and practical to generate,
back up, rotate, and verify for a small project. ECDSA signature bytes are
randomized, but reproducibility applies to the unsigned archive; the detached
signature remains independently verifiable.

A dedicated network-connected HSM/KMS is not selected for this milestone. A
single-owner project with no CI signing path is better served by offline
encrypted-key custody, which removes the private key from GitHub, build
runners, and network services entirely.

The signature covers the exact archive. The release metadata and checksum
manifest are auxiliary files that the verifier cross-checks; authoritative
build identity inside the signed object is `BUILD-INFO.json`. A different
archive cannot satisfy the signature.

## Public-key distribution and trust root

After the offline ceremony, only the public key is committed to
`release/keys/ttyd-rs-release-p256-2026.pem` through a reviewed change. The
same change records the key identifier, creation date, status, and SHA-256
fingerprint of the SubjectPublicKeyInfo DER encoding in this document.

Release notes must repeat the key identifier and full public-key fingerprint.
Verifiers must obtain the key from a trusted checkout of this repository or
from the public release/trust page, never from the untrusted release archive
or its extraction directory. The release archive does not ship its own trust
anchor.

The repository is currently private. Before any public binary release, the
public key and revocation record must be made available through the eventual
public repository or an equivalent public trust page. Making the repository
public is a separate owner decision.

## Offline generation ceremony

These commands are documentation for the owner. They must be run only on an
offline workstation, with the OpenSSL prompts answered directly by the owner.
Do not paste a passphrase into a command line, shell history, CI variable,
repository secret, or log.

1. Prepare a network-disabled workstation with OpenSSL 3.0 or later, a clean
   low-privilege OS account, and two separate offline storage media. Set
   restrictive permissions on the working directory (`umask 077` on Unix or
   an owner-only ACL on Windows).
2. Generate the encrypted PKCS#8 private key. OpenSSL prompts for the
   passphrase twice:

   ```text
   openssl genpkey -algorithm EC \
     -pkeyopt ec_paramgen_curve:P-256 \
     -aes-256-cbc \
     -out ttyd-rs-release-p256-2026.private.pem
   ```

3. Export and validate the public key:

   ```text
   openssl pkey -in ttyd-rs-release-p256-2026.private.pem \
     -pubout -out ttyd-rs-release-p256-2026.pem
   openssl pkey -in ttyd-rs-release-p256-2026.private.pem -check -noout
   ```

4. Compute the public-key fingerprint and record it for the reviewed public-key
   commit:

   ```text
   openssl pkey -pubin -in ttyd-rs-release-p256-2026.pem \
     -outform DER -out ttyd-rs-release-p256-2026.der
   openssl dgst -sha256 ttyd-rs-release-p256-2026.der
   ```

5. Copy only the encrypted private key to two offline, hardware-encrypted or
   write-once media kept in separate secure locations. Keep the passphrase in
   the owner's password manager and a sealed offline recovery record, separate
   from both media. Never store the plaintext private key.
6. Return online with only `ttyd-rs-release-p256-2026.pem`, the public-key
   fingerprint, and the custody/date record. Commit the public key through a
   reviewed change; never copy the private key or passphrase into the
   repository, GitHub Actions, chat, or build logs.

No production key is generated by this repository, CI, or its tests. The
release-verifier test generates a temporary P-256 key in a temporary directory
and removes it when the test finishes.

## Release signing procedure

The owner signs on the offline workstation after building the clean release
commit with the pinned Rust toolchain. The packaging script's signing hook
must run before release metadata and checksums are finalized:

```text
openssl dgst -sha256 \
  -sign <offline-path>/ttyd-rs-release-p256-2026.private.pem \
  -out <release-archive>.sig \
  <release-archive>
```

Enter the passphrase interactively when prompted. Move only the archive,
release manifest, checksums, detached `.sig`, and public-key metadata online.
Verify the transferred files before uploading:

```powershell
.\scripts\verify-release.ps1 `
  -ReleaseDirectory F:\tmp\ttyd-rs-signed `
  -ArchiveName ttyd-rs-0.2.0-x86_64-pc-windows-msvc.zip `
  -PublicKey .\release\keys\ttyd-rs-release-p256-2026.pem `
  -Verifier 'C:\Program Files\Git\usr\bin\openssl.exe' `
  -Signature F:\tmp\ttyd-rs-signed\ttyd-rs-0.2.0-x86_64-pc-windows-msvc.zip.sig
```

```bash
./scripts/verify-release.sh \
  --release-directory /tmp/ttyd-rs-signed \
  --archive ttyd-rs-0.2.0-x86_64-unknown-linux-gnu.tar.gz \
  --public-key release/keys/ttyd-rs-release-p256-2026.pem \
  --verifier /usr/bin/openssl \
  --signature /tmp/ttyd-rs-signed/ttyd-rs-0.2.0-x86_64-unknown-linux-gnu.tar.gz.sig
```

The verifier fails on a missing verifier, public key, signature, malformed
manifest, checksum mismatch, or signature failure. CI never holds the private
key and must not publish an unsigned artifact as a release.

## Ownership and access boundary

The owner `WODE25500` is the sole production signer and custody holder. The
repository stores only the public key and this procedure. There is no release
signing secret in GitHub Actions, no contributor signing path, and no
automated release job with private-key access.

## Rotation and compromise response

The planned active key is valid through 2028-12-31, or until the owner
replaces the custody device, whichever comes first.

- **Routine rotation:** generate a replacement key with a new identifier
  (for example `ttyd-rs-release-p256-2028`) offline, commit its public key and
  fingerprint, and record the cutover date. Retain the retired public key for
  verifying old releases.
- **Compromise or loss:** stop releases immediately, mark the key `revoked` in
  this document, publish a GitHub security advisory or public revocation
  notice, and generate a replacement key. Re-sign any still-distributable
  artifacts with the replacement key and preserve the revocation record.
- **Trust revocation channel:** raw detached P-256 keys have no CRL or OCSP
  responder. The authoritative revocation list is this document in the
  public repository at verification time, together with the release notes and
  GitHub security advisory.

## Windows Authenticode

The OpenSSL archive signature proves release provenance and integrity but does
not authenticate the Windows PE executable to SmartScreen or enterprise
application-control policies. Before broad public Windows distribution, the
owner must additionally sign `ttyd-rs.exe` with a Microsoft-trusted
Authenticode certificate or cloud-signing identity, apply an RFC 3161
timestamp, and verify it with `signtool verify /pa /all`.

Authenticode is a separate identity and signing step before archive creation,
then the P-256 archive signature is applied. It is not required for a
controlled private deployment, but it is required before broad public
distribution of Windows binaries.

## Human-only release steps

No production signing key exists yet. The remaining human-only signing action
is:

1. perform the offline P-256 ceremony above, protect the encrypted private key
   and passphrase, and commit only the public key, key identifier, and
   fingerprint through a reviewed change.

Before broad public Windows distribution, additionally obtain and use a
Microsoft-trusted Authenticode identity and timestamp. Enabling protected-main
rules remains a separate GitHub account-plan prerequisite and is not waived by
this signing decision.
