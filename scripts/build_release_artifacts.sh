#!/usr/bin/env bash

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist"

# Pinned multi-platform index digest for official rust:1.85.1-bookworm image.
# Targets wasm32v1-none (available since Rust 1.84) because Soroban rejects
# post-MVP reference-types/multi-value emitted by wasm32-unknown-unknown on Rust 1.82+.
RUST_IMAGE="${RETINAX_RUST_IMAGE:-docker.io/library/rust:1.85.1-bookworm@sha256:e51d0265072d2d9d5d320f6a44dde6b9ef13653b035098febd68cce8fa7c0bc4}"
CONTAINER_PLATFORM="${RETINAX_CONTAINER_PLATFORM:-linux/amd64}"
WASM_TARGET="wasm32v1-none"

# Re-execute inside the pinned container so any two machines produce identical
# WASM binaries and SHA-256 hashes for the same git commit/tag.
if [ "${RETINAX_IN_CONTAINER:-0}" != "1" ]; then
  if ! command -v docker >/dev/null 2>&1; then
    echo "error: docker is required for reproducible WASM builds." >&2
    exit 1
  fi

  source_date_epoch="$(git -C "${ROOT_DIR}" log -1 --format=%ct HEAD)"
  git_commit="$(git -C "${ROOT_DIR}" rev-parse HEAD)"

  docker run --rm \
    --platform "${CONTAINER_PLATFORM}" \
    -e RETINAX_IN_CONTAINER=1 \
    -e SOURCE_DATE_EPOCH="${source_date_epoch}" \
    -e RETINAX_GIT_COMMIT="${git_commit}" \
    -e RETINAX_RUST_IMAGE="${RUST_IMAGE}" \
    -e TZ=UTC \
    -e LC_ALL=C \
    -e CARGO_INCREMENTAL=0 \
    -e CARGO_HOME=/cargo \
    -e CARGO_TARGET_DIR=/build/target \
    -v "${ROOT_DIR}:/build" \
    -w /build \
    "${RUST_IMAGE}" \
    bash scripts/build_release_artifacts.sh
  exit 0
fi

cd "${ROOT_DIR}"

export TZ=UTC
export LC_ALL=C
export CARGO_INCREMENTAL=0
export CARGO_HOME="${CARGO_HOME:-/cargo}"
export RUSTFLAGS="--remap-path-prefix=${ROOT_DIR}=/build --remap-path-prefix=${CARGO_HOME}=/cargo --remap-path-prefix=${RUSTUP_HOME:-/usr/local/rustup}=/rustup"

if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
  SOURCE_DATE_EPOCH="$(git log -1 --format=%ct HEAD)"
fi
export SOURCE_DATE_EPOCH

git_commit="${RETINAX_GIT_COMMIT:-$(git rev-parse HEAD)}"

rustup target add "${WASM_TARGET}" >/dev/null

rm -rf "${DIST_DIR}"
mkdir -p "${DIST_DIR}"

# Discover all deployable cdylib contract packages under contracts/ using POSIX
# grep/awk/sed (no python3/jq required inside rust:1.85.1-bookworm).
# Avoids non-contract libraries (common/compliance/benches) and handles hyphenated names.
# Time: O(K) over contract manifests; Space: O(K) for K contract packages.
packages=""
for manifest in contracts/*/Cargo.toml; do
  [ -f "${manifest}" ] || continue
  if ! grep -Eq 'crate-type[[:space:]]*=.*"cdylib"' "${manifest}"; then
    continue
  fi
  pkg="$(awk -F'"' '/^\[package\]/{in_pkg=1;next} /^\[/{in_pkg=0} in_pkg && /^name[[:space:]]*=/{print $2; exit}' "${manifest}")"
  if [ -n "${pkg}" ]; then
    packages="${packages}${pkg}"$'\n'
  fi
done
packages="$(printf '%s' "${packages}" | sed '/^$/d' | LC_ALL=C sort)"

if [ -z "${packages}" ]; then
  echo "No cdylib contract packages found under contracts/" >&2
  exit 1
fi

target_dir="${CARGO_TARGET_DIR:-target}/${WASM_TARGET}/release"

while IFS= read -r package_name; do
  [ -z "${package_name}" ] && continue
  lib_name="${package_name//-/_}"
  echo "Building contract package: ${package_name}"
  cargo build --release --locked --target "${WASM_TARGET}" -p "${package_name}"

  wasm_path="${target_dir}/${lib_name}.wasm"
  if [ ! -f "${wasm_path}" ]; then
    echo "Expected wasm artifact not found: ${wasm_path}" >&2
    exit 1
  fi

  cp "${wasm_path}" "${DIST_DIR}/${lib_name}.wasm"
done <<EOF
${packages}
EOF

(
  cd "${DIST_DIR}"
  LC_ALL=C ls -1 ./*.wasm | LC_ALL=C sort | xargs sha256sum > SHA256SUMS.txt
)

cat > "${DIST_DIR}/BUILD_INFO.txt" <<EOF
image=${RUST_IMAGE}
platform=${CONTAINER_PLATFORM}
rustc=$(rustc --version)
target=${WASM_TARGET}
source_date_epoch=${SOURCE_DATE_EPOCH}
git_commit=${git_commit}
EOF

echo "Reproducible release artifacts created in ${DIST_DIR}"
