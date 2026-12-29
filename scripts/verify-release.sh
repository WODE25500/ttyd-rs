#!/usr/bin/env bash
set -euo pipefail

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

usage() {
  cat <<'EOF'
Usage: scripts/verify-release.sh \
  --release-directory DIR \
  --archive ARCHIVE_NAME \
  --public-key PEM_FILE \
  --verifier OPENSSL_BIN \
  [--signature SIGNATURE_FILE]

Verifies a ttyd-rs release manifest, SHA256SUMS.txt, and detached
OpenSSL-compatible SHA-256 signature. The signature defaults to
ARCHIVE_NAME.sig beside the archive.
EOF
}

release_directory=""
archive_name=""
public_key=""
verifier=""
signature=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --release-directory)
      [[ $# -ge 2 ]] || die "--release-directory requires a value"
      release_directory="$2"
      shift 2
      ;;
    --archive)
      [[ $# -ge 2 ]] || die "--archive requires a value"
      archive_name="$2"
      shift 2
      ;;
    --public-key)
      [[ $# -ge 2 ]] || die "--public-key requires a value"
      public_key="$2"
      shift 2
      ;;
    --verifier)
      [[ $# -ge 2 ]] || die "--verifier requires a value"
      verifier="$2"
      shift 2
      ;;
    --signature)
      [[ $# -ge 2 ]] || die "--signature requires a value"
      signature="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      die "unknown argument: $1"
      ;;
  esac
done

[[ -n "$release_directory" ]] || die "--release-directory is required"
[[ -n "$archive_name" ]] || die "--archive is required"
[[ -n "$public_key" ]] || die "--public-key is required"
[[ -n "$verifier" ]] || die "--verifier is required"

[[ -d "$release_directory" ]] || die "release directory does not exist"
release_root="$(cd "$release_directory" && pwd)"
[[ "$archive_name" != */* && "$archive_name" != *\\* && "$archive_name" != "." && "$archive_name" != ".." ]] ||
  die "archive name must be a file name without a path"

if [[ "$archive_name" == *.tar.gz ]]; then
  package_name="${archive_name%.tar.gz}"
elif [[ "$archive_name" == *.zip ]]; then
  package_name="${archive_name%.zip}"
else
  die "archive name must end in .zip or .tar.gz"
fi
[[ -n "$package_name" ]] || die "archive name has no package name"

archive_path="${release_root}/${archive_name}"
metadata_name="${package_name}.release.json"
metadata_path="${release_root}/${metadata_name}"
checksums_path="${release_root}/SHA256SUMS.txt"
[[ -f "$archive_path" ]] || die "release archive does not exist"
[[ -f "$metadata_path" ]] || die "release manifest does not exist"
[[ -f "$checksums_path" ]] || die "checksum manifest does not exist"
[[ -f "$public_key" ]] || die "public key does not exist"

if [[ -z "$signature" ]]; then
  signature="${archive_path}.sig"
fi
[[ -f "$signature" ]] || die "detached signature does not exist"

if [[ "$verifier" == */* ]]; then
  [[ -f "$verifier" && -x "$verifier" ]] || die "verifier executable was not found or is not executable"
  verifier_path="$verifier"
else
  verifier_path="$(command -v "$verifier" 2>/dev/null)" ||
    die "verifier executable was not found"
fi

if ! command -v python3 >/dev/null 2>&1 || ! python3 --version >/dev/null 2>&1; then
  die "python3 is required to validate the manifest and checksums"
fi

python3 - "$release_root" "$archive_name" "$metadata_path" "$checksums_path" "$public_key" "$verifier_path" <<'PY'
import hashlib
import json
import re
import sys
from pathlib import Path

root = Path(sys.argv[1]).resolve()
archive_name = sys.argv[2]
metadata_path = Path(sys.argv[3]).resolve()
checksums_path = Path(sys.argv[4]).resolve()
public_key_path = Path(sys.argv[5]).resolve()
verifier_path = Path(sys.argv[6]).resolve()

if metadata_path.parent != root or checksums_path.parent != root:
    raise SystemExit("manifest paths must remain inside the release directory")

def fail(message):
    raise SystemExit(message)

for label, trusted_path in (("public key", public_key_path), ("verifier executable", verifier_path)):
    try:
        trusted_path.relative_to(root)
    except ValueError:
        continue
    fail(f"{label} must be stored outside the untrusted release directory")

def sha256_file(path):
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()

try:
    metadata = json.loads(metadata_path.read_text(encoding="utf-8"))
except (OSError, UnicodeError, json.JSONDecodeError) as error:
    fail(f"release manifest is not valid UTF-8 JSON: {error}")

expected_fields = {
    "schema", "name", "version", "target", "commit", "dirty",
    "source_date_epoch", "archive", "archive_sha256", "binary_sha256", "signing",
}
if not isinstance(metadata, dict) or set(metadata) != expected_fields:
    fail("release manifest has an unexpected schema")
if type(metadata["schema"]) is not int or metadata["schema"] != 1:
    fail("release manifest schema must be 1")
if metadata["name"] != "ttyd-rs":
    fail("release manifest name is invalid")
if not isinstance(metadata["version"], str) or not re.fullmatch(
    r"\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?", metadata["version"]
):
    fail("release manifest version is invalid")
if not isinstance(metadata["target"], str) or not re.fullmatch(
    r"[0-9A-Za-z_.-]+", metadata["target"]
):
    fail("release manifest target is invalid")
if not isinstance(metadata["commit"], str) or not re.fullmatch(
    r"[0-9a-f]{40}", metadata["commit"]
):
    fail("release manifest commit is invalid")
if type(metadata["dirty"]) is not bool or metadata["dirty"]:
    fail("release manifest reports a dirty working tree")
if type(metadata["source_date_epoch"]) is not int or metadata["source_date_epoch"] < 0:
    fail("release manifest source_date_epoch must be a non-negative integer")
if metadata["archive"] != archive_name:
    fail("release manifest archive name does not match the supplied archive")
for field in ("archive_sha256", "binary_sha256"):
    if not isinstance(metadata[field], str) or not re.fullmatch(r"[0-9a-f]{64}", metadata[field]):
        fail(f"release manifest {field} is invalid")

signing = metadata["signing"]
if not isinstance(signing, dict) or set(signing) != {"signed", "hook_executed"}:
    fail("release manifest signing metadata has an unexpected schema")
if type(signing["signed"]) is not bool or not signing["signed"]:
    fail("release manifest does not report an executed signing hook")
if type(signing["hook_executed"]) is not bool or not signing["hook_executed"]:
    fail("release manifest does not report an executed signing hook")

checksums = {}
try:
    lines = checksums_path.read_text(encoding="ascii").splitlines()
except (OSError, UnicodeError) as error:
    fail(f"checksum manifest is not readable ASCII: {error}")

for line in lines:
    match = re.fullmatch(r"([0-9a-f]{64})  ([^/\\]+)", line)
    if not match:
        fail("SHA256SUMS.txt contains a malformed entry")
    entry_hash, entry_name = match.groups()
    if entry_name in {".", ".."}:
        fail("SHA256SUMS.txt contains an invalid file name")
    if entry_name in checksums:
        fail(f"SHA256SUMS.txt contains a duplicate entry: {entry_name}")
    checksums[entry_name] = entry_hash

required = {archive_name, metadata_path.name}
if set(checksums) != required:
    fail("SHA256SUMS.txt must contain exactly the archive and release manifest")

archive_path = root / archive_name
if not archive_path.is_file():
    fail("checksum manifest references a missing archive")
for name, expected_hash in checksums.items():
    path = root / name
    if not path.is_file() or sha256_file(path) != expected_hash:
        fail(f"SHA-256 mismatch for {name}")

actual_archive_hash = checksums[archive_name]
if metadata["archive_sha256"] != actual_archive_hash:
    fail("release manifest archive_sha256 does not match the archive")
PY

if ! "$verifier_path" dgst -sha256 -verify "$public_key" -signature "$signature" "$archive_path"; then
  die "detached signature verification failed"
fi

printf 'Verified release manifest and checksums: %s\n' "$archive_name"
printf 'Verified detached SHA-256 signature with: %s\n' "$verifier_path"
