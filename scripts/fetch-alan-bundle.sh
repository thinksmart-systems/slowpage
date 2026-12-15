#!/bin/bash
# Fetch or copy a verified trimmed `alan` host binary for bundling into
# Slowpage.app/Contents/Resources/bin/alan (ADR-0069 Wave 3).
#
# Inputs (environment):
#   ALAN_BUNDLE_BIN      - Prebuilt local `alan` executable path (skips download).
#   ALAN_BUNDLE_VERSION  - Alan release version without leading `v` (e.g. 0.1.11).
#   ALAN_BUNDLE_TARGET   - Target triple (default: aarch64-apple-darwin).
#   ALAN_BUNDLE_SHA256   - Optional pinned 64-hex SHA-256 checksum.
#   ALAN_BUNDLE_BASE_URL - Optional download base URL override (default: GitHub Releases).
set -euo pipefail

dest="${1:?destination path for bundled alan binary}"

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print tolower($1)}'
  else
    shasum -a 256 "$1" | awk '{print tolower($1)}'
  fi
}

verify_sha256() {
  file="$1"
  expected="$(printf '%s' "$2" | tr '[:upper:]' '[:lower:]')"
  if ! grep -Eq '^[0-9a-f]{64}$' <<< "$expected"; then
    echo "invalid expected sha256 for $file: $expected" >&2
    exit 1
  fi
  actual="$(sha256_file "$file")"
  if [ "$actual" != "$expected" ]; then
    echo "sha256 mismatch for $file: expected $expected, got $actual" >&2
    exit 1
  fi
}

install_bin() {
  src="$1"
  if [ ! -f "$src" ]; then
    echo "missing alan binary at $src" >&2
    exit 1
  fi
  mkdir -p "$(dirname "$dest")"
  cp "$src" "$dest"
  chmod 0755 "$dest"
}

if [ -n "${ALAN_BUNDLE_BIN:-}" ]; then
  if [ ! -f "$ALAN_BUNDLE_BIN" ] || [ ! -x "$ALAN_BUNDLE_BIN" ]; then
    echo "ALAN_BUNDLE_BIN is not an executable file: $ALAN_BUNDLE_BIN" >&2
    exit 1
  fi
  if [ -n "${ALAN_BUNDLE_SHA256:-}" ]; then
    verify_sha256 "$ALAN_BUNDLE_BIN" "$ALAN_BUNDLE_SHA256"
  fi
  install_bin "$ALAN_BUNDLE_BIN"
  exit 0
fi

if [ -z "${ALAN_BUNDLE_VERSION:-}" ]; then
  echo "set ALAN_BUNDLE_BIN or ALAN_BUNDLE_VERSION to bundle alan" >&2
  exit 1
fi

version="${ALAN_BUNDLE_VERSION#v}"
if ! grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+([-.][A-Za-z0-9._-]+)?$' <<< "$version"; then
  echo "invalid ALAN_BUNDLE_VERSION: $ALAN_BUNDLE_VERSION" >&2
  exit 1
fi

target="${ALAN_BUNDLE_TARGET:-aarch64-apple-darwin}"
archive="alan-host-${version}-${target}.tar.gz"
base_url="${ALAN_BUNDLE_BASE_URL:-https://github.com/thinksmart-systems/alan/releases/download/v${version}}"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

archive_path="$work/$archive"
curl -fsSL -L -o "$archive_path" "${base_url}/${archive}"

if [ -n "${ALAN_BUNDLE_SHA256:-}" ]; then
  expected_sha="$ALAN_BUNDLE_SHA256"
else
  sha_path="$work/${archive}.sha256"
  curl -fsSL -L -o "$sha_path" "${base_url}/${archive}.sha256"
  expected_sha="$(awk '{print $1; exit}' "$sha_path")"
fi
verify_sha256 "$archive_path" "$expected_sha"

extract_dir="$work/extract"
mkdir -p "$extract_dir"
tar -xzf "$archive_path" -C "$extract_dir"

extracted=""
if [ -f "$extract_dir/alan" ]; then
  extracted="$extract_dir/alan"
elif [ -f "$extract_dir/bin/alan" ]; then
  extracted="$extract_dir/bin/alan"
fi
if [ -z "$extracted" ]; then
  echo "archive $archive did not contain ./alan" >&2
  exit 1
fi

install_bin "$extracted"
