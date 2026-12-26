#!/usr/bin/env bash
set -euo pipefail

ROOT="${SLOWPAGE_QUALITY_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
BASELINE="${SLOWPAGE_QUALITY_BASELINE:-$ROOT/scripts/rust-source-size-baseline.txt}"
BASELINE_REL="scripts/rust-source-size-baseline.txt"
MAX_LINES=1200

export LC_ALL=C

inventory="$(mktemp)"
base_baseline="$(mktemp)"
trap 'rm -f "$inventory" "$base_baseline"' EXIT

git_command=(git -C "$ROOT")
if [[ -n "${SLOWPAGE_QUALITY_GIT_DIR:-}" ]]; then
    git_command=(git --git-dir="$SLOWPAGE_QUALITY_GIT_DIR")
fi
base_ref="${SLOWPAGE_QUALITY_BASE_REF:-HEAD}"
if [[ "$base_ref" == "0000000000000000000000000000000000000000" ]]; then
    base_ref="HEAD"
fi

cd "$ROOT"
search_dirs=()
for dir in apps spikes crates; do
    if [[ -d "$dir" ]]; then
        search_dirs+=("$dir")
    fi
done

if [[ "${#search_dirs[@]}" -gt 0 ]]; then
    python3 - "${search_dirs[@]}" > "$inventory" <<'PY'
import os
import sys

entries = []
for top in sys.argv[1:]:
    try:
        pkg_entries = list(os.scandir(top))
    except OSError:
        continue
    for pkg in pkg_entries:
        if not pkg.is_dir(follow_symlinks=False):
            continue
        src_root = os.path.join(top, pkg.name, "src")
        if os.path.islink(src_root) or not os.path.isdir(src_root):
            continue
        for dirpath, dirnames, filenames in os.walk(src_root, followlinks=False):
            dirnames[:] = [d for d in dirnames if not os.path.islink(os.path.join(dirpath, d))]
            for name in filenames:
                if not name.endswith(".rs"):
                    continue
                full = os.path.join(dirpath, name)
                if os.path.islink(full) or not os.path.isfile(full):
                    continue
                with open(full, "rb") as fh:
                    lines = fh.read().count(b"\n")
                rel = full.replace(os.sep, "/")
                entries.append((rel, lines))

entries.sort(key=lambda item: item[0].encode("utf-8"))
out = sys.stdout
for rel, lines in entries:
    out.write(f"{rel} {lines}\n")
PY
else
    : > "$inventory"
fi

awk -v max="$MAX_LINES" '
    NR == FNR {
        if ($0 ~ /^[[:space:]]*#/ || NF == 0) {
            next
        }
        if (NF != 2 || $2 !~ /^[0-9]+$/) {
            printf "error: baseline line %d must be \"<path> <lines>\"\n", FNR > "/dev/stderr"
            failed = 1
            next
        }
        if (prev != "" && $1 <= prev) {
            printf "error: baseline paths must be unique and sorted: %s\n", $1 > "/dev/stderr"
            failed = 1
        }
        prev = $1
        limit[$1] = $2 + 0
        next
    }
    {
        path = $1
        lines = $2 + 0
        seen[path] = 1
        if (path in limit && limit[path] <= max) {
            printf "error: %s has a stale <= %d-line debt limit; remove or correct it\n", path, max > "/dev/stderr"
            failed = 1
        } else if (path in limit && lines <= max) {
            printf "error: %s is %d lines; remove its debt entry now that it is <= %d\n", path, lines, max > "/dev/stderr"
            failed = 1
        } else if (lines > max && !(path in limit)) {
            printf "error: %s is %d lines; new Rust files must be <= %d lines\n", path, lines, max > "/dev/stderr"
            failed = 1
        } else if (path in limit && lines != limit[path]) {
            printf "error: %s is %d lines but its ratchet is %d; update the baseline in the same change\n", path, lines, limit[path] > "/dev/stderr"
            failed = 1
        }
    }
    END {
        for (path in limit) {
            if (!(path in seen)) {
                printf "error: baseline entry %s no longer exists; remove it\n", path > "/dev/stderr"
                failed = 1
            }
        }
        exit failed
    }
' "$BASELINE" "$inventory"

if ! "${git_command[@]}" cat-file -e "$base_ref^{commit}" 2>/dev/null; then
    printf 'error: Rust source-size ratchet base is not a commit: %s\n' "$base_ref" >&2
    exit 1
fi

if "${git_command[@]}" cat-file -e "$base_ref:$BASELINE_REL" 2>/dev/null; then
    "${git_command[@]}" show "$base_ref:$BASELINE_REL" >"$base_baseline"
    awk -v max="$MAX_LINES" '
        NR == FNR {
            if ($0 ~ /^[[:space:]]*#/ || NF == 0) {
                next
            }
            previous[$1] = $2 + 0
            next
        }
        $0 ~ /^[[:space:]]*#/ || NF == 0 { next }
        !($1 in previous) {
            printf "error: %s is a new Rust source-size debt entry; split it to <= %d lines\n", $1, max > "/dev/stderr"
            failed = 1
            next
        }
        ($2 + 0) > previous[$1] {
            printf "error: %s source-size debt grew from %d to %d lines\n", $1, previous[$1], $2 > "/dev/stderr"
            failed = 1
        }
        END { exit failed }
    ' "$base_baseline" "$BASELINE"
else
    printf 'Rust source-size ratchet baseline established relative to %s.\n' "$base_ref"
fi

printf 'Rust source-size ratchet passed (%s-line target).\n' "$MAX_LINES"
