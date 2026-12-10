# Slowpage task entry point (see docs/tooling.md).

manifest := "Cargo.toml"
typeset_manifest := "crates/superreader-typeset/Cargo.toml"

set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

default:
    @just --list

build:
    cargo build --manifest-path {{manifest}} -p spike-shell --release

test:
    #!/usr/bin/env bash
    set -euo pipefail
    if cargo nextest --version >/dev/null 2>&1; then
        cargo nextest run --manifest-path {{manifest}} -p spike-report -p spike-epub --lib
        cargo nextest run --manifest-path {{manifest}} -p spike-bold-word-starts
        cargo nextest run --manifest-path {{manifest}} -p spike-library
        cargo nextest run --manifest-path {{manifest}} -p spike-pdf --lib
    else
        cargo test --manifest-path {{manifest}} -p spike-report -p spike-epub --lib
        cargo test --manifest-path {{manifest}} -p spike-bold-word-starts
        cargo test --manifest-path {{manifest}} -p spike-library
        cargo test --manifest-path {{manifest}} -p spike-pdf --lib
    fi
    bash scripts/check-reader-bundle.test.sh
    bash scripts/test-governance-scripts.sh

fmt:
    cargo fmt --manifest-path {{manifest}} -p spike-report -p spike-bold-word-starts -p spike-library

fmt-check:
    cargo fmt --manifest-path {{manifest}} -p spike-report -p spike-bold-word-starts -p spike-library -- --check

lint:
    scripts/lint-no-fast-models.sh
    scripts/check-rust-source-size.sh
    scripts/check-rust-architecture.sh
    cargo clippy --manifest-path {{manifest}} -p spike-report --lib -- -D warnings
    cargo clippy --manifest-path {{manifest}} -p spike-bold-word-starts --all-targets -- -D warnings
    cargo clippy --manifest-path {{manifest}} -p spike-library --all-targets --features fixture -- -D warnings

doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --manifest-path {{manifest}} -p spike-report -p spike-epub -p spike-bold-word-starts -p spike-library --no-deps

bold-word-starts-ip:
    scripts/lint-bold-word-starts.sh

deny:
    cargo deny --manifest-path {{manifest}} --config deny.toml check
    cd crates/superreader-typeset && cargo deny --config ../../deny.toml check

source-size:
    scripts/check-rust-source-size.sh

arch:
    scripts/check-rust-architecture.sh

test-governance:
    bash scripts/test-governance-scripts.sh

formal-check:
    #!/usr/bin/env bash
    set -euo pipefail
    if command -v quint >/dev/null 2>&1; then
        quint typecheck formal/settings_persistence.qnt
        quint run formal/settings_persistence.qnt --invariant=inv --max-samples=1000 --max-steps=50
    else
        echo "quint is not installed; skipping formal model check."
        echo "Install Quint (https://quint-lang.org): npm i -g @informalsystems/quint"
        echo "Spec present at: formal/settings_persistence.qnt"
    fi

unused-deps:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! command -v cargo-machete >/dev/null 2>&1; then
        echo "cargo-machete is not installed (install with: cargo install cargo-machete)" >&2
        exit 1
    fi
    cargo machete
    (cd crates/superreader-typeset && cargo machete)

hooks-install:
    git config core.hooksPath .githooks

verify *ARGS:
    @scripts/verify-lock.sh {{ARGS}}

icons-fetch:
    scripts/icons-fetch.sh

fixtures-fonts:
    scripts/fixtures-fonts.sh

clean-worktrees *ARGS:
    scripts/cleanup-worktrees.sh {{ARGS}}

app:
    scripts/package-macos.sh

dmg: app
    scripts/make-dmg.sh

install: app
    scripts/install-app.sh
