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

if ! python3 - "$ROOT_MANIFEST" "$TYPESET_MANIFEST" "$BASELINE" <<'PY'
from concurrent.futures import ThreadPoolExecutor
import json
import re
import subprocess
import sys

root_manifest, typeset_manifest, baseline_path = sys.argv[1:4]


def fetch_metadata(manifest):
    proc = subprocess.run(
        ["cargo", "metadata", "--manifest-path", manifest, "--locked", "--format-version", "1"],
        capture_output=True,
        text=True,
    )
    return manifest, proc


def load_metadata(manifests):
    with ThreadPoolExecutor(max_workers=len(manifests)) as pool:
        completed = list(pool.map(fetch_metadata, manifests))
    results = {}
    for manifest, proc in completed:
        if proc.returncode != 0:
            if proc.stderr:
                sys.stderr.write(proc.stderr)
            sys.exit(proc.returncode)
        results[manifest] = json.loads(proc.stdout)
    return results


def analyze_workspace(meta):
    pkgs = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    resolved_normal_cache = {}

    def resolved_normal_deps(pid):
        cached = resolved_normal_cache.get(pid)
        if cached is not None:
            return cached
        out = [
            (d["pkg"], d["name"], pkgs[d["pkg"]]["name"])
            for d in nodes[pid]["deps"]
            if any(dk.get("kind") is None for dk in d.get("dep_kinds", []))
        ]
        resolved_normal_cache[pid] = out
        return out

    def compute_normal_closure(root_pid):
        enabled_feats = {root_pid: set()}
        enabled_opt_deps = {root_pid: set()}
        weak_dep_feats = {}
        strong_dep_feats = {}
        active_pids = {root_pid}

        if "default" in pkgs[root_pid].get("features", {}):
            enabled_feats[root_pid].add("default")

        def active_declared_normal_deps(pid):
            pkg = pkgs[pid]
            opt_enabled = enabled_opt_deps.setdefault(pid, set())
            res_deps = resolved_normal_deps(pid)
            matched = []
            for decl in pkg.get("dependencies", []):
                if decl.get("kind") is not None:
                    continue
                rename = decl.get("rename")
                dep_key = rename or decl["name"]
                if decl.get("optional", False) and dep_key not in opt_enabled:
                    continue
                if rename:
                    expected_extern = rename.replace("-", "_")
                    cands = [
                        dpid
                        for (dpid, ext, pname) in res_deps
                        if pname == decl["name"] and ext == expected_extern
                    ]
                    if not cands:
                        cands = [dpid for (dpid, _, pname) in res_deps if pname == decl["name"]]
                else:
                    cands = [dpid for (dpid, _, pname) in res_deps if pname == decl["name"]]
                for dpid in cands:
                    matched.append((dep_key, decl, dpid))
            return matched

        changed = True
        while changed:
            changed = False
            for pid in list(active_pids):
                pkg = pkgs[pid]
                feats_map = pkg.get("features", {})
                opt_dep_keys = {
                    (d.get("rename") or d["name"])
                    for d in pkg.get("dependencies", [])
                    if d.get("kind") is None and d.get("optional", False)
                }
                cur_feats = enabled_feats.setdefault(pid, set())
                cur_opts = enabled_opt_deps.setdefault(pid, set())

                for feat in list(cur_feats):
                    for spec in feats_map.get(feat, []):
                        if spec.startswith("dep:"):
                            dk = spec[4:]
                            if dk not in cur_opts:
                                cur_opts.add(dk)
                                changed = True
                        elif "?/" in spec:
                            dk, sf = spec.split("?/", 1)
                            s = weak_dep_feats.setdefault((pid, dk), set())
                            if sf not in s:
                                s.add(sf)
                                changed = True
                        elif "/" in spec:
                            dk, sf = spec.split("/", 1)
                            if dk in opt_dep_keys and dk not in cur_opts:
                                cur_opts.add(dk)
                                changed = True
                            s = strong_dep_feats.setdefault((pid, dk), set())
                            if sf not in s:
                                s.add(sf)
                                changed = True
                        else:
                            if spec in feats_map and spec not in cur_feats:
                                cur_feats.add(spec)
                                changed = True
                            if spec in opt_dep_keys and spec not in cur_opts:
                                cur_opts.add(spec)
                                changed = True

                for dep_key, decl, dpid in active_declared_normal_deps(pid):
                    if dpid not in active_pids:
                        active_pids.add(dpid)
                        enabled_feats.setdefault(dpid, set())
                        enabled_opt_deps.setdefault(dpid, set())
                        changed = True
                    df = enabled_feats.setdefault(dpid, set())
                    if decl.get("uses_default_features", True) and "default" in pkgs[dpid].get(
                        "features", {}
                    ):
                        if "default" not in df:
                            df.add("default")
                            changed = True
                    for sf in decl.get("features", []):
                        if sf not in df:
                            df.add(sf)
                            changed = True
                    for sf in strong_dep_feats.get((pid, dep_key), ()):
                        if sf not in df:
                            df.add(sf)
                            changed = True
                    for sf in weak_dep_feats.get((pid, dep_key), ()):
                        if sf not in df:
                            df.add(sf)
                            changed = True

        direct_names = sorted({pkgs[dpid]["name"] for _, _, dpid in active_declared_normal_deps(root_pid)})
        trans_names = sorted({pkgs[x]["name"] for x in active_pids if x != root_pid})
        return direct_names, trans_names

    ws_names = []
    closures = {}
    for pid in meta["workspace_members"]:
        name = pkgs[pid]["name"]
        ws_names.append(name)
        closures[name] = compute_normal_closure(pid)
    return ws_names, closures


metadata_by_manifest = load_metadata([root_manifest, typeset_manifest])
root_ws, root_closures = analyze_workspace(metadata_by_manifest[root_manifest])
typeset_ws, typeset_closures = analyze_workspace(metadata_by_manifest[typeset_manifest])

workspace_packages = sorted(set(root_ws) | set(typeset_ws))

dependency_expectations = []
with open(baseline_path, "r", encoding="utf-8") as fh:
    for raw in fh:
        line = raw.rstrip("\r\n")
        stripped = line.lstrip()
        if not stripped or stripped.startswith("#"):
            continue
        pkg, expected = line.split("|", 1)
        dependency_expectations.append((pkg, expected))

expected_packages = sorted({pkg for pkg, _ in dependency_expectations})

failed = 0
if workspace_packages != expected_packages:
    sys.stderr.write("error: Rust architecture inventory does not cover both workspaces\n")
    sys.stderr.write("  expected inventory:\n" + "\n".join(expected_packages) + "\n")
    sys.stderr.write("  actual workspaces:\n" + "\n".join(workspace_packages) + "\n")
    failed = 1


def closure_for(package):
    if package == "slowpage-typeset":
        return typeset_closures.get(package, ([], []))
    return root_closures.get(package, ([], []))


for package, expected in dependency_expectations:
    direct_names, _ = closure_for(package)
    actual = " ".join(d for d in direct_names if d.startswith("spike-") or d == "slowpage-typeset")
    if actual != expected:
        sys.stderr.write(
            f"error: {package} normal internal dependencies\n"
            f"  expected: {expected or '<none>'}\n"
            f"  actual:   {actual or '<none>'}\n"
        )
        failed = 1

# Headless core crates must never pull in NSH or AppKit/Cocoa UI crates.
forbidden_checks = [
    ("slowpage-typeset", (r"^nsh-", r"^objc2($|-)", r"^block2$")),
    ("spike-bold-word-starts", (r"^nsh-", r"^objc2($|-)", r"^block2$")),
    ("spike-library", (r"^nsh-", r"^objc2($|-)", r"^block2$")),
    ("spike-report", (r"^nsh-", r"^objc2($|-)", r"^block2$")),
    ("spike-epub", (r"^nsh-", r"^objc2($|-)", r"^block2$")),
    ("spike-pdf", (r"^nsh-", r"^objc2($|-)", r"^block2$")),
    ("spike-icon", (r"^nsh-", r"^objc2($|-)", r"^block2$")),
    # spike-measure uses blitz/CoreText for headless measurement, never NSH or AppKit.
    ("spike-measure", (r"^nsh-", r"^objc2-app-kit$")),
]

for package, patterns in forbidden_checks:
    _, trans_names = closure_for(package)
    for pattern in patterns:
        regex = re.compile(pattern)
        hits = [dep for dep in trans_names if regex.search(dep)]
        if hits:
            sys.stderr.write(
                f"error: {package} must not pull in forbidden UI/NSH dependency ({pattern}):\n"
                + "\n".join(hits)
                + "\n"
            )
            failed = 1

sys.exit(failed)
PY
then
    failed=1
fi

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
