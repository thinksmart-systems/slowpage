# Slowpage task entry point (see docs/tooling.md).

manifest := "Cargo.toml"
typeset_manifest := "crates/slowpage-typeset/Cargo.toml"

set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

default:
    @just --list

build:
    cargo build --locked --manifest-path {{manifest}} -p spike-shell --release

test:
    #!/usr/bin/env bash
    set -euo pipefail
    if cargo nextest --version >/dev/null 2>&1; then
        cargo nextest run --locked --manifest-path {{manifest}} \
            -p spike-report -p spike-epub -p spike-bold-word-starts \
            -p spike-library -p spike-icon -p spike-pdf -p spike-shell
        cargo test --locked --manifest-path {{manifest}} -p spike-shell --test material_host
        cargo nextest run --locked --manifest-path {{typeset_manifest}}
    else
        cargo test --locked --manifest-path {{manifest}} -p spike-report -p spike-epub --lib
        cargo test --locked --manifest-path {{manifest}} -p spike-bold-word-starts -p spike-library -p spike-icon
        cargo test --locked --manifest-path {{manifest}} -p spike-pdf --lib
        cargo test --locked --manifest-path {{manifest}} -p spike-shell --lib -- --test-threads=1
        cargo test --locked --manifest-path {{manifest}} -p spike-shell --test material_host
        cargo test --locked --manifest-path {{typeset_manifest}}
    fi
    if [[ "$(uname -s)" == Darwin ]]; then bash scripts/test-updater.sh; fi
    node spikes/justify/harvest.test.js
    bash scripts/check-reader-bundle.test.sh
    bash scripts/promote-stable.test.sh
    bash scripts/test-governance-scripts.sh

fmt:
    cargo fmt --manifest-path {{manifest}} --all
    cargo fmt --manifest-path {{typeset_manifest}}

fmt-check:
    cargo fmt --manifest-path {{manifest}} --all -- --check
    cargo fmt --manifest-path {{typeset_manifest}} -- --check

lint:
    scripts/lint-no-fast-models.sh
    scripts/lint-ui-design.sh
    scripts/check-python-size.sh
    scripts/check-rust-source-size.sh
    scripts/check-rust-architecture.sh
    cargo clippy --locked --manifest-path {{manifest}} \
        -p spike-report -p spike-bold-word-starts -p spike-library \
        -p spike-icon -p spike-epub -p spike-measure -p spike-shell \
        --all-targets --features spike-library/fixture -- -D warnings
    cargo clippy --locked --manifest-path {{manifest}} -p spike-pdf --lib -- -D warnings
    cargo clippy --locked --manifest-path {{typeset_manifest}} --all-targets -- -D warnings

doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --manifest-path {{manifest}} --workspace --no-deps

fast-check:
    #!/usr/bin/env bash
    set -euo pipefail
    tmp="$(mktemp -d)"
    trap 'rm -rf "$tmp"' EXIT
    gates=(
        fmt-check
        source-size
        arch
        test-governance
        bold-word-starts-ip
        python-size
        ui-design
        ast-check
    )
    pids=()
    for gate in "${gates[@]}"; do
        just --justfile "{{justfile()}}" "$gate" >"$tmp/$gate.log" 2>&1 &
        pids+=("$!")
    done
    failed=0
    for i in "${!gates[@]}"; do
        gate="${gates[$i]}"
        if ! wait "${pids[$i]}"; then
            printf '=== fast-check FAILED: %s ===\n' "$gate" >&2
            cat "$tmp/$gate.log" >&2
            failed=1
        fi
    done
    if [[ "$failed" -ne 0 ]]; then
        exit 1
    fi
    printf 'fast-check passed (%d gates in parallel).\n' "${#gates[@]}"

verify-fast base="origin/main":
    #!/usr/bin/env bash
    set -euo pipefail
    base="{{base}}"
    all_crates=0
    if ! git rev-parse --verify "$base^{commit}" >/dev/null 2>&1; then
        if [[ "$base" != "origin/main" ]]; then
            printf 'error: verify-fast: base ref is not a commit: %s\n' "$base" >&2
            exit 1
        fi
        printf 'verify-fast: default base ref %s not found; verifying all crates.\n' "$base" >&2
        changed=""
        all_crates=1
    elif merge_base="$(git merge-base "$base" HEAD 2>/dev/null)"; then
        changed="$(
            {
                git -c core.quotePath=false diff --name-only --no-renames "$merge_base" HEAD
                git -c core.quotePath=false diff --name-only --no-renames
                git -c core.quotePath=false diff --cached --name-only --no-renames
                git -c core.quotePath=false ls-files --others --exclude-standard
            } | awk 'NF' | sort -u
        )"
    else
        printf 'verify-fast: no merge-base for %s; verifying all crates.\n' "$base" >&2
        changed=""
        all_crates=1
    fi
    just --justfile "{{justfile()}}" fast-check

    t_report=0 t_bold=0 t_library=0 t_icon=0 t_epub=0 t_measure=0 t_pdf=0 t_shell=0 t_typeset=0
    if [[ "$all_crates" -eq 0 ]]; then
        while IFS= read -r path; do
            [[ -z "$path" ]] && continue
            case "$path" in
                Cargo.toml|Cargo.lock|rust-toolchain.toml|.cargo/*|.config/*|clippy.toml)
                    all_crates=1
                    break
                    ;;
                apps/macos/*) t_shell=1; t_library=1 ;;
                crates/report/*) t_report=1 ;;
                crates/pdf/fixtures/*) t_pdf=1; t_shell=1 ;;
                crates/pdf/*) t_pdf=1 ;;
                crates/epub/*) t_epub=1 ;;
                crates/measure/*) t_measure=1 ;;
                crates/bold-word-starts/*) t_bold=1 ;;
                crates/icon/*) t_icon=1 ;;
                crates/library/fixtures/*) t_library=1; t_epub=1; t_pdf=1; t_shell=1 ;;
                crates/library/*) t_library=1 ;;
                crates/slowpage-typeset/*) t_typeset=1 ;;
                spikes/*) t_shell=1; t_typeset=1 ;;
                assets/*) t_shell=1; t_icon=1 ;;
                docs/design/typeset/*) t_typeset=1 ;;
                docs/prototypes/reading-view/*) t_shell=1 ;;
                fuzz/*) t_typeset=1 ;;
            esac
        done <<< "$changed"
    fi

    if [[ "$all_crates" -eq 1 ]]; then
        t_report=1 t_bold=1 t_library=1 t_icon=1 t_epub=1 t_measure=1 t_pdf=1 t_shell=1 t_typeset=1
    fi

    clippy_all_args=()
    clippy_features=()
    test_args=()
    selected=()
    if [[ "$t_report" -eq 1 ]]; then clippy_all_args+=(-p spike-report); test_args+=(-p spike-report); selected+=(spike-report); fi
    if [[ "$t_bold" -eq 1 ]]; then clippy_all_args+=(-p spike-bold-word-starts); test_args+=(-p spike-bold-word-starts); selected+=(spike-bold-word-starts); fi
    if [[ "$t_library" -eq 1 ]]; then
        clippy_all_args+=(-p spike-library)
        clippy_features=(--features spike-library/fixture)
        test_args+=(-p spike-library)
        selected+=(spike-library)
    fi
    if [[ "$t_icon" -eq 1 ]]; then clippy_all_args+=(-p spike-icon); test_args+=(-p spike-icon); selected+=(spike-icon); fi
    if [[ "$t_epub" -eq 1 ]]; then clippy_all_args+=(-p spike-epub); test_args+=(-p spike-epub); selected+=(spike-epub); fi
    if [[ "$t_measure" -eq 1 ]]; then clippy_all_args+=(-p spike-measure); selected+=(spike-measure); fi
    if [[ "$t_pdf" -eq 1 ]]; then test_args+=(-p spike-pdf); selected+=(spike-pdf); fi
    if [[ "$t_shell" -eq 1 ]]; then clippy_all_args+=(-p spike-shell); test_args+=(-p spike-shell); selected+=(spike-shell); fi
    if [[ "$t_typeset" -eq 1 ]]; then selected+=(slowpage-typeset); fi

    if [[ "${#selected[@]}" -eq 0 ]]; then
        printf 'verify-fast: no Rust crates changed relative to %s; fast-check passed.\n' "$base"
        exit 0
    fi
    printf 'verify-fast: checking affected crates: %s\n' "${selected[*]}"

    if [[ "${#clippy_all_args[@]}" -gt 0 ]]; then
        cargo clippy --locked --manifest-path {{manifest}} \
            "${clippy_all_args[@]}" --all-targets ${clippy_features[@]+"${clippy_features[@]}"} -- -D warnings
    fi
    if [[ "$t_pdf" -eq 1 ]]; then
        cargo clippy --locked --manifest-path {{manifest}} -p spike-pdf --lib -- -D warnings
    fi
    if [[ "$t_typeset" -eq 1 ]]; then
        cargo clippy --locked --manifest-path {{typeset_manifest}} --all-targets -- -D warnings
    fi

    if [[ "${#test_args[@]}" -gt 0 ]]; then
        if cargo nextest --version >/dev/null 2>&1; then
            cargo nextest run --locked --manifest-path {{manifest}} "${test_args[@]}"
        else
            if [[ "$t_report" -eq 1 ]]; then cargo test --locked --manifest-path {{manifest}} -p spike-report --lib; fi
            if [[ "$t_epub" -eq 1 ]]; then cargo test --locked --manifest-path {{manifest}} -p spike-epub --lib; fi
            if [[ "$t_pdf" -eq 1 ]]; then cargo test --locked --manifest-path {{manifest}} -p spike-pdf --lib; fi
            if [[ "$t_bold" -eq 1 ]]; then cargo test --locked --manifest-path {{manifest}} -p spike-bold-word-starts; fi
            if [[ "$t_library" -eq 1 ]]; then cargo test --locked --manifest-path {{manifest}} -p spike-library; fi
            if [[ "$t_icon" -eq 1 ]]; then cargo test --locked --manifest-path {{manifest}} -p spike-icon; fi
            if [[ "$t_shell" -eq 1 ]]; then cargo test --locked --manifest-path {{manifest}} -p spike-shell --lib -- --test-threads=1; fi
        fi
    fi
    if [[ "$t_shell" -eq 1 ]]; then
        cargo test --locked --manifest-path {{manifest}} -p spike-shell --test material_host
    fi
    if [[ "$t_typeset" -eq 1 ]]; then
        if cargo nextest --version >/dev/null 2>&1; then
            cargo nextest run --locked --manifest-path {{typeset_manifest}}
        else
            cargo test --locked --manifest-path {{typeset_manifest}}
        fi
    fi

bold-word-starts-ip:
    scripts/lint-bold-word-starts.sh

deny:
    cargo deny --manifest-path {{manifest}} --config deny.toml check
    cd crates/slowpage-typeset && cargo deny --config ../../deny.toml check

source-size:
    scripts/check-rust-source-size.sh

python-size:
    scripts/check-python-size.sh

ui-design:
    scripts/lint-ui-design.sh

arch:
    scripts/check-rust-architecture.sh

test-governance:
    bash scripts/test-governance-scripts.sh

formal-check:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! command -v quint >/dev/null 2>&1; then
        echo "error: quint is not installed (install with: npm install -g @informalsystems/quint@0.35.0)" >&2
        exit 1
    fi
    quint typecheck formal/settings_persistence.qnt
    quint test --backend=typescript formal/settings_persistence.qnt
    quint run --backend=typescript formal/settings_persistence.qnt --invariant=inv --max-samples=1000 --max-steps=50
    quint typecheck formal/slowpage_fs.qnt
    quint test --backend=typescript formal/slowpage_fs.qnt
    quint run --backend=typescript formal/slowpage_fs.qnt --invariant=inv --max-samples=1000 --max-steps=50

fuzz-check:
    cargo check --locked --manifest-path fuzz/Cargo.toml

ast-check:
    #!/usr/bin/env bash
    set -euo pipefail
    if command -v ast-grep >/dev/null 2>&1; then
        AST_GREP=ast-grep
    elif command -v sg >/dev/null 2>&1 && sg --version 2>/dev/null | grep -qi "ast-grep"; then
        AST_GREP=sg
    else
        echo "error: ast-grep (sg) is not installed (install with: brew install ast-grep or cargo install ast-grep)" >&2
        exit 1
    fi
    "$AST_GREP" scan -c ast-grep/sgconfig.yml apps crates spikes

unused-deps:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! command -v cargo-machete >/dev/null 2>&1; then
        echo "cargo-machete is not installed (install with: cargo install cargo-machete)" >&2
        exit 1
    fi
    cargo machete
    (cd crates/slowpage-typeset && cargo machete)

hooks-install:
    git config core.hooksPath .githooks

verify *ARGS:
    @scripts/verify-lock.sh {{ARGS}}

icons-fetch:
    scripts/icons-fetch.sh

fixtures-fonts:
    scripts/fixtures-fonts.sh

fixtures-epubs:
    scripts/fixtures-epubs.sh

clean-worktrees *ARGS:
    scripts/cleanup-worktrees.sh {{ARGS}}

app:
    scripts/package-macos.sh

dmg: app
    scripts/make-dmg.sh

install: app
    scripts/install-app.sh
