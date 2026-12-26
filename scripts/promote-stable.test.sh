#!/usr/bin/env bash
# Offline end-to-end tests for scripts/promote-stable.sh using a real local bare origin
# git repository and a stubbed `gh` CLI (zero network calls, runs on Linux and macOS).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
promoter="$root/scripts/promote-stable.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fail() {
  echo "promote-stable.test: FAIL: $*" >&2
  exit 1
}

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

file_size() {
  wc -c < "$1" | tr -d '[:space:]'
}

# Build a stub `gh` CLI backed by $GH_STATE_DIR.
mkdir -p "$work/bin"
cat > "$work/bin/gh" << 'EOF'
#!/usr/bin/env bash
set -euo pipefail
state="${GH_STATE_DIR:?}"
cmd="${1:-}"
shift || true

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

case "$cmd" in
  api)
    endpoint="${1:?}"
    tag="${endpoint##*/releases/tags/}"
    file="$state/api-${tag}.json"
    if [ ! -f "$file" ]; then
      echo "gh: Not Found (HTTP 404)" >&2
      exit 1
    fi
    cat "$file"
    ;;
  release)
    sub="${1:?}"
    shift
    case "$sub" in
      view)
        tag="${1:?}"
        if [ -f "$state/api-${tag}.json" ]; then
          printf '{"tagName":"%s"}\n' "$tag"
          exit 0
        fi
        echo "release not found" >&2
        exit 1
        ;;
      download)
        tag="${1:?}"
        shift
        dir="."
        pattern=""
        while [ "$#" -gt 0 ]; do
          case "$1" in
            --dir) dir="$2"; shift 2 ;;
            --pattern) pattern="$2"; shift 2 ;;
            --repo) shift 2 ;;
            --clobber) shift ;;
            *) shift ;;
          esac
        done
        src="$state/assets-${tag}/${pattern}"
        if [ ! -f "$src" ]; then
          echo "asset not found: $pattern" >&2
          exit 1
        fi
        cp -- "$src" "$dir/$pattern"
        ;;
      create)
        tag="${1:?}"
        shift
        printf '%s\n' "$tag $*" >> "$state/release-create.log"
        prerelease="false"
        verify_tag="false"
        files=()
        while [ "$#" -gt 0 ]; do
          case "$1" in
            --repo|--title|--notes|--target) shift 2 ;;
            --prerelease) prerelease="true"; shift ;;
            --verify-tag) verify_tag="true"; shift ;;
            *) files+=("$1"); shift ;;
          esac
        done
        [ "$prerelease" = "false" ] || { echo "unexpected --prerelease" >&2; exit 1; }
        [ "$verify_tag" = "true" ] || { echo "missing --verify-tag" >&2; exit 1; }
        mkdir -p "$state/assets-${tag}"
        assets_json="[]"
        for f in "${files[@]}"; do
          name="$(basename "$f")"
          cp -- "$f" "$state/assets-${tag}/$name"
          digest="sha256:$(sha256_of "$f")"
          if [ "${GH_CORRUPT_READBACK:-0}" = "1" ] && [[ "$name" == *.dmg ]]; then
            digest="sha256:0000000000000000000000000000000000000000000000000000000000000000"
          fi
          size="$(wc -c < "$f" | tr -d '[:space:]')"
          assets_json="$(jq --arg name "$name" --arg digest "$digest" --argjson size "$size" \
            '. + [{name:$name, state:"uploaded", digest:$digest, size:$size}]' <<< "$assets_json")"
        done
        jq -n --arg tag "$tag" --argjson prerelease "$prerelease" --argjson assets "$assets_json" \
          '{tag_name:$tag, draft:false, prerelease:$prerelease, assets:$assets}' > "$state/api-${tag}.json"
        ;;
      *)
        echo "unsupported gh release subcommand: $sub" >&2
        exit 1
        ;;
    esac
    ;;
  *)
    echo "unsupported gh command: $cmd" >&2
    exit 1
    ;;
esac
EOF
chmod +x "$work/bin/gh"
export PATH="$work/bin:$PATH"

build_api_json() {
  local tag="$1"
  local asset_dir="$2"
  local out_json="$3"
  local prerelease="${4:-true}"
  local assets_json="[]"
  local f name digest size
  for f in "$asset_dir"/*; do
    [ -f "$f" ] || continue
    name="$(basename "$f")"
    digest="sha256:$(sha256_file "$f")"
    size="$(file_size "$f")"
    assets_json="$(jq --arg name "$name" --arg digest "$digest" --argjson size "$size" \
      '. + [{name:$name, state:"uploaded", digest:$digest, size:$size}]' <<< "$assets_json")"
  done
  jq -n --arg tag "$tag" --argjson prerelease "$prerelease" --argjson assets "$assets_json" \
    '{tag_name:$tag, draft:false, prerelease:$prerelease, assets:$assets}' > "$out_json"
}

setup_fixture() {
  local case_dir="$1"
  local nsh_ver="${2:-0.1.6}"
  local beta_ver="${3:-0.1.6-beta.20261226.145}"
  rm -rf "$case_dir"
  mkdir -p "$case_dir/origin.git" "$case_dir/repo/apps/macos" "$case_dir/gh/assets-beta"

  git init --bare -q "$case_dir/origin.git"
  git -C "$case_dir/repo" init -q -b main
  git -C "$case_dir/repo" config user.email "test@slowpage.local"
  git -C "$case_dir/repo" config user.name "Slowpage Test"
  git -C "$case_dir/repo" remote add origin "$case_dir/origin.git"

  cat > "$case_dir/repo/apps/macos/nsh.json" << EOF
{
  "name": "Slowpage",
  "id": "app.slowpage.reader",
  "version": "${nsh_ver}",
  "build": 14
}
EOF
  git -C "$case_dir/repo" add apps/macos/nsh.json
  git -C "$case_dir/repo" commit -q -m "prepare ${nsh_ver}"
  git -C "$case_dir/repo" push -q -u origin main

  local target_sha
  target_sha="$(git -C "$case_dir/repo" rev-parse HEAD)"

  local beta_dmg="Slowpage-${beta_ver}.dmg"
  local beta_build="${beta_ver##*.}"
  printf 'fake-signed-stapled-dmg-bytes-%s\n' "$beta_ver" > "$case_dir/gh/assets-beta/$beta_dmg"
  local dmg_sha dmg_size
  dmg_sha="$(sha256_file "$case_dir/gh/assets-beta/$beta_dmg")"
  dmg_size="$(file_size "$case_dir/gh/assets-beta/$beta_dmg")"
  printf '%s  %s\n' "$dmg_sha" "$beta_dmg" > "$case_dir/gh/assets-beta/${beta_dmg}.sha256"

  cat > "$case_dir/gh/assets-beta/notary-app.json" << 'EOF'
{"status":"Accepted","id":"11111111-2222-3333-4444-555555555555","message":"Processing complete"}
EOF
  cat > "$case_dir/gh/assets-beta/notary.json" << 'EOF'
{"status":"Accepted","id":"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee","message":"Processing complete"}
EOF
  cat > "$case_dir/gh/assets-beta/signing-proof.txt" << EOF
notary app
11111111-2222-3333-4444-555555555555
Accepted
notary
aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee
Accepted
bundle version check
CFBundleShortVersionString=${nsh_ver}
CFBundleVersion=${beta_build}
spctl dmg
dist/${beta_dmg}: accepted
source=Notarized Developer ID
origin=Developer ID Application: Yimeng Liu (SK7DN68V4V)
stapler dmg
Processing: /tmp/dist/${beta_dmg}
The validate action worked!
EOF

  jq -n \
    --arg version "$beta_ver" \
    --arg target_sha "$target_sha" \
    --arg url "https://github.com/thinksmart-systems/slowpage/releases/download/beta/${beta_dmg}" \
    --arg sha "$dmg_sha" \
    --argjson size "$dmg_size" '
    {
      schema_version: 1,
      product: "slowpage",
      channel: "beta",
      version: $version,
      tag: "beta",
      installation: "manual-dmg",
      target_sha: $target_sha,
      targets: {
        "aarch64-apple-darwin": {
          url: $url,
          sha256: $sha,
          size: $size,
          signed: true,
          notarized: true
        }
      }
    }' > "$case_dir/gh/assets-beta/distribution.json"

  build_api_json "beta" "$case_dir/gh/assets-beta" "$case_dir/gh/api-beta.json" true
}

expect_fail() {
  local desc="$1"
  local pattern="$2"
  shift 2
  local err_file="$work/last.err"
  if "$@" >"$work/last.out" 2>"$err_file"; then
    fail "expected failure for: $desc"
  fi
  if ! grep -F -q "$pattern" "$err_file"; then
    cat "$err_file" >&2
    fail "expected error matching '$pattern' for: $desc"
  fi
}

# 1. Happy path (dry_run=true): byte-for-byte identical DMG, valid distribution.json, no tag/release created.
c1="$work/case-dry-run"
setup_fixture "$c1" "0.1.6" "0.1.6-beta.20261226.145"
target_sha="$(git -C "$c1/repo" rev-parse HEAD)"
beta_dmg="$c1/gh/assets-beta/Slowpage-0.1.6-beta.20261226.145.dmg"
beta_sha="$(sha256_file "$beta_dmg")"

GH_STATE_DIR="$c1/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" \
  "$promoter" --repo-root "$c1/repo" --dry-run true --output-dir "$c1/out" >/dev/null

cmp -s "$beta_dmg" "$c1/out/Slowpage-0.1.6.dmg" || fail "dry-run promoted DMG bytes differ from beta DMG"
[ "$(sha256_file "$c1/out/Slowpage-0.1.6.dmg")" = "$beta_sha" ] || fail "dry-run promoted DMG SHA-256 differs"
grep -Fxq "${beta_sha}  Slowpage-0.1.6.dmg" "$c1/out/Slowpage-0.1.6.dmg.sha256" || fail "dry-run .sha256 sidecar mismatch"
jq -e --arg sha "$beta_sha" --arg target_sha "$target_sha" '
  .schema_version == 1
  and .product == "slowpage"
  and .channel == "stable"
  and .version == "0.1.6"
  and .tag == "v0.1.6"
  and .installation == "manual-dmg"
  and .target_sha == $target_sha
  and .promoted_from == "0.1.6-beta.20261226.145"
  and .targets["aarch64-apple-darwin"].sha256 == $sha
  and .targets["aarch64-apple-darwin"].url == "https://github.com/thinksmart-systems/slowpage/releases/download/v0.1.6/Slowpage-0.1.6.dmg"
  and .targets["aarch64-apple-darwin"].signed == true
  and .targets["aarch64-apple-darwin"].notarized == true
' "$c1/out/distribution.json" >/dev/null || fail "dry-run distribution.json mismatch"
[ -z "$(git -C "$c1/repo" ls-remote --tags origin refs/tags/v0.1.6)" ] || fail "dry-run created remote tag"
[ ! -f "$c1/gh/release-create.log" ] || fail "dry-run invoked gh release create"

# 2. Happy path (dry_run=false): creates non-force tag at target_sha, publishes Stable release, verifies read-back digests.
c2="$work/case-publish"
setup_fixture "$c2" "0.1.6" "0.1.6-beta.20261226.145"
target_sha="$(git -C "$c2/repo" rev-parse HEAD)"
beta_sha="$(sha256_file "$c2/gh/assets-beta/Slowpage-0.1.6-beta.20261226.145.dmg")"

GH_STATE_DIR="$c2/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" GITHUB_REF="refs/heads/main" \
  "$promoter" --repo-root "$c2/repo" --source-beta-version "0.1.6-beta.20261226.145" \
  --dry-run false --output-dir "$c2/out" >/dev/null

remote_tag_sha="$(git -C "$c2/repo" ls-remote --exit-code origin refs/tags/v0.1.6 | awk '{print $1}')"
[ "$remote_tag_sha" = "$target_sha" ] || fail "published tag SHA mismatch ($remote_tag_sha != $target_sha)"
jq -e '.draft == false and .prerelease == false and .tag_name == "v0.1.6" and (.assets | length == 6)' \
  "$c2/gh/api-v0.1.6.json" >/dev/null || fail "published GitHub Release metadata invalid"
cmp -s "$c2/gh/assets-beta/Slowpage-0.1.6-beta.20261226.145.dmg" "$c2/gh/assets-v0.1.6/Slowpage-0.1.6.dmg" \
  || fail "published stable DMG bytes differ from beta DMG"
[ "$(sha256_file "$c2/gh/assets-v0.1.6/Slowpage-0.1.6.dmg")" = "$beta_sha" ] || fail "published DMG SHA-256 differs"

# Re-running publish after tag/release exist must fail closed (never overwrite!).
expect_fail "existing tag refusal" "already exists" \
  env GH_STATE_DIR="$c2/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" GITHUB_REF="refs/heads/main" \
  "$promoter" --repo-root "$c2/repo" --dry-run false --output-dir "$c2/out2"

# 3. Tampered DMG SHA-256 rejection (against API digest AND against distribution.json/sidecar).
c3="$work/case-tampered-dmg"
setup_fixture "$c3"
printf 'tampered' >> "$c3/gh/assets-beta/Slowpage-0.1.6-beta.20261226.145.dmg"
expect_fail "tampered DMG vs API digest" "SHA-256 mismatch vs GitHub Release API" \
  env GH_STATE_DIR="$c3/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" \
  "$promoter" --repo-root "$c3/repo" --dry-run true --output-dir "$c3/out"

# Even if API digest was regenerated for tampered DMG, distribution.json mismatch still fails closed.
build_api_json "beta" "$c3/gh/assets-beta" "$c3/gh/api-beta.json" true
expect_fail "tampered DMG vs distribution.json" "beta DMG SHA-256 mismatch vs distribution.json" \
  env GH_STATE_DIR="$c3/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" \
  "$promoter" --repo-root "$c3/repo" --dry-run true --output-dir "$c3/out"

# 4. Missing / rejected notarization and signing-proof checks.
c4="$work/case-bad-notary"
setup_fixture "$c4"
cat > "$c4/gh/assets-beta/notary.json" << 'EOF'
{"status":"Invalid","id":"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee","message":"Rejected"}
EOF
build_api_json "beta" "$c4/gh/assets-beta" "$c4/gh/api-beta.json" true
expect_fail "rejected notary.json" "notary.json status is not Accepted" \
  env GH_STATE_DIR="$c4/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" \
  "$promoter" --repo-root "$c4/repo" --dry-run true --output-dir "$c4/out"

c4b="$work/case-bad-notary-app"
setup_fixture "$c4b"
cat > "$c4b/gh/assets-beta/notary-app.json" << 'EOF'
{"status":"In Progress","id":"11111111-2222-3333-4444-555555555555"}
EOF
build_api_json "beta" "$c4b/gh/assets-beta" "$c4b/gh/api-beta.json" true
expect_fail "unaccepted notary-app.json" "notary-app.json status is not Accepted" \
  env GH_STATE_DIR="$c4b/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" \
  "$promoter" --repo-root "$c4b/repo" --dry-run true --output-dir "$c4b/out"

c4c="$work/case-missing-proof"
setup_fixture "$c4c"
grep -v 'source=Notarized Developer ID' "$c4c/gh/assets-beta/signing-proof.txt" > "$c4c/gh/assets-beta/signing-proof.tmp"
mv "$c4c/gh/assets-beta/signing-proof.tmp" "$c4c/gh/assets-beta/signing-proof.txt"
build_api_json "beta" "$c4c/gh/assets-beta" "$c4c/gh/api-beta.json" true
expect_fail "missing Notarized Developer ID proof" "missing 'source=Notarized Developer ID'" \
  env GH_STATE_DIR="$c4c/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" \
  "$promoter" --repo-root "$c4c/repo" --dry-run true --output-dir "$c4c/out"

c4d="$work/case-non-neutral-plist"
setup_fixture "$c4d"
sed 's/CFBundleShortVersionString=0.1.6/CFBundleShortVersionString=0.1.6-beta.20261226.145/' \
  "$c4d/gh/assets-beta/signing-proof.txt" > "$c4d/gh/assets-beta/signing-proof.tmp"
mv "$c4d/gh/assets-beta/signing-proof.tmp" "$c4d/gh/assets-beta/signing-proof.txt"
build_api_json "beta" "$c4d/gh/assets-beta" "$c4d/gh/api-beta.json" true
expect_fail "non-channel-neutral inner app version" "does not confirm channel-neutral CFBundleShortVersionString=0.1.6" \
  env GH_STATE_DIR="$c4d/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" \
  "$promoter" --repo-root "$c4d/repo" --dry-run true --output-dir "$c4d/out"

c4e="$work/case-unsigned-dist"
setup_fixture "$c4e"
jq '.targets["aarch64-apple-darwin"].notarized = false' "$c4e/gh/assets-beta/distribution.json" > "$c4e/gh/assets-beta/dist.tmp"
mv "$c4e/gh/assets-beta/dist.tmp" "$c4e/gh/assets-beta/distribution.json"
build_api_json "beta" "$c4e/gh/assets-beta" "$c4e/gh/api-beta.json" true
expect_fail "notarized=false in distribution.json" "failed schema or signing/notarization validation" \
  env GH_STATE_DIR="$c4e/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" \
  "$promoter" --repo-root "$c4e/repo" --dry-run true --output-dir "$c4e/out"

# 5. Version mismatch, pin mismatch, and non-main ancestry rejection.
c5="$work/case-version-mismatch"
setup_fixture "$c5" "0.1.6" "0.1.6-beta.20261226.145"
expect_fail "target version mismatch" "does not match target stable version (0.1.7)" \
  env GH_STATE_DIR="$c5/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" \
  "$promoter" --repo-root "$c5/repo" --version "0.1.7" --dry-run true --output-dir "$c5/out"

expect_fail "source beta pin mismatch" "does not match requested --source-beta-version" \
  env GH_STATE_DIR="$c5/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" \
  "$promoter" --repo-root "$c5/repo" --source-beta-version "0.1.6-beta.20261226.144" \
  --dry-run true --output-dir "$c5/out"

c5b="$work/case-not-on-main"
setup_fixture "$c5b" "0.1.6" "0.1.6-beta.20261226.145"
git -C "$c5b/repo" checkout -q -b feat/unmerged
printf 'unmerged\n' > "$c5b/repo/unmerged.txt"
git -C "$c5b/repo" add unmerged.txt
git -C "$c5b/repo" commit -q -m "unmerged commit"
unmerged_sha="$(git -C "$c5b/repo" rev-parse HEAD)"
git -C "$c5b/repo" checkout -q main
jq --arg sha "$unmerged_sha" '.target_sha = $sha' "$c5b/gh/assets-beta/distribution.json" > "$c5b/gh/assets-beta/dist.tmp"
mv "$c5b/gh/assets-beta/dist.tmp" "$c5b/gh/assets-beta/distribution.json"
build_api_json "beta" "$c5b/gh/assets-beta" "$c5b/gh/api-beta.json" true
expect_fail "target_sha not on origin/main" "is not an ancestor of origin/main" \
  env GH_STATE_DIR="$c5b/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" \
  "$promoter" --repo-root "$c5b/repo" --dry-run true --output-dir "$c5b/out"

# 6. Existing remote tag refusal even when local repo has no tag.
c6="$work/case-remote-tag"
setup_fixture "$c6"
git -C "$c6/repo" tag v0.1.6 HEAD
git -C "$c6/repo" push -q origin refs/tags/v0.1.6
git -C "$c6/repo" tag -d v0.1.6 >/dev/null
expect_fail "remote tag already exists" "tag v0.1.6 already exists on origin" \
  env GH_STATE_DIR="$c6/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" \
  "$promoter" --repo-root "$c6/repo" --dry-run true --output-dir "$c6/out"

# 7. Branch ref restriction when dry_run=false.
c7="$work/case-branch-publish"
setup_fixture "$c7"
expect_fail "publish from non-main branch" "restricted to refs/heads/main" \
  env GH_STATE_DIR="$c7/gh" GITHUB_REPOSITORY="thinksmart-systems/slowpage" GITHUB_REF="refs/heads/feat/test" \
  "$promoter" --repo-root "$c7/repo" --dry-run false --output-dir "$c7/out"

# 8. Read-back SHA-256 verification catches corrupted uploaded asset.
c8="$work/case-corrupt-readback"
setup_fixture "$c8"
expect_fail "read-back digest mismatch" "SHA-256 mismatch vs GitHub Release API" \
  env GH_STATE_DIR="$c8/gh" GH_CORRUPT_READBACK=1 GITHUB_REPOSITORY="thinksmart-systems/slowpage" GITHUB_REF="refs/heads/main" \
  "$promoter" --repo-root "$c8/repo" --dry-run false --output-dir "$c8/out"

echo "promote-stable tests passed (8 suites)"
