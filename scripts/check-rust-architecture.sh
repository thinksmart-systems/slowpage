#!/usr/bin/env bash
set -euo pipefail

ROOT="${SLOWPAGE_QUALITY_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
BASELINE="${SLOWPAGE_QUALITY_BASELINE:-$ROOT/scripts/rust-dependency-baseline.txt}"
BASELINE_REL="scripts/rust-dependency-baseline.txt"
ROOT_MANIFEST="$ROOT/Cargo.toml"
TYPESET_MANIFEST="$ROOT/crates/slowpage-typeset/Cargo.toml"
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

validate_dependency_baseline() {
    local baseline="$1"
    awk -F '|' '
        /^[[:space:]]*#/ || /^[[:space:]]*$/ { next }
        NF != 2 {
            printf "error: dependency baseline line %d must contain exactly one | separator\n", NR > "/dev/stderr"
            failed = 1
            next
        }
        $1 !~ /^(spike-[a-z0-9-]+|slowpage-typeset)$/ {
            printf "error: dependency baseline line %d has invalid package %s\n", NR, $1 > "/dev/stderr"
            failed = 1
        }
        previous_package != "" && $1 <= previous_package {
            printf "error: dependency baseline packages must be unique and sorted: %s\n", $1 > "/dev/stderr"
            failed = 1
        }
        {
            previous_package = $1
            if ($2 ~ /^ / || $2 ~ / $/ || $2 ~ /  /) {
                printf "error: dependency baseline for %s has invalid spacing\n", $1 > "/dev/stderr"
                failed = 1
            }
            count = split($2, dependencies, " ")
            previous_dependency = ""
            for (i = 1; i <= count; i++) {
                dependency = dependencies[i]
                if (dependency == "") {
                    continue
                }
                if (dependency == "spike-shell") {
                    printf "error: %s cannot depend on the spike-shell composition root\n", $1 > "/dev/stderr"
                    failed = 1
                } else if (dependency !~ /^(spike-[a-z0-9-]+|slowpage-typeset)$/) {
                    printf "error: dependency baseline for %s has invalid dependency %s\n", $1, dependency > "/dev/stderr"
                    failed = 1
                }
                if (previous_dependency != "" && dependency <= previous_dependency) {
                    printf "error: dependencies for %s must be unique and sorted: %s\n", $1, dependency > "/dev/stderr"
                    failed = 1
                }
                previous_dependency = dependency
            }
        }
        END { exit failed }
    ' "$baseline"
}

manifest_for_package() {
    case "$1" in
        slowpage-typeset) printf '%s\n' "$TYPESET_MANIFEST" ;;
        *) printf '%s\n' "$ROOT_MANIFEST" ;;
    esac
}

direct_internal_dependencies() {
    local pkg="$1"
    local manifest
    manifest="$(manifest_for_package "$pkg")"
    cargo tree --manifest-path "$manifest" -p "$pkg" --locked --depth 1 --edges normal --prefix none \
        --no-dedupe \
        | awk 'NR > 1 && ($1 ~ /^spike-/ || $1 == "slowpage-typeset") { print $1 }' \
        | sort -u \
        | paste -sd ' ' -
}

transitive_normal_dependencies() {
    local pkg="$1"
    local manifest
    manifest="$(manifest_for_package "$pkg")"
    cargo tree --manifest-path "$manifest" -p "$pkg" --locked --edges normal --prefix none \
        | awk 'NR > 1 { print $1 }' \
        | sort -u
}

check_dependencies() {
    local package="$1"
    local expected="$2"
    local actual
    actual="$(direct_internal_dependencies "$package")"
    if [[ "$actual" != "$expected" ]]; then
        printf 'error: %s normal internal dependencies\n  expected: %s\n  actual:   %s\n' \
            "$package" "${expected:-<none>}" "${actual:-<none>}" >&2
        failed=1
    fi
}

check_forbidden_transitive() {
    local package="$1"
    shift
    local deps
    deps="$(transitive_normal_dependencies "$package")"
    local pattern
    for pattern in "$@"; do
        local hit
        hit="$(printf '%s\n' "$deps" | grep -E "$pattern" || true)"
        if [[ -n "$hit" ]]; then
            printf 'error: %s must not pull in forbidden UI/NSH dependency (%s):\n%s\n' \
                "$package" "$pattern" "$hit" >&2
            failed=1
        fi
    done
}

cd "$ROOT"

validate_dependency_baseline "$BASELINE"

if ! "${git_command[@]}" cat-file -e "$base_ref^{commit}" 2>/dev/null; then
    printf 'error: Rust dependency ratchet base is not a commit: %s\n' "$base_ref" >&2
    exit 1
fi

if "${git_command[@]}" cat-file -e "$base_ref:$BASELINE_REL" 2>/dev/null; then
    "${git_command[@]}" show "$base_ref:$BASELINE_REL" \
        | awk -F '|' '
            /^[[:space:]]*#/ || /^[[:space:]]*$/ { next }
            {
                pkg = ($1 == "superreader-typeset") ? "slowpage-typeset" : $1
                n = split($2, deps, " ")
                for (i = 1; i <= n; i++) {
                    if (deps[i] == "superreader-typeset") deps[i] = "slowpage-typeset"
                }
                # insertion-sort deps
                for (i = 2; i <= n; i++) {
                    key = deps[i]
                    j = i - 1
                    while (j >= 1 && deps[j] > key) {
                        deps[j + 1] = deps[j]
                        j--
                    }
                    deps[j + 1] = key
                }
                out = ""
                for (i = 1; i <= n; i++) {
                    if (deps[i] != "") out = (out == "" ? deps[i] : out " " deps[i])
                }
                printf "%s|%s\n", pkg, out
            }
        ' \
        | LC_ALL=C sort >"$base_baseline"
    validate_dependency_baseline "$base_baseline"
    awk -F '|' '
        /^[[:space:]]*#/ || /^[[:space:]]*$/ { next }
        NR == FNR {
            count = split($2, dependencies, " ")
            for (i = 1; i <= count; i++) {
                if (dependencies[i] != "") {
                    previous[$1 SUBSEP dependencies[i]] = 1
                }
            }
            next
        }
        {
            count = split($2, dependencies, " ")
            for (i = 1; i <= count; i++) {
                dependency = dependencies[i]
                if (dependency != "" && !(($1 SUBSEP dependency) in previous)) {
                    printf "error: Rust dependency allowance expanded: %s -> %s\n", $1, dependency > "/dev/stderr"
                    failed = 1
                }
            }
        }
        END { exit failed }
    ' "$base_baseline" "$BASELINE"
else
    printf 'Rust dependency ratchet baseline established relative to %s.\n' "$base_ref"
fi

if [[ "${SLOWPAGE_QUALITY_SKIP_CARGO:-0}" == "1" ]]; then
    printf 'Rust architecture baseline check passed (cargo tree skipped).\n'
    exit 0
fi

dependency_expectations=()
while IFS= read -r expectation; do
    if [[ -z "$expectation" || "$expectation" == \#* ]]; then
        continue
    fi
    dependency_expectations+=("$expectation")
done < "$BASELINE"

expected_packages="$({
    for expectation in "${dependency_expectations[@]}"; do
        printf '%s\n' "${expectation%%|*}"
    done
} | sort -u)"

workspace_packages="$({
    cargo tree --manifest-path "$ROOT_MANIFEST" --workspace --locked --depth 0 --prefix none \
        | awk 'NF { print $1 }'
    cargo tree --manifest-path "$TYPESET_MANIFEST" --workspace --locked --depth 0 --prefix none \
        | awk 'NF { print $1 }'
} | sort -u)"

if [[ "$workspace_packages" != "$expected_packages" ]]; then
    printf 'error: Rust architecture inventory does not cover both workspaces\n' >&2
    printf '  expected inventory:\n%s\n' "$expected_packages" >&2
    printf '  actual workspaces:\n%s\n' "$workspace_packages" >&2
    failed=1
fi

for expectation in "${dependency_expectations[@]}"; do
    check_dependencies "${expectation%%|*}" "${expectation#*|}"
done

# Headless core crates must never pull in NSH or AppKit/Cocoa UI crates.
for pkg in slowpage-typeset spike-bold-word-starts spike-library spike-report spike-epub spike-pdf spike-icon; do
    check_forbidden_transitive "$pkg" '^nsh-' '^objc2($|-)' '^block2$'
done

# spike-measure uses blitz/CoreText for headless measurement, never NSH or AppKit.
check_forbidden_transitive spike-measure '^nsh-' '^objc2-app-kit$'

# Source-level boundary guard on pure headless crates (no nsh/AppKit even in tests).
if grep -R -n -E 'nsh_core|nsh_base|nsh_platform_macos|objc2_app_kit' \
    crates/slowpage-typeset/src \
    crates/bold-word-starts/src >&2
then
    printf 'error: headless core crate source references a forbidden UI/NSH module\n' >&2
    failed=1
fi

if [[ "$failed" -ne 0 ]]; then
    exit 1
fi

printf 'Rust architecture dependency gate passed.\n'
