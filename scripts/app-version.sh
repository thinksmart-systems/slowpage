#!/bin/bash
# Read one release field from apps/macos/nsh.json.
# version is semver, used for CFBundleShortVersionString (and DMG unless SR_DMG_VERSION is set).
# dmg-version is semver for the disk image filename (SR_DMG_VERSION -> SR_APP_VERSION -> nsh.json).
# build is a non-negative integer (SR_APP_BUILD -> nsh.json build). It becomes CFBundleVersion.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
field="${1:-version}"
file="${2:-$root/apps/macos/nsh.json}"

if [ ! -f "$file" ]; then
  echo "missing $file" >&2
  exit 1
fi

semver_re='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?(\+[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$'
build_re='^(0|[1-9][0-9]*)$'

case "$field" in
  version)
    if [ -n "${SR_APP_VERSION:-}" ]; then
      value="$SR_APP_VERSION"
    else
      value="$(sed -n 's/^[[:space:]]*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$file" | head -n 1)"
    fi
    if [[ ! "$value" =~ $semver_re ]]; then
      echo "nsh.json version is not semver: ${value:-missing}" >&2
      exit 1
    fi
    ;;
  dmg-version)
    if [ -n "${SR_DMG_VERSION:-}" ]; then
      value="$SR_DMG_VERSION"
    elif [ -n "${SR_APP_VERSION:-}" ]; then
      value="$SR_APP_VERSION"
    else
      value="$(sed -n 's/^[[:space:]]*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$file" | head -n 1)"
    fi
    if [[ ! "$value" =~ $semver_re ]]; then
      echo "dmg version is not semver: ${value:-missing}" >&2
      exit 1
    fi
    ;;
  build)
    if [ -n "${SR_APP_BUILD:-}" ]; then
      value="$SR_APP_BUILD"
    else
      value="$(sed -n 's/^[[:space:]]*"build"[[:space:]]*:[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$file" | head -n 1)"
    fi
    if [[ ! "$value" =~ $build_re ]]; then
      echo "nsh.json build is not a non-negative integer: ${value:-missing}" >&2
      exit 1
    fi
    ;;
  *)
    echo "unknown field $field" >&2
    exit 1
    ;;
esac

printf '%s\n' "$value"
