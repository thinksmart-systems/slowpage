#!/bin/bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
check="$root/scripts/check-reader-bundle.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

cat > "$work/otool" << 'EOF'
#!/bin/bash
file="$1"
if [ "$file" = "-L" ]; then sed -n "/Python.framework/p" "$2"; exit 0; fi
if [ "$file" = "-l" ]; then
  file="$2"
fi
uuid="$(head -n 1 "$file")"
printf '      cmd LC_UUID\n     uuid %s\n' "$uuid"
EOF
chmod +x "$work/otool"
export PATH="$work:$PATH"

make_app() {
  dir="$1"
  uuid="$2"
  body="$3"
  exe_name="${4:-Slowpage}"
  mkdir -p "$dir/Contents/MacOS" "$dir/Contents/Resources/zh-Hans.lproj"
  printf '%s\n%s\n' "$uuid" "$body" > "$dir/Contents/MacOS/$exe_name"
  cat > "$dir/Contents/Info.plist" << EOF
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key>
  <string>${exe_name}</string>
  <key>CFBundleName</key>
  <string>Slowpage</string>
  <key>CFBundleDisplayName</key>
  <string>Slowpage</string>
  <key>CFBundleIdentifier</key>
  <string>app.slowpage.reader</string>
  <key>LSHandlerRank</key>
  <string>Alternate</string>
  <string>org.idpf.epub-container</string>
  <string>com.adobe.pdf</string>
  <string>com.apple.package</string>
</dict></plist>
EOF
  printf '%s\n' 'CFBundleName = "慢卷";' 'CFBundleDisplayName = "慢卷";' \
    > "$dir/Contents/Resources/zh-Hans.lproj/InfoPlist.strings"
}

reader="$work/spike-shell"
printf '%s\nreader\n' "UUID-READER" > "$reader"

make_app "$work/good.app" "UUID-READER" "Slowpage"
"$check" "$work/good.app" "$reader"

make_app "$work/spike.app" "UUID-READER" "SuperReader spike"
if "$check" "$work/spike.app" "$reader" 2>"$work/spike.err"; then
  echo "spike title was accepted" >&2
  exit 1
fi
grep -F -q "contains 'SuperReader spike'" "$work/spike.err"

make_app "$work/menu.app" "UUID-READER" "SuperReader"
if "$check" "$work/menu.app" "$reader" 2>"$work/menu.err"; then
  echo "SuperReader menu was accepted" >&2
  exit 1
fi
grep -F -q "window title or menu contains SuperReader" "$work/menu.err"

make_app "$work/oldname.app" "UUID-READER" "Slowpage"
sed -i.bak '/<key>CFBundleName<\/key>/{n;s/Slowpage/SuperReader/;}' "$work/oldname.app/Contents/Info.plist"
if "$check" "$work/oldname.app" "$reader" 2>"$work/oldname.err"; then
  echo "SuperReader plist was accepted" >&2
  exit 1
fi
grep -F -q "Info.plist contains SuperReader" "$work/oldname.err"

make_app "$work/other.app" "UUID-OTHER" "Slowpage"
if "$check" "$work/other.app" "$reader" 2>"$work/other.err"; then
  echo "foreign executable was accepted" >&2
  exit 1
fi
grep -F -q "is not the reader binary" "$work/other.err"

mkdir -p "$work/empty.app/Contents/MacOS"
printf '%s\n' '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict></dict></plist>' \
  > "$work/empty.app/Contents/Info.plist"
if "$check" "$work/empty.app" "$reader" 2>"$work/empty.err"; then
  echo "missing CFBundleExecutable was accepted" >&2
  exit 1
fi
grep -F -q "CFBundleExecutable is missing" "$work/empty.err"

pkg="$root/scripts/package-macos.sh"
sign="$root/scripts/sign-macos.sh"
dmg="$root/scripts/make-dmg.sh"
line() {
  file="$1"
  pattern="$2"
  grep -n -F -e "$pattern" "$file" | head -n 1 | cut -d: -f1
}
tool_line="$(line "$pkg" 'install_name_tool')"
check_line="$(line "$pkg" 'check-reader-bundle.sh')"
sign_line="$(line "$pkg" 'sign-macos.sh')"
if [ "$tool_line" -ge "$check_line" ] || [ "$check_line" -ge "$sign_line" ]; then
  echo "binary edits must finish before the bundle check and the first codesign" >&2
  exit 1
fi
strings_line="$(line "$pkg" 'zh-Hans.lproj')"
if [ -z "$strings_line" ] || [ "$strings_line" -ge "$check_line" ]; then
  echo "zh-Hans InfoPlist.strings must be written before the bundle check" >&2
  exit 1
fi
if grep -q 'SuperReader.app' "$pkg" "$dmg" "$root/.github/workflows/release.yml"; then
  echo "the release still names SuperReader.app" >&2
  exit 1
fi
if grep -q 'nsh package' "$pkg" "$root/.github/workflows/release.yml"; then
  echo "the release still calls nsh package" >&2
  exit 1
fi
if ! grep -q 'cargo-target-dir.sh' "$pkg" || ! grep -q 'release/spike-shell' "$pkg"; then
  echo "the bundle does not copy the spike-shell reader from cargo metadata" >&2
  exit 1
fi
if grep -q 'spikes/target/release/spike-shell' "$pkg"; then
  echo "the bundle still hardcodes spikes/target/release/spike-shell" >&2
  exit 1
fi
dylib_line="$(line "$sign" 'Contents/Frameworks')"
app_sign_line="$(line "$sign" '--entitlements "$entitlements"')"
verify_line="$(line "$sign" 'codesign --verify --deep --strict --verbose=2')"
if [ "$dylib_line" -ge "$app_sign_line" ] || [ "$app_sign_line" -ge "$verify_line" ]; then
  echo "sign inner libraries, then the app, then verify" >&2
  exit 1
fi
dmg_sign_line="$(line "$dmg" 'timestamp "$dmg"')"
mounted_line="$(grep -n -x 'verify_mounted_app' "$dmg" | head -n 1 | cut -d: -f1)"
if [ -z "$dmg_sign_line" ] || [ -z "$mounted_line" ] || [ "$dmg_sign_line" -ge "$mounted_line" ]; then
  echo "sign the disk image before verifying the app inside it" >&2
  exit 1
fi

icon="$root/assets/icon/Slowpage.png"
if [ ! -f "$icon" ]; then
  echo "missing Slowpage.png" >&2
  exit 1
fi
if [ -e "$root/assets/app-icon/AppIcon-1024.png" ]; then
  echo "D3 icon is still in the tree" >&2
  exit 1
fi
if ! grep -F -q 'assets/icon/Slowpage.png' "$root/apps/macos/nsh.json"; then
  echo "nsh.json does not point at Slowpage.png" >&2
  exit 1
fi
if command -v sha256sum >/dev/null 2>&1; then
  actual="$(sha256sum "$icon" | awk '{print $1}')"
else
  actual="$(shasum -a 256 "$icon" | awk '{print $1}')"
fi
if [ "$actual" != "09bc5f61f3837b9d114c587985105c85d4c110926bc9259eb5357c43fff85884" ]; then
  echo "Slowpage.png sha256 is $actual" >&2
  exit 1
fi


make_app "$work/py.app" "UUID-READER" "  /Library/Frameworks/Python.framework/Versions/3.9/Python"
if "$check" "$work/py.app" "$reader" 2>"$work/py.err"; then exit 1; fi
grep -Fq "depends on Python" "$work/py.err"
touch "$work/good.app/Contents/Resources/bootstrap.py"
if "$check" "$work/good.app" "$reader" 2>"$work/py.err"; then exit 1; fi
grep -Fq "Bundled Python" "$work/py.err"

# The manual catalog describes the published DMG without enabling app updates.
(
  cd "$work"
  export VERSION=0.2.0 BUNDLE_NAME=Slowpage GITHUB_REPOSITORY=thinksmart-systems/slowpage
  mkdir -p dist/Slowpage.app/Contents/MacOS
  printf "#!/bin/sh\necho arm64 x86_64\n" > "$work/lipo"
  chmod +x "$work/lipo"
  echo 'disk image' >dist/Slowpage-0.2.0.dmg
  (cd dist && shasum -a 256 Slowpage-0.2.0.dmg >Slowpage-0.2.0.dmg.sha256)
  "$root/scripts/distribution-manifest.sh" v0.2.0 >catalog
  jq -e '.schema_version==1 and .product=="slowpage" and .channel=="stable"
    and .installation=="manual-dmg" and (.targets | length>0)
    and all(.targets[]; .size==11 and (.sha256|length)==64 and (.url|endswith("/v0.2.0/Slowpage-0.2.0.dmg")))' catalog >/dev/null
  echo 'modified' >>dist/Slowpage-0.2.0.dmg
  if "$root/scripts/distribution-manifest.sh" v0.2.0 >/dev/null 2>&1; then exit 1; fi
)
echo "check-reader-bundle ok"
