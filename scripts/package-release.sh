#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
output_directory="${repo_root}/dist"
target=""
sign_command=""
allow_dirty=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --output-directory)
      output_directory="${2:?missing output directory}"
      shift 2
      ;;
    --target)
      target="${2:?missing target triple}"
      shift 2
      ;;
    --sign-command)
      sign_command="${2:?missing signing command}"
      shift 2
      ;;
    --allow-dirty)
      allow_dirty=1
      shift
      ;;
    *)
      echo "unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

cd "$repo_root"
if [[ "${allow_dirty}" -eq 0 && -n "$(git status --porcelain)" ]]; then
  echo "working tree is dirty; commit changes or pass --allow-dirty" >&2
  exit 1
fi

if ! tar --version 2>/dev/null | head -n 1 | grep -q 'GNU tar'; then
  echo "this package script requires GNU tar for deterministic archives" >&2
  exit 1
fi

version="$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)"
host_target="$(rustc -vV | awk '/^host:/ { print $2 }')"
target_triple="${target:-${host_target}}"

build_args=(build --release --locked)
if [[ -n "$target" ]]; then
  build_args+=(--target "$target")
fi
cargo "${build_args[@]}"

if [[ "$target_triple" == *windows* ]]; then
  binary_name="ttyd-rs.exe"
else
  binary_name="ttyd-rs"
fi
if [[ -n "$target" ]]; then
  binary_path="${repo_root}/target/${target}/release/${binary_name}"
else
  binary_path="${repo_root}/target/release/${binary_name}"
fi
[[ -f "$binary_path" ]] || { echo "release binary is missing: ${binary_path}" >&2; exit 1; }

commit="$(git rev-parse HEAD)"
source_date_epoch="$(git show -s --format=%ct HEAD)"
package_name="ttyd-rs-${version}-${target_triple}"
archive_name="${package_name}.tar.gz"
metadata_name="${package_name}.release.json"
checksums_name="SHA256SUMS.txt"

mkdir -p "$output_directory"
output_directory="$(cd "$output_directory" && pwd)"
for output in "${archive_name}" "${metadata_name}" "${checksums_name}"; do
  [[ ! -e "${output_directory}/${output}" ]] || {
    echo "output already exists; use a fresh --output-directory: ${output_directory}/${output}" >&2
    exit 1
  }
done

stage_parent="$(mktemp -d "${output_directory}/.package-stage.XXXXXX")"
cleanup() {
  local expected_prefix="${output_directory}/.package-stage."
  if [[ -n "${stage_parent:-}" && "${stage_parent}" == "${expected_prefix}"* ]]; then
    rm -rf -- "${stage_parent:?}"
  fi
}
trap cleanup EXIT
package_root="${stage_parent}/${package_name}"
mkdir -p "${package_root}/bin" "${package_root}/docs/governance" "${package_root}/licenses"
cp "$binary_path" "${package_root}/bin/${binary_name}"
cp README.md LICENSE THIRD_PARTY_NOTICES.md "$package_root/"
cp docs/compatibility.md docs/release.md docs/signing.md "${package_root}/docs/"
cp docs/governance.md "${package_root}/docs/"
cp docs/governance/branch-protection-main.json "${package_root}/docs/governance/"
cp frontend/LICENSE.ttyd.txt "${package_root}/licenses/"
cp frontend/LICENSE.xterm.txt "${package_root}/licenses/"

binary_hash="$(sha256sum "${package_root}/bin/${binary_name}" | awk '{print $1}')"
cat > "${package_root}/BUILD-INFO.json" <<EOF
{
  "name": "ttyd-rs",
  "version": "${version}",
  "target": "${target_triple}",
  "commit": "${commit}",
  "source_date_epoch": ${source_date_epoch},
  "binary": "bin/${binary_name}",
  "binary_sha256": "${binary_hash}"
}
EOF

archive_path="${output_directory}/${archive_name}"
tar --sort=name \
  --mtime="@${source_date_epoch}" \
  --owner=0 \
  --group=0 \
  --numeric-owner \
  -C "$stage_parent" \
  -cf - "$package_name" |
  gzip -n > "$archive_path"

signed=false
if [[ -n "$sign_command" ]]; then
  "$sign_command" "$archive_path"
  signed=true
fi

archive_hash="$(sha256sum "$archive_path" | awk '{print $1}')"
cat > "${output_directory}/${metadata_name}" <<EOF
{
  "schema": 1,
  "name": "ttyd-rs",
  "version": "${version}",
  "target": "${target_triple}",
  "commit": "${commit}",
  "dirty": $([[ -n "$(git status --porcelain)" ]] && echo true || echo false),
  "source_date_epoch": ${source_date_epoch},
  "archive": "${archive_name}",
  "archive_sha256": "${archive_hash}",
  "binary_sha256": "${binary_hash}",
  "signing": {
    "signed": ${signed},
    "hook_executed": $([[ -n "$sign_command" ]] && echo true || echo false)
  }
}
EOF

(
  cd "$output_directory"
  sha256sum "$archive_name" "$metadata_name" > "$checksums_name"
)

printf 'Archive: %s\nArchiveSHA256: %s\nMetadata: %s\nChecksums: %s\nSigned: %s\n' \
  "$archive_path" "$archive_hash" \
  "${output_directory}/${metadata_name}" \
  "${output_directory}/${checksums_name}" \
  "$signed"
