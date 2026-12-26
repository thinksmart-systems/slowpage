#!/usr/bin/env bash
# Zero-rebuild, fail-closed promotion of a notarized, stapled beta DMG to Stable (vX.Y.Z).
# Runs on ubuntu-latest (or macOS locally) without rebuilding, re-signing, or re-notarizing.
set -euo pipefail

script_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
repo_root="$script_root"
repo="${GITHUB_REPOSITORY:-}"
version=""
source_beta_version=""
dry_run="true"
output_dir=""

fail() {
  echo "promote-stable: error: $*" >&2
  exit 1
}

usage() {
  cat << 'EOF'
Usage: scripts/promote-stable.sh [options]
  --version <X.Y.Z>                         Target stable SemVer (default: apps/macos/nsh.json base)
  --source-beta-version <X.Y.Z-beta.D.N>    Optional beta version pin (default: beta distribution.json)
  --dry-run <true|false>                    Stage & verify only when true (default: true)
  --repo <owner/repo>                       GitHub repository (default: $GITHUB_REPOSITORY)
  --output-dir <dir>                        Directory for promoted assets (default: dist/promote-v<ver>)
  --repo-root <dir>                         Git working tree root (default: repo containing this script)
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --version) version="${2:?missing value for --version}"; shift 2 ;;
    --source-beta-version) source_beta_version="${2:?missing value for --source-beta-version}"; shift 2 ;;
    --dry-run) dry_run="${2:?missing value for --dry-run}"; shift 2 ;;
    --repo) repo="${2:?missing value for --repo}"; shift 2 ;;
    --output-dir) output_dir="${2:?missing value for --output-dir}"; shift 2 ;;
    --repo-root) repo_root="${2:?missing value for --repo-root}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) fail "unknown argument: $1" ;;
  esac
done

for tool in git gh jq cmp awk grep; do
  command -v "$tool" >/dev/null 2>&1 || fail "missing required tool: $tool"
done

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    fail "missing sha256sum or shasum"
  fi
}

file_size() {
  wc -c < "$1" | tr -d '[:space:]'
}

repo_re='^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$'
stable_re='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'
beta_re='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)-beta\.[0-9]{8}\.(0|[1-9][0-9]*)$'
digest_re='^sha256:[0-9a-f]{64}$'

case "$dry_run" in
  true|false) ;;
  *) fail "--dry-run must be 'true' or 'false' (got '$dry_run')" ;;
esac

if [[ ! "$repo" =~ $repo_re ]]; then
  fail "GITHUB_REPOSITORY / --repo must be owner/repo (got '${repo:-empty}')"
fi

if [ "$dry_run" = "false" ] && [ -n "${GITHUB_REF:-}" ] && [ "$GITHUB_REF" != "refs/heads/main" ]; then
  fail "Publishing stable releases is restricted to refs/heads/main (got '$GITHUB_REF'); use --dry-run true on branches"
fi

if [ -z "$version" ]; then
  nsh_manifest="$repo_root/apps/macos/nsh.json"
  [ -f "$nsh_manifest" ] || fail "missing $nsh_manifest"
  raw_version="$(jq -r '.version // empty' "$nsh_manifest")"
  version="${raw_version%%[-+]*}"
fi
if [[ ! "$version" =~ $stable_re ]]; then
  fail "target stable version must be strict SemVer X.Y.Z without prefix/suffix (got '${version:-empty}')"
fi

if [ -n "$source_beta_version" ]; then
  if [[ ! "$source_beta_version" =~ $beta_re ]]; then
    fail "invalid --source-beta-version: $source_beta_version"
  fi
  if [ "${source_beta_version%%-beta.*}" != "$version" ]; then
    fail "--source-beta-version ($source_beta_version) does not match target version ($version)"
  fi
fi

tag="v${version}"
if [ -z "$output_dir" ]; then
  output_dir="$repo_root/dist/promote-${tag}"
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/beta"

ensure_tag_absent() {
  if git -C "$repo_root" rev-parse -q --verify "refs/tags/${tag}" >/dev/null 2>&1; then
    fail "tag ${tag} already exists locally (never force-overwrite stable tags)"
  fi
  local remote_existing
  remote_existing="$(git -C "$repo_root" ls-remote --tags origin "refs/tags/${tag}")"
  if [ -n "$remote_existing" ]; then
    fail "tag ${tag} already exists on origin (never force-overwrite stable tags)"
  fi
}

verify_release_asset() {
  local release_json="$1"
  local asset_name="$2"
  local local_path="$3"
  [ -s "$local_path" ] || fail "missing or empty asset: $asset_name"
  local count api_digest api_size actual_sha actual_size
  count="$(jq --arg name "$asset_name" '[.assets[] | select(.state == "uploaded" and .name == $name)] | length' "$release_json")"
  [ "$count" = "1" ] || fail "expected exactly 1 uploaded asset named $asset_name in GitHub Release API (found $count)"
  api_digest="$(jq -r --arg name "$asset_name" '.assets[] | select(.state == "uploaded" and .name == $name) | .digest // empty' "$release_json")"
  api_size="$(jq -r --arg name "$asset_name" '.assets[] | select(.state == "uploaded" and .name == $name) | .size // empty' "$release_json")"
  if [[ ! "$api_digest" =~ $digest_re ]]; then
    fail "GitHub Release API digest for $asset_name is missing or malformed: ${api_digest:-empty}"
  fi
  actual_sha="$(sha256_file "$local_path")"
  actual_size="$(file_size "$local_path")"
  if [ "sha256:${actual_sha}" != "$api_digest" ]; then
    fail "SHA-256 mismatch vs GitHub Release API for $asset_name (local=${actual_sha}, api=${api_digest})"
  fi
  if [ "$actual_size" != "$api_size" ]; then
    fail "byte size mismatch vs GitHub Release API for $asset_name (local=${actual_size}, api=${api_size})"
  fi
}

verify_sha256_sidecar() {
  local sidecar="$1"
  local expected_filename="$2"
  local expected_sha="$3"
  [ -s "$sidecar" ] || fail "missing or empty sha256 sidecar: $sidecar"
  local line_count parsed_sha parsed_name
  line_count="$(awk 'NF { c++ } END { print c + 0 }' "$sidecar")"
  [ "$line_count" = "1" ] || fail "expected single checksum entry in $sidecar (found $line_count)"
  parsed_sha="$(awk 'NF { print $1; exit }' "$sidecar")"
  parsed_name="$(awk 'NF { sub(/^[^[:space:]]+[[:space:]]+\*?/, ""); print; exit }' "$sidecar")"
  if [ "$parsed_sha" != "$expected_sha" ]; then
    fail "sidecar checksum mismatch in $sidecar (sidecar=${parsed_sha}, expected=${expected_sha})"
  fi
  if [ "$parsed_name" != "$expected_filename" ]; then
    fail "sidecar filename mismatch in $sidecar (sidecar=${parsed_name}, expected=${expected_filename})"
  fi
}

verify_notary_json() {
  local file="$1"
  local label="$2"
  [ -s "$file" ] || fail "missing or empty $label"
  local cleaned="$work/${label}.clean.json"
  awk '/\{/{found=1} found' "$file" > "$cleaned"
  [ -s "$cleaned" ] || fail "$label does not contain a JSON object"
  if ! jq -e 'type == "object" and .status == "Accepted" and (.id | type == "string" and length > 0)' "$cleaned" >/dev/null 2>&1; then
    fail "$label status is not Accepted or missing submission id"
  fi
  jq -r '.id' "$cleaned"
}

# 1. Refresh origin/main and verify target tag & release do not exist.
if [ "$(git -C "$repo_root" rev-parse --is-shallow-repository 2>/dev/null || echo false)" = "true" ]; then
  git -C "$repo_root" fetch --no-tags --unshallow origin "+refs/heads/main:refs/remotes/origin/main"
else
  git -C "$repo_root" fetch --no-tags origin "+refs/heads/main:refs/remotes/origin/main"
fi
ensure_tag_absent
if release_probe="$(gh release view "$tag" --repo "$repo" --json tagName 2>&1)"; then
  fail "GitHub Release ${tag} already exists; refusing to overwrite stable release"
elif [[ "$release_probe" != *"release not found"* ]]; then
  fail "could not check whether GitHub Release ${tag} exists: ${release_probe}"
fi

# 2. Fetch beta release metadata and download + verify distribution.json.
gh api "repos/${repo}/releases/tags/beta" > "$work/beta-release.json"
jq -e '.draft == false and .tag_name == "beta" and (.assets | type == "array")' "$work/beta-release.json" >/dev/null \
  || fail "beta GitHub Release metadata is missing or draft"

gh release download beta --repo "$repo" --dir "$work/beta" --clobber --pattern "distribution.json"
beta_dist="$work/beta/distribution.json"
verify_release_asset "$work/beta-release.json" "distribution.json" "$beta_dist"

dist_size="$(file_size "$beta_dist")"
if [ "$dist_size" -gt 65536 ]; then
  fail "beta distribution.json exceeds 65536 bytes (${dist_size})"
fi

jq -e --arg beta_re "$beta_re" '
  type == "object"
  and .schema_version == 1
  and .product == "slowpage"
  and .channel == "beta"
  and .tag == "beta"
  and .installation == "manual-dmg"
  and (.version | type == "string" and test($beta_re))
  and (.target_sha | type == "string" and test("^[0-9a-f]{40}$"))
  and (.targets | type == "object" and has("aarch64-apple-darwin") and (length > 0))
  and all(.targets[];
    .signed == true
    and .notarized == true
    and (.size | type == "number" and floor == . and . >= 1 and . <= 536870912)
    and (.sha256 | type == "string" and test("^[0-9a-f]{64}$"))
    and (.url | type == "string")
  )
' "$beta_dist" >/dev/null || fail "beta distribution.json failed schema or signing/notarization validation"

beta_version="$(jq -r '.version' "$beta_dist")"
target_sha="$(jq -r '.target_sha' "$beta_dist")"
expected_sha256="$(jq -r '.targets["aarch64-apple-darwin"].sha256' "$beta_dist")"
expected_size="$(jq -r '.targets["aarch64-apple-darwin"].size' "$beta_dist")"
beta_base="${beta_version%%-beta.*}"
beta_build="${beta_version##*.}"

if [ -n "$source_beta_version" ] && [ "$beta_version" != "$source_beta_version" ]; then
  fail "beta distribution.json version (${beta_version}) does not match requested --source-beta-version (${source_beta_version})"
fi
if [ "$beta_base" != "$version" ]; then
  fail "beta version (${beta_version}) base (${beta_base}) does not match target stable version (${version})"
fi

# 3. Verify target_sha ancestry on origin/main and apps/macos/nsh.json at target_sha.
git -C "$repo_root" cat-file -e "${target_sha}^{commit}" 2>/dev/null \
  || fail "target_sha ${target_sha} is not present in repository history"
git -C "$repo_root" merge-base --is-ancestor "$target_sha" refs/remotes/origin/main \
  || fail "target_sha ${target_sha} is not an ancestor of origin/main"

git -C "$repo_root" show "${target_sha}:apps/macos/nsh.json" > "$work/target-nsh.json" \
  || fail "could not read apps/macos/nsh.json at ${target_sha}"
bundle_name="$(jq -r '.name // empty' "$work/target-nsh.json")"
target_nsh_version="$(jq -r '.version // empty' "$work/target-nsh.json")"
if [ "$bundle_name" != "Slowpage" ]; then
  fail "apps/macos/nsh.json name at ${target_sha} must be Slowpage (got '${bundle_name}')"
fi
if [ "$target_nsh_version" != "$version" ]; then
  fail "apps/macos/nsh.json version at ${target_sha} (${target_nsh_version}) does not match target version (${version})"
fi
updater_gate="$("$script_root/scripts/updater-gate.sh" "$work/target-nsh.json")"
if [ "$updater_gate" != "off" ]; then
  fail "updater-gate.sh at ${target_sha} returned '${updater_gate}', expected 'off'"
fi

beta_dmg="${bundle_name}-${beta_version}.dmg"
expected_beta_url="https://github.com/${repo}/releases/download/beta/${beta_dmg}"
jq -e --arg url "$expected_beta_url" --arg sha "$expected_sha256" --argjson size "$expected_size" '
  all(.targets[]; .url == $url and .sha256 == $sha and .size == $size)
' "$beta_dist" >/dev/null || fail "beta distribution.json target URL/sha256/size mismatch for ${beta_dmg}"

# 4. Download remaining beta release assets and verify API digests, sidecar, and proofs.
for asset in "$beta_dmg" "${beta_dmg}.sha256" "signing-proof.txt" "notary.json" "notary-app.json"; do
  gh release download beta --repo "$repo" --dir "$work/beta" --clobber --pattern "$asset"
  verify_release_asset "$work/beta-release.json" "$asset" "$work/beta/$asset"
done

actual_beta_sha="$(sha256_file "$work/beta/$beta_dmg")"
actual_beta_size="$(file_size "$work/beta/$beta_dmg")"
if [ "$actual_beta_sha" != "$expected_sha256" ]; then
  fail "beta DMG SHA-256 mismatch vs distribution.json (actual=${actual_beta_sha}, dist=${expected_sha256})"
fi
if [ "$actual_beta_size" != "$expected_size" ]; then
  fail "beta DMG size mismatch vs distribution.json (actual=${actual_beta_size}, dist=${expected_size})"
fi
verify_sha256_sidecar "$work/beta/${beta_dmg}.sha256" "$beta_dmg" "$expected_sha256"

notary_dmg_id="$(verify_notary_json "$work/beta/notary.json" "notary.json")"
notary_app_id="$(verify_notary_json "$work/beta/notary-app.json" "notary-app.json")"
if [ "$notary_dmg_id" = "$notary_app_id" ]; then
  fail "notary.json and notary-app.json share identical submission id (${notary_dmg_id})"
fi

signing_proof="$work/beta/signing-proof.txt"
grep -F -q 'source=Notarized Developer ID' "$signing_proof" \
  || fail "signing-proof.txt is missing 'source=Notarized Developer ID'"
grep -F -q "$beta_dmg" "$signing_proof" \
  || fail "signing-proof.txt does not reference ${beta_dmg}"
grep -F -q 'The validate action worked!' "$signing_proof" \
  || fail "signing-proof.txt is missing stapler validation confirmation"
grep -F -q "$notary_dmg_id" "$signing_proof" \
  || fail "signing-proof.txt does not contain notary.json id (${notary_dmg_id})"
grep -F -q "$notary_app_id" "$signing_proof" \
  || fail "signing-proof.txt does not contain notary-app.json id (${notary_app_id})"
grep -F -x -q "CFBundleShortVersionString=${version}" "$signing_proof" \
  || fail "signing-proof.txt does not confirm channel-neutral CFBundleShortVersionString=${version}"
grep -F -x -q "CFBundleVersion=${beta_build}" "$signing_proof" \
  || fail "signing-proof.txt does not confirm CFBundleVersion=${beta_build}"

# 5. Stage byte-for-byte promoted stable artifacts.
stable_dmg="${bundle_name}-${version}.dmg"
rm -rf "$output_dir"
mkdir -p "$output_dir"

cp -- "$work/beta/$beta_dmg" "$output_dir/$stable_dmg"
cmp -s "$work/beta/$beta_dmg" "$output_dir/$stable_dmg" \
  || fail "promoted DMG is not byte-for-byte identical to beta DMG"
promoted_sha="$(sha256_file "$output_dir/$stable_dmg")"
promoted_size="$(file_size "$output_dir/$stable_dmg")"
if [ "$promoted_sha" != "$expected_sha256" ] || [ "$promoted_size" != "$expected_size" ]; then
  fail "promoted DMG checksum/size drifted after copy"
fi

printf '%s  %s\n' "$promoted_sha" "$stable_dmg" > "$output_dir/${stable_dmg}.sha256"
verify_sha256_sidecar "$output_dir/${stable_dmg}.sha256" "$stable_dmg" "$promoted_sha"

cp -- "$work/beta/signing-proof.txt" "$output_dir/signing-proof.txt"
cp -- "$work/beta/notary.json" "$output_dir/notary.json"
cp -- "$work/beta/notary-app.json" "$output_dir/notary-app.json"

stable_url="https://github.com/${repo}/releases/download/${tag}/${stable_dmg}"
jq --arg version "$version" --arg tag "$tag" --arg target_sha "$target_sha" \
   --arg promoted_from "$beta_version" --arg url "$stable_url" \
   --arg sha256 "$promoted_sha" --argjson size "$promoted_size" '
  {
    schema_version: 1,
    product: "slowpage",
    channel: "stable",
    version: $version,
    tag: $tag,
    installation: "manual-dmg",
    target_sha: $target_sha,
    promoted_from: $promoted_from,
    targets: (.targets | with_entries(.value = {
      url: $url,
      sha256: $sha256,
      size: $size,
      signed: true,
      notarized: true
    }))
  }
' "$beta_dist" > "$output_dir/distribution.json"

stable_dist_size="$(file_size "$output_dir/distribution.json")"
if [ "$stable_dist_size" -gt 65536 ]; then
  fail "generated stable distribution.json exceeds 65536 bytes (${stable_dist_size})"
fi
jq -e --arg version "$version" --arg tag "$tag" --arg target_sha "$target_sha" \
      --arg promoted_from "$beta_version" --arg url "$stable_url" \
      --arg sha256 "$promoted_sha" --argjson size "$promoted_size" '
  .schema_version == 1
  and .product == "slowpage"
  and .channel == "stable"
  and .version == $version
  and .tag == $tag
  and .installation == "manual-dmg"
  and .target_sha == $target_sha
  and .promoted_from == $promoted_from
  and .targets["aarch64-apple-darwin"].url == $url
  and .targets["aarch64-apple-darwin"].sha256 == $sha256
  and .targets["aarch64-apple-darwin"].size == $size
  and .targets["aarch64-apple-darwin"].signed == true
  and .targets["aarch64-apple-darwin"].notarized == true
' "$output_dir/distribution.json" >/dev/null || fail "generated stable distribution.json failed self-validation"

assets=(
  "$output_dir/distribution.json"
  "$output_dir/$stable_dmg"
  "$output_dir/${stable_dmg}.sha256"
  "$output_dir/signing-proof.txt"
  "$output_dir/notary.json"
  "$output_dir/notary-app.json"
)
for asset in "${assets[@]}"; do
  [ -s "$asset" ] || fail "staged asset missing or empty: $asset"
done

short_sha="${target_sha:0:7}"
if [ "$dry_run" = "true" ]; then
  printf 'promote-stable: DRY RUN passed (zero-rebuild, byte-for-byte verified)\n'
  printf '  tag:           %s\n' "$tag"
  printf '  version:       %s\n' "$version"
  printf '  promoted_from: %s\n' "$beta_version"
  printf '  target_sha:    %s\n' "$target_sha"
  printf '  dmg:           %s (%s bytes)\n' "$stable_dmg" "$promoted_size"
  printf '  sha256:        %s\n' "$promoted_sha"
  printf '  output_dir:    %s\n' "$output_dir"
  exit 0
fi

# 6. Publish tag at target_sha (never --force), create Stable GitHub Release, and read-back verify.
ensure_tag_absent
git -C "$repo_root" tag "$tag" "$target_sha"
git -C "$repo_root" push origin "refs/tags/${tag}"

remote_tag="$(git -C "$repo_root" ls-remote --exit-code origin "refs/tags/${tag}" | awk '{print $1}')"
if [ "$remote_tag" != "$target_sha" ]; then
  fail "published tag ${tag} resolves to ${remote_tag}, expected ${target_sha}"
fi

notes="${bundle_name} ${tag} (promoted byte-for-byte from \`${beta_version}\`, commit \`${short_sha}\`). Choose Slowpage → 检查更新… to check for signed releases. Automatic updates are off."
gh release create "$tag" "${assets[@]}" \
  --repo "$repo" \
  --title "$tag" \
  --notes "$notes" \
  --verify-tag

gh api "repos/${repo}/releases/tags/${tag}" > "$work/stable-release.json"
jq -e --arg tag "$tag" '.draft == false and .prerelease == false and .tag_name == $tag' "$work/stable-release.json" >/dev/null \
  || fail "published release ${tag} is not a live non-prerelease GitHub Release"

for asset in "${assets[@]}"; do
  verify_release_asset "$work/stable-release.json" "$(basename "$asset")" "$asset"
done

published_dmg_digest="$(jq -r --arg name "$stable_dmg" '.assets[] | select(.state == "uploaded" and .name == $name) | .digest' "$work/stable-release.json")"
if [ "$published_dmg_digest" != "sha256:${expected_sha256}" ]; then
  fail "read-back DMG digest (${published_dmg_digest}) does not match beta DMG digest (sha256:${expected_sha256})"
fi

printf 'promote-stable: PUBLISHED %s (promoted byte-for-byte from %s @ %s, sha256=%s)\n' \
  "$tag" "$beta_version" "$short_sha" "$promoted_sha"
