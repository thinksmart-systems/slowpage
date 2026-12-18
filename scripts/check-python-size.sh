#!/usr/bin/env bash
set -euo pipefail

# Ratchet enforcing Slowpage's "no new Python automation" policy (docs/tooling.md):
# - Zero new Python files (*.py or Python-shebang scripts under scripts/).
# - Existing baselined Python files may never grow in LOC (and baseline may only shrink).

ROOT="${SLOWPAGE_QUALITY_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
BASELINE="${SLOWPAGE_QUALITY_PYTHON_BASELINE:-$ROOT/scripts/python-size-baseline.txt}"
BASELINE_REL="scripts/python-size-baseline.txt"
failed=0

export LC_ALL=C

base_baseline="$(mktemp)"
trap 'rm -f "$base_baseline"' EXIT

git_command=(git -C "$ROOT")
if [[ -n "${SLOWPAGE_QUALITY_GIT_DIR:-}" ]]; then
    git_command=(git --git-dir="$SLOWPAGE_QUALITY_GIT_DIR")
fi
base_ref="${SLOWPAGE_QUALITY_BASE_REF:-HEAD}"
if [[ "$base_ref" == "0000000000000000000000000000000000000000" ]]; then
    base_ref="HEAD"
fi

if [[ ! -f "$BASELINE" ]]; then
    printf 'error: missing Python baseline: %s\n' "$BASELINE" >&2
    exit 1
fi

validate_baseline() {
    local file="$1"
    awk '
        /^[[:space:]]*#/ || /^[[:space:]]*$/ { next }
        NF != 2 {
            printf "error: Python baseline line %d must have 2 fields\n", NR > "/dev/stderr"
            failed = 1
            next
        }
        $2 !~ /^[0-9]+$/ {
            printf "error: Python baseline line %d has non-numeric line count %s\n", NR, $2 > "/dev/stderr"
            failed = 1
        }
        prev != "" && $1 <= prev {
            printf "error: Python baseline paths must be unique and sorted: %s\n", $1 > "/dev/stderr"
            failed = 1
        }
        { prev = $1 }
        END { exit failed }
    ' "$file"
}

validate_baseline "$BASELINE"

if ! "${git_command[@]}" cat-file -e "$base_ref^{commit}" 2>/dev/null; then
    printf 'error: Python size ratchet base is not a commit: %s\n' "$base_ref" >&2
    exit 1
fi

if "${git_command[@]}" cat-file -e "$base_ref:$BASELINE_REL" 2>/dev/null; then
    "${git_command[@]}" show "$base_ref:$BASELINE_REL" >"$base_baseline"
    validate_baseline "$base_baseline"
    removed_blobs="$(mktemp)"
    while IFS=' ' read -r old_path old_limit; do
        [[ -z "$old_path" || "$old_path" == \#* ]] && continue
        if ! awk -v p="$old_path" '/^[[:space:]]*#/ || /^[[:space:]]*$/ { next } $1 == p { found=1; exit } END { exit !found }' "$BASELINE"; then
            if old_sha="$("${git_command[@]}" rev-parse --verify "$base_ref:$old_path" 2>/dev/null)"; then
                printf '%s %s %s\n' "$old_sha" "$old_limit" "$old_path" >>"$removed_blobs"
            fi
        fi
    done <"$base_baseline"
    while IFS=' ' read -r new_path new_limit; do
        [[ -z "$new_path" || "$new_path" == \#* ]] && continue
        old_limit="$(awk -v p="$new_path" '/^[[:space:]]*#/ || /^[[:space:]]*$/ { next } $1 == p { print $2; exit }' "$base_baseline")"
        if [[ -n "$old_limit" ]]; then
            if (( new_limit > old_limit )); then
                printf 'error: Python size debt grew for %s from %d to %d lines\n' "$new_path" "$old_limit" "$new_limit" >&2
                failed=1
            fi
        else
            matched_rename=0
            if [[ -f "$ROOT/$new_path" && -s "$removed_blobs" ]]; then
                new_sha="$("${git_command[@]}" hash-object "$ROOT/$new_path")"
                match_line="$(awk -v s="$new_sha" '$1 == s { print NR, $2; exit }' "$removed_blobs")"
                if [[ -n "$match_line" ]]; then
                    match_nr="${match_line%% *}"
                    match_limit="${match_line#* }"
                    if (( new_limit <= match_limit )); then
                        matched_rename=1
                        awk -v nr="$match_nr" 'NR != nr' "$removed_blobs" >"$removed_blobs.tmp"
                        mv "$removed_blobs.tmp" "$removed_blobs"
                    fi
                fi
            fi
            if [[ "$matched_rename" -eq 0 ]]; then
                printf 'error: new Python file added to baseline: %s (new automation must not be Python)\n' "$new_path" >&2
                failed=1
            fi
        fi
    done <"$BASELINE"
    rm -f "$removed_blobs" "$removed_blobs.tmp"
fi

cd "$ROOT"

# Collect repository-owned tracked and non-ignored untracked Python files.
actual_files="$(mktemp)"
baseline_files="$(mktemp)"
trap 'rm -f "$base_baseline" "$actual_files" "$baseline_files"' EXIT

{
    git ls-files --cached --others --exclude-standard -- '*.py'
    while IFS= read -r script; do
        [[ -z "$script" || ! -f "$script" ]] && continue
        first_line="$(head -n 1 "$script" 2>/dev/null || true)"
        if [[ "$first_line" == '#!'*python* ]]; then
            printf '%s\n' "$script"
        fi
    done < <(git ls-files --cached --others --exclude-standard -- 'scripts/*' | grep -v '\.py$' || true)
} | sort -u > "$actual_files"

awk '/^[[:space:]]*#/ || /^[[:space:]]*$/ { next } { print $1 }' "$BASELINE" > "$baseline_files"

# Reject any Python file not listed in baseline.
while IFS= read -r path; do
    [[ -z "$path" ]] && continue
    if ! grep -Fxq "$path" "$baseline_files"; then
        printf 'error: new Python file %s is forbidden (new automation must not be Python)\n' "$path" >&2
        failed=1
    fi
done < "$actual_files"

# Verify every baselined file exists and matches its exact line count ratchet.
while IFS=' ' read -r path limit; do
    [[ -z "$path" || "$path" == \#* ]] && continue
    if [[ ! -f "$path" ]]; then
        printf 'error: baselined Python file %s no longer exists; remove it from %s\n' "$path" "$BASELINE_REL" >&2
        failed=1
        continue
    fi
    lines="$(wc -l < "$path" | tr -d ' ')"
    if [[ "$lines" -gt "$limit" ]]; then
        printf 'error: %s is %d lines (baseline %d); Python files must not grow\n' "$path" "$lines" "$limit" >&2
        failed=1
    elif [[ "$lines" -lt "$limit" ]]; then
        printf 'error: %s shrunk to %d lines (baseline %d); tighten %s in the same change\n' "$path" "$lines" "$limit" "$BASELINE_REL" >&2
        failed=1
    fi
done < "$BASELINE"

if [[ "$failed" -ne 0 ]]; then
    exit 1
fi

printf 'Python file-count and size ratchet passed.\n'
