#!/bin/bash
# The disk image version is the semver in nsh.json.
# Automatic updates stay off. A config without publicKey is refused.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
version="$("$root/scripts/app-version.sh" version)"
build="$("$root/scripts/app-version.sh" build)"
if [ "$version" != "0.1.6" ]; then
  echo "candidate version is $version" >&2
  exit 1
fi
if [ "$build" != "14" ]; then
  echo "candidate build is $build" >&2
  exit 1
fi
gate="$("$root/scripts/updater-gate.sh")"
if [ "$gate" != "off" ]; then
  echo "product updater gate is $gate" >&2
  exit 1
fi
if grep -q '"updater"' "$root/apps/macos/nsh.json"; then
  echo "nsh.json sets updater" >&2
  exit 1
fi
if ! grep -q 'default-features = false' "$root/apps/macos/Cargo.toml"; then
  echo "nsh-platform-macos features are not closed" >&2
  exit 1
fi
if grep -q '0\.1\.0-alpha\.1' \
  "$root/scripts/package-macos.sh" \
  "$root/scripts/make-dmg.sh" \
  "$root/.github/workflows/release.yml"; then
  echo "a release file still hardcodes 0.1.0-alpha.1" >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

cat > "$work/plain.json" << 'EOF'
{ "version": "0.1.0-alpha.2", "build": 1 }
EOF
if [ "$("$root/scripts/updater-gate.sh" "$work/plain.json")" != "off" ]; then
  echo "a file without updater did not stay off" >&2
  exit 1
fi

# Length check only. The bytes are random, discarded, and not a Slowpage key.
key="$(openssl rand -base64 32 | tr -d '\n')"

refuse() {
  name="$1"
  body="$2"
  printf '%s\n' "$body" > "$work/$name.json"
  if "$root/scripts/updater-gate.sh" "$work/$name.json" >"$work/$name.out" 2>"$work/$name.err"; then
    echo "$name was accepted" >&2
    exit 1
  fi
}

refuse github-open '{ "updater": { "github": "thinksmart-systems/slowpage" } }'
refuse url-open '{ "updater": { "url": "https://example.com/latest.json" } }'
refuse empty-key '{ "updater": { "github": "thinksmart-systems/slowpage", "publicKey": "" } }'
refuse short-key '{ "updater": { "github": "thinksmart-systems/slowpage", "publicKey": "YQ==" } }'
refuse bad-b64 '{ "updater": { "github": "thinksmart-systems/slowpage", "publicKey": "!!!!" } }'
refuse both "{ \"updater\": { \"github\": \"thinksmart-systems/slowpage\", \"url\": \"https://example.com/latest.json\", \"publicKey\": \"$key\" } }"
refuse neither "{ \"updater\": { \"publicKey\": \"$key\" } }"
refuse bad-repo "{ \"updater\": { \"github\": \"not a repo\", \"publicKey\": \"$key\" } }"
refuse http "{ \"updater\": { \"url\": \"http://example.com/latest.json\", \"publicKey\": \"$key\" } }"

printf '%s\n' "{ \"updater\": { \"github\": \"thinksmart-systems/slowpage\", \"publicKey\": \"$key\" } }" > "$work/keyed.json"
if [ "$("$root/scripts/updater-gate.sh" "$work/keyed.json")" != "keyed" ]; then
  echo "a 32-byte publicKey was refused" >&2
  exit 1
fi
cat > "$work/pretty.json" << EOF
{
  "version": "0.1.0-alpha.2",
  "updater": {
    "github": "thinksmart-systems/slowpage",
    "publicKey": "$key"
  }
}
EOF
if [ "$("$root/scripts/updater-gate.sh" "$work/pretty.json")" != "keyed" ]; then
  echo "a pretty-printed publicKey was refused" >&2
  exit 1
fi
refuse array '{ "updater": [] }'

bad="$work/bad-version.json"
printf '%s\n' '{ "version": "alpha.2" }' > "$bad"
if "$root/scripts/app-version.sh" version "$bad" >/dev/null 2>"$work/bad.err"; then
  echo "a non-semver version was accepted" >&2
  exit 1
fi

if [ "$(SR_APP_BUILD=145 "$root/scripts/app-version.sh" build)" != "145" ]; then
  echo "SR_APP_BUILD override did not take effect" >&2
  exit 1
fi
for bad_build in 014 abc -1; do
  if SR_APP_BUILD="$bad_build" "$root/scripts/app-version.sh" build >/dev/null 2>&1; then
    echo "invalid SR_APP_BUILD=$bad_build was accepted" >&2
    exit 1
  fi
done
if [ "$(SR_DMG_VERSION=0.1.6-beta.20261226.145 "$root/scripts/app-version.sh" dmg-version)" != "0.1.6-beta.20261226.145" ]; then
  echo "SR_DMG_VERSION override did not take effect" >&2
  exit 1
fi
if SR_DMG_VERSION="not-semver" "$root/scripts/app-version.sh" dmg-version >/dev/null 2>&1; then
  echo "invalid SR_DMG_VERSION was accepted" >&2
  exit 1
fi

echo "candidate-version ok"
