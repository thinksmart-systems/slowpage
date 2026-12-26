#!/bin/bash
# Invoke after the Developer ID and stapling gates, before GitHub upload.
set -euo pipefail
tag="${1:?release tag}"
name="${BUNDLE_NAME:?}-${VERSION:?}.dmg"
case "$tag" in
  beta) channel=beta ;;
  "v$VERSION") channel=stable; if [[ "$VERSION" = *-* ]]; then channel=prerelease; fi ;;
  *) echo "Unexpected release tag" >&2; exit 1 ;;
esac
sha_re='^[0-9a-f]{40}$'
beta_re='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)-beta\.[0-9]{8}\.(0|[1-9][0-9]*)$'
target_sha="${TARGET_SHA:-}"
if [ -n "$target_sha" ] && [[ ! "$target_sha" =~ $sha_re ]]; then
  echo "TARGET_SHA must be a 40-char lowercase hex commit SHA: $target_sha" >&2
  exit 1
fi
promoted_from="${PROMOTED_FROM:-}"
if [ -n "$promoted_from" ]; then
  if [ "$channel" != "stable" ]; then
    echo "PROMOTED_FROM is only allowed for stable releases" >&2
    exit 1
  fi
  if [[ ! "$promoted_from" =~ $beta_re ]]; then
    echo "Invalid PROMOTED_FROM version: $promoted_from" >&2
    exit 1
  fi
  if [ "${promoted_from%%-beta.*}" != "$VERSION" ]; then
    echo "PROMOTED_FROM base version does not match VERSION ($VERSION): $promoted_from" >&2
    exit 1
  fi
fi
cd dist
if command -v sha256sum >/dev/null 2>&1; then
  sha256sum -c "$name.sha256" >&2
  digest="$(sha256sum "$name" | awk '{print $1}')"
else
  shasum -a 256 -c "$name.sha256" >&2
  digest="$(shasum -a 256 "$name" | awk '{print $1}')"
fi
archs="$(lipo -archs "$BUNDLE_NAME.app/Contents/MacOS/Slowpage")"
targets=()
for arch in $archs; do
  case "$arch" in
    arm64) targets+=(aarch64-apple-darwin) ;;
    x86_64) targets+=(x86_64-apple-darwin) ;;
    *) echo "Unsupported architecture $arch" >&2; exit 1 ;;
  esac
done
test "${#targets[@]}" -gt 0
jq -n --arg channel "$channel" --arg version "$VERSION" --arg tag "$tag" \
  --arg target_sha "$target_sha" --arg promoted_from "$promoted_from" \
  --arg url "https://github.com/${GITHUB_REPOSITORY:?}/releases/download/$tag/$name" \
  --arg digest "$digest" --argjson size "$(wc -c < "$name" | tr -d "[:space:]")" \
  '({schema_version:1, product:"slowpage", channel:$channel, version:$version,
    tag:$tag, installation:"manual-dmg"}
   + (if $target_sha != "" then {target_sha:$target_sha} else {} end)
   + (if $promoted_from != "" then {promoted_from:$promoted_from} else {} end)
   + {targets:(
       reduce $ARGS.positional[] as $target ({}; .[$target] = {
         url:$url, sha256:$digest, size:$size, signed:true, notarized:true
       })
     )})' --args "${targets[@]}"
