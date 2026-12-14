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
cd dist
shasum -a 256 -c "$name.sha256" >&2
digest="$(shasum -a 256 "$name" | awk '{print $1}')"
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
  --arg url "https://github.com/${GITHUB_REPOSITORY:?}/releases/download/$tag/$name" \
  --arg digest "$digest" --argjson size "$(wc -c < "$name" | tr -d "[:space:]")" \
  '{schema_version:1, product:"slowpage", channel:$channel, version:$version,
    tag:$tag, installation:"manual-dmg", targets:(
       reduce $ARGS.positional[] as $target ({}; .[$target] = {
         url:$url, sha256:$digest, size:$size, signed:true, notarized:true
       })
    )}' --args "${targets[@]}"
