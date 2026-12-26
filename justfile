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
        cargo nextest run --locked --manifest-path {{manifest}} -p spike-report -p spike-epub --lib
        cargo nextest run --locked --manifest-path {{manifest}} -p spike-bold-word-starts
        cargo nextest run --locked --manifest-path {{manifest}} -p spike-library
        cargo nextest run --locked --manifest-path {{manifest}} -p spike-icon
        cargo nextest run --locked --manifest-path {{manifest}} -p spike-pdf --lib
        cargo nextest run --locked --manifest-path {{manifest}} -p spike-shell --lib --test-threads 1
        cargo test --locked --manifest-path {{manifest}} -p spike-shell --test material_host
        cargo nextest run --locked --manifest-path {{typeset_manifest}}
    else
        cargo test --locked --manifest-path {{manifest}} -p spike-report -p spike-epub --lib
        cargo test --locked --manifest-path {{manifest}} -p spike-bold-word-starts
        cargo test --locked --manifest-path {{manifest}} -p spike-library
        cargo test --locked --manifest-path {{manifest}} -p spike-icon
        cargo test --locked --manifest-path {{manifest}} -p spike-pdf --lib
        cargo test --locked --manifest-path {{manifest}} -p spike-shell --lib -- --test-threads=1
        cargo test --locked --manifest-path {{manifest}} -p spike-shell --test material_host
        cargo test --locked --manifest-path {{typeset_manifest}}
    fi
    if [[ "$(uname -s)" == Darwin ]]; then bash scripts/test-updater.sh; fi
    node spikes/justify/harvest.test.js
    bash scripts/check-reader-bundle.test.sh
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
    cargo clippy --locked --manifest-path {{manifest}} -p spike-report --lib -- -D warnings
    cargo clippy --locked --manifest-path {{manifest}} -p spike-bold-word-starts --all-targets -- -D warnings
    cargo clippy --locked --manifest-path {{manifest}} -p spike-library --all-targets --features fixture -- -D warnings
    cargo clippy --locked --manifest-path {{manifest}} -p spike-icon --all-targets -- -D warnings
    cargo clippy --locked --manifest-path {{manifest}} -p spike-epub --all-targets -- -D warnings
    cargo clippy --locked --manifest-path {{manifest}} -p spike-pdf --lib -- -D warnings
    cargo clippy --locked --manifest-path {{manifest}} -p spike-measure --all-targets -- -D warnings
    cargo clippy --locked --manifest-path {{manifest}} -p spike-shell --all-targets -- -D warnings
    cargo clippy --locked --manifest-path {{typeset_manifest}} --all-targets -- -D warnings

doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --manifest-path {{manifest}} --workspace --no-deps

fast-check: fmt-check source-size arch test-governance bold-word-starts-ip python-size ui-design ast-check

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
