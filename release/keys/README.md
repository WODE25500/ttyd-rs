# Release public keys

This directory is reserved for reviewed production **public** keys. Private
keys, passphrases, and encrypted private-key backups must never be committed
here or anywhere else in the repository.

The planned production key is `ttyd-rs-release-p256-2026.pem`. It is not yet
present because the owner has not run the offline ceremony documented in
[`docs/signing.md`](../../docs/signing.md). After that ceremony, commit only
the public key and update the key identifier, status, and SHA-256 fingerprint
in `docs/signing.md`.
