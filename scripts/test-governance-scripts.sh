#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fail() {
    echo "test-governance-scripts: FAIL: $*" >&2
    exit 1
}

init_git_repo() {
    local dir="$1"
    git -C "$dir" init -q
    git -C "$dir" config user.email "test@slowpage.local"
    git -C "$dir" config user.name "Slowpage Test"
}

write_lines() {
    local file="$1"
    local count="$2"
    mkdir -p "$(dirname "$file")"
    awk -v n="$count" 'BEGIN { for (i = 1; i <= n; i++) print "// line " i }' > "$file"
}

# 1. Verify all six governance scripts pass on the live repository.
"$root/scripts/check-rust-source-size.sh" >/dev/null
"$root/scripts/check-rust-architecture.sh" >/dev/null
"$root/scripts/lint-ui-design.sh" >/dev/null
"$root/scripts/check-python-size.sh" >/dev/null
sh "$root/scripts/lint-no-fast-models.sh" >/dev/null
sh "$root/scripts/lint-bold-word-starts.sh" >/dev/null

# 2. Unit tests for check-rust-source-size.sh
size_repo="$work/size-repo"
mkdir -p "$size_repo/scripts" "$size_repo/apps/demo/src" "$size_repo/spikes/demo/src" "$size_repo/crates/demo/src"
init_git_repo "$size_repo"

write_lines "$size_repo/apps/demo/src/app.rs" 100
write_lines "$size_repo/spikes/demo/src/small.rs" 100
write_lines "$size_repo/crates/demo/src/big.rs" 1250
cat > "$size_repo/scripts/rust-source-size-baseline.txt" << 'EOF'
# Baseline
crates/demo/src/big.rs 1250
EOF
git -C "$size_repo" add .
git -C "$size_repo" commit -q -m "base"

SLOWPAGE_QUALITY_ROOT="$size_repo" "$root/scripts/check-rust-source-size.sh" >/dev/null

# Reject new >1200-line file not in baseline.
write_lines "$size_repo/spikes/demo/src/oversize.rs" 1201
if SLOWPAGE_QUALITY_ROOT="$size_repo" "$root/scripts/check-rust-source-size.sh" >/dev/null 2>"$work/size-new.err"; then
    fail "expected new >1200-line file to be rejected"
fi
grep -F -q "new Rust files must be <= 1200 lines" "$work/size-new.err"
rm -f "$size_repo/spikes/demo/src/oversize.rs"

# Reject growing an existing baselined file even if baseline is edited upward.
write_lines "$size_repo/crates/demo/src/big.rs" 1260
cat > "$size_repo/scripts/rust-source-size-baseline.txt" << 'EOF'
# Baseline
crates/demo/src/big.rs 1260
EOF
if SLOWPAGE_QUALITY_ROOT="$size_repo" "$root/scripts/check-rust-source-size.sh" >/dev/null 2>"$work/size-grow.err"; then
    fail "expected grown source-size baseline to be rejected"
fi
grep -F -q "source-size debt grew from 1250 to 1260 lines" "$work/size-grow.err"

# Allow shrinking a baselined file when baseline is tightened.
write_lines "$size_repo/crates/demo/src/big.rs" 1210
cat > "$size_repo/scripts/rust-source-size-baseline.txt" << 'EOF'
# Baseline
crates/demo/src/big.rs 1210
EOF
SLOWPAGE_QUALITY_ROOT="$size_repo" "$root/scripts/check-rust-source-size.sh" >/dev/null

# Reject stale debt entry once file shrinks to <=1200 lines.
write_lines "$size_repo/crates/demo/src/big.rs" 1200
if SLOWPAGE_QUALITY_ROOT="$size_repo" "$root/scripts/check-rust-source-size.sh" >/dev/null 2>"$work/size-stale.err"; then
    fail "expected stale <=1200-line debt entry to be rejected"
fi
grep -F -q "remove its debt entry now that it is <= 1200" "$work/size-stale.err"

# Reject missing file listed in baseline.
rm -f "$size_repo/crates/demo/src/big.rs"
if SLOWPAGE_QUALITY_ROOT="$size_repo" "$root/scripts/check-rust-source-size.sh" >/dev/null 2>"$work/size-missing.err"; then
    fail "expected missing baseline file to be rejected"
fi
grep -F -q "no longer exists; remove it" "$work/size-missing.err"

# 3. Unit tests for check-rust-architecture.sh (baseline & ratchet validation)
arch_repo="$work/arch-repo"
mkdir -p "$arch_repo/scripts"
init_git_repo "$arch_repo"
cat > "$arch_repo/scripts/rust-dependency-baseline.txt" << 'EOF'
# Baseline
spike-bold-word-starts|
spike-epub|spike-report
spike-report|
spike-shell|spike-bold-word-starts spike-epub spike-report superreader-typeset
superreader-typeset|spike-bold-word-starts
EOF
git -C "$arch_repo" add .
git -C "$arch_repo" commit -q -m "base"

SLOWPAGE_QUALITY_ROOT="$arch_repo" SLOWPAGE_QUALITY_SKIP_CARGO=1 \
    "$root/scripts/check-rust-architecture.sh" >/dev/null

# Reject expanding internal dependency allowance relative to base ref.
cat > "$arch_repo/scripts/rust-dependency-baseline.txt" << 'EOF'
# Baseline
spike-bold-word-starts|spike-report
spike-epub|spike-report
spike-report|
spike-shell|spike-bold-word-starts spike-epub spike-report superreader-typeset
superreader-typeset|spike-bold-word-starts
EOF
if SLOWPAGE_QUALITY_ROOT="$arch_repo" SLOWPAGE_QUALITY_SKIP_CARGO=1 \
    "$root/scripts/check-rust-architecture.sh" >/dev/null 2>"$work/arch-expand.err"; then
    fail "expected expanded internal dependency edge to be rejected"
fi
grep -F -q "Rust dependency allowance expanded: spike-bold-word-starts -> spike-report" "$work/arch-expand.err"

# Reject depending on spike-shell composition root.
cat > "$arch_repo/scripts/rust-dependency-baseline.txt" << 'EOF'
# Baseline
spike-bold-word-starts|spike-shell
spike-epub|spike-report
spike-report|
spike-shell|spike-bold-word-starts spike-epub spike-report superreader-typeset
superreader-typeset|spike-bold-word-starts
EOF
if SLOWPAGE_QUALITY_ROOT="$arch_repo" SLOWPAGE_QUALITY_SKIP_CARGO=1 \
    "$root/scripts/check-rust-architecture.sh" >/dev/null 2>"$work/arch-root.err"; then
    fail "expected dependency on spike-shell to be rejected"
fi
grep -F -q "cannot depend on the spike-shell composition root" "$work/arch-root.err"

# 4. Unit tests for lint-no-fast-models.sh
fast_repo="$work/fast-repo"
mkdir -p "$fast_repo/scripts"
cp "$root/scripts/lint-no-fast-models.sh" "$fast_repo/scripts/lint-no-fast-models.sh"
init_git_repo "$fast_repo"
printf '%s\n' \
    'Never pass a model id containing -fast or fast=true to any subagent; when a skill asks for a fast/cheap model, use composer-2.5 non-fast instead.' \
    > "$fast_repo/AGENTS.md"
git -C "$fast_repo" add AGENTS.md
git -C "$fast_repo" commit -q -m "base"

sh "$fast_repo/scripts/lint-no-fast-models.sh" >/dev/null

printf '%s\n' 'use model-x-fast for review' >> "$fast_repo/AGENTS.md"
if sh "$fast_repo/scripts/lint-no-fast-models.sh" >/dev/null 2>"$work/fast.err"; then
    fail "expected fast model id in AGENTS.md to be rejected"
fi
grep -F -q "fast model id in tracked agent text" "$work/fast.err"

# 5. Unit tests for lint-bold-word-starts.sh (negative cases in isolated fixture)
ip_repo="$work/ip-repo"
mkdir -p "$ip_repo/scripts" "$ip_repo/.cursor/rules" "$ip_repo/spikes/bold-word-starts/src"
cp "$root/scripts/lint-bold-word-starts.sh" "$ip_repo/scripts/lint-bold-word-starts.sh"
cp "$root/.cursor/rules/bold-word-starts-ip.mdc" "$ip_repo/.cursor/rules/bold-word-starts-ip.mdc"
first_banned="$(awk '/^banned-names:/ { print $2; exit }' "$root/.cursor/rules/bold-word-starts-ip.mdc")"
if [[ -z "$first_banned" ]]; then
    fail "could not read banned-names from .cursor/rules/bold-word-starts-ip.mdc"
fi

printf 'leaked term: %s\n' "$first_banned" > "$ip_repo/README.md"
if sh "$ip_repo/scripts/lint-bold-word-starts.sh" >/dev/null 2>"$work/ip-banned.err"; then
    fail "expected banned term outside rule file to be rejected"
fi
grep -F -q "banned name outside" "$work/ip-banned.err"
rm -f "$ip_repo/README.md"

printf 'fn bad_zipf_table() {}\n' > "$ip_repo/spikes/bold-word-starts/src/lib.rs"
if sh "$ip_repo/scripts/lint-bold-word-starts.sh" >/dev/null 2>"$work/ip-freq.err"; then
    fail "expected zipf/freq/period input in bold-word-starts/src to be rejected"
fi
grep -F -q "frequency or period input" "$work/ip-freq.err"

# 6. Unit tests for lint-ui-design.sh
ui_repo="$work/ui-repo"
mkdir -p "$ui_repo/apps/macos/src"
cat > "$ui_repo/apps/macos/src/ok.rs" << 'EOF'
pub fn label() {
    let _ = el().font_family(SharedString::from("Songti SC"));
    let _ = "✓";
}

#[cfg(test)]
mod tests {
    const _SAMPLE: &str = "A😀B";
}
EOF
SLOWPAGE_QUALITY_ROOT="$ui_repo" "$root/scripts/lint-ui-design.sh" >/dev/null

# Reject emoji icon in production UI code.
cat > "$ui_repo/apps/macos/src/bad_emoji.rs" << 'EOF'
pub fn icon() -> &'static str { "📚" }
EOF
if SLOWPAGE_QUALITY_ROOT="$ui_repo" "$root/scripts/lint-ui-design.sh" >/dev/null 2>"$work/ui-emoji.err"; then
    fail "expected emoji icon in apps/macos/src to be rejected"
fi
grep -F -q "banned emoji icon" "$work/ui-emoji.err"
rm -f "$ui_repo/apps/macos/src/bad_emoji.rs"

# Reject emoji icon in production code that appears AFTER an earlier #[cfg(test)] item.
cat > "$ui_repo/apps/macos/src/after_cfg_test.rs" << 'EOF'
#[cfg(test)]
fn test_helper() -> &'static str { "😀" }

pub fn prod_after_test() -> &'static str { "📚" }
EOF
if SLOWPAGE_QUALITY_ROOT="$ui_repo" "$root/scripts/lint-ui-design.sh" >/dev/null 2>"$work/ui-after-test.err"; then
    fail "expected emoji icon after #[cfg(test)] helper to be rejected"
fi
grep -F -q "banned emoji icon" "$work/ui-after-test.err"
rm -f "$ui_repo/apps/macos/src/after_cfg_test.rs"

# Reject unapproved hardcoded font name.
cat > "$ui_repo/apps/macos/src/bad_font.rs" << 'EOF'
pub fn view() {
    let _ = el().font_family(SharedString::from("Comic Sans MS"));
}
EOF
if SLOWPAGE_QUALITY_ROOT="$ui_repo" "$root/scripts/lint-ui-design.sh" >/dev/null 2>"$work/ui-font.err"; then
    fail "expected unapproved font family in apps/macos/src to be rejected"
fi
grep -F -q 'unapproved hardcoded font "Comic Sans MS"' "$work/ui-font.err"
rm -f "$ui_repo/apps/macos/src/bad_font.rs"

# 7. Unit tests for check-python-size.sh
py_repo="$work/py-repo"
mkdir -p "$py_repo/scripts"
init_git_repo "$py_repo"
printf '#!/usr/bin/env python3\nprint("ok")\n' > "$py_repo/scripts/legacy.py"
cat > "$py_repo/scripts/python-size-baseline.txt" << 'EOF'
# Baseline
scripts/legacy.py 2
EOF
git -C "$py_repo" add .
git -C "$py_repo" commit -q -m "base"

SLOWPAGE_QUALITY_ROOT="$py_repo" "$root/scripts/check-python-size.sh" >/dev/null

# Ignore Python files inside gitignored directories (e.g. nested .worktrees/).
printf '.worktrees/\n' > "$py_repo/.gitignore"
mkdir -p "$py_repo/.worktrees/nested/scripts"
printf 'print("ignored")\n' > "$py_repo/.worktrees/nested/scripts/tool.py"
SLOWPAGE_QUALITY_ROOT="$py_repo" "$root/scripts/check-python-size.sh" >/dev/null
rm -rf "$py_repo/.worktrees" "$py_repo/.gitignore"

# Reject any new Python file.
printf 'print("new")\n' > "$py_repo/scripts/new_tool.py"
if SLOWPAGE_QUALITY_ROOT="$py_repo" "$root/scripts/check-python-size.sh" >/dev/null 2>"$work/py-new.err"; then
    fail "expected new Python file to be rejected"
fi
grep -F -q "new Python file scripts/new_tool.py is forbidden" "$work/py-new.err"
rm -f "$py_repo/scripts/new_tool.py"

# Reject growing an existing Python file even if baseline is edited upward.
printf '#!/usr/bin/env python3\nprint("ok")\nprint("more")\n' > "$py_repo/scripts/legacy.py"
cat > "$py_repo/scripts/python-size-baseline.txt" << 'EOF'
# Baseline
scripts/legacy.py 3
EOF
if SLOWPAGE_QUALITY_ROOT="$py_repo" "$root/scripts/check-python-size.sh" >/dev/null 2>"$work/py-grow.err"; then
    fail "expected grown Python baseline to be rejected"
fi
grep -F -q "Python size debt grew for scripts/legacy.py from 2 to 3 lines" "$work/py-grow.err"

# Allow shrinking when baseline is tightened.
printf 'print("ok")\n' > "$py_repo/scripts/legacy.py"
cat > "$py_repo/scripts/python-size-baseline.txt" << 'EOF'
# Baseline
scripts/legacy.py 1
EOF
SLOWPAGE_QUALITY_ROOT="$py_repo" "$root/scripts/check-python-size.sh" >/dev/null

# Positive case: all-zero git push `before` SHA falls back cleanly to HEAD.
SLOWPAGE_QUALITY_BASE_REF="0000000000000000000000000000000000000000" \
    bash "$root/scripts/check-rust-source-size.sh" >/dev/null
SLOWPAGE_QUALITY_BASE_REF="0000000000000000000000000000000000000000" \
    bash "$root/scripts/check-python-size.sh" >/dev/null
SLOWPAGE_QUALITY_BASE_REF="0000000000000000000000000000000000000000" \
    SLOWPAGE_QUALITY_SKIP_CARGO=1 \
    bash "$root/scripts/check-rust-architecture.sh" >/dev/null

echo "test-governance-scripts: ok"
