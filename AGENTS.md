# Agents

This is the agent entry. The operating rules are [docs/agents.md](docs/agents.md).

Build, test, and pull-request mechanics stay in [CONTRIBUTING.md](CONTRIBUTING.md). `just` and the verify lock stay in [docs/tooling.md](docs/tooling.md). Do not copy those procedures into a second document.

Before any UI change, read `.cursor/skills/slowpage-design/SKILL.md`, `docs/design/north-star.md`, and the design baseline in `docs/design/shell/spec.md`.

These rules bind agents only after this change is on `main`. An open pull request does not.

## Change Impact Gate

Before opening or merging a PR, confirm the affected invariants remain green:

- **Source-size ratchet**: `just source-size` (`scripts/check-rust-source-size.sh`) enforces a 1,200-line cap on new Rust files under `apps/*/src`, `spikes/*/src`, and `crates/*/src`; baselined files in `scripts/rust-source-size-baseline.txt` may only stay equal or shrink.
- **Crate-DAG & UI isolation**: `just arch` (`scripts/check-rust-architecture.sh`) enforces `scripts/rust-dependency-baseline.txt` across `Cargo.toml` and `crates/superreader-typeset/Cargo.toml` and guarantees headless crates (`superreader-typeset`, `spike-bold-word-starts`, `spike-library`, `spike-report`, `spike-epub`, `spike-pdf`, `spike-icon`) never pull in `nsh-*` or AppKit/Cocoa UI crates.
- **Governance & IP guards**: `just lint`, `just test-governance` (`scripts/test-governance-scripts.sh`), `just bold-word-starts-ip`, `just deny`, and `just unused-deps` must pass; keep `CLAUDE.md` symlinked to `AGENTS.md` and run `just hooks-install` once per clone to enable `.githooks/pre-commit`.
- **Workspace isolation**: Never unify `spike-shell` and `spike-measure` in a single Cargo invocation (`taffy` `calc` feature conflict).

## Operated runtime

Every PR description must include an explicit `Operated runtime:` declaration naming the runtime/verification surface actually exercised (e.g., `Operated runtime: macOS CLI/headless checks (just fmt-check, just lint, just test, governance scripts); no live macOS UI capture` or `Operated runtime: macOS Slowpage.app via just verify`). Do not claim live GUI verification unless `just verify` was actually executed on this change.
