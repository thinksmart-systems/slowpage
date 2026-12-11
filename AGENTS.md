# Agents

This is the Slowpage agent entry (`CLAUDE.md` is a symlink to this file).

## Org-wide skills

Follow the shared ThinkSmart Systems skills before editing or verifying:

- **`thinksmart-workflow`** — lifecycle, 7-layer verification ladder, Change Impact Gate, `Operated runtime:` reporting, Rust guardrails, and OpenSpec discipline.
- **`nsh-desktop`** — Longbridge NSH desktop architecture, core/UI crate isolation, macOS FFI adapter boundaries, atomic state persistence, and headless/serialized UI verification.

## Repo SSOT hierarchy

Do not duplicate procedures across documents:

- Slowpage operating rules (evidence classes, production verify gates, merge & visual judgment policy): [docs/agents.md](docs/agents.md).
- Build, test, icons, and pull-request mechanics: [CONTRIBUTING.md](CONTRIBUTING.md).
- `just` recipes, workspace layout, CI scope, and `scripts/verify-lock.sh`: [docs/tooling.md](docs/tooling.md).
- UI design authority (read before any UI change): `.cursor/skills/slowpage-design/SKILL.md`, `docs/design/north-star.md`, and `docs/design/shell/spec.md`.

These rules bind agents only after this change is on `main`. An open pull request does not.

## Slowpage-specific invariants

In addition to `thinksmart-workflow` and `nsh-desktop`, keep these Slowpage gates green before opening or merging a PR:

- **Source-size ratchet (`1,200`-line cap)**: `just source-size` (`scripts/check-rust-source-size.sh`) caps new Rust files under `apps/*/src`, `spikes/*/src`, and `crates/*/src` at 1,200 lines; baselined files in `scripts/rust-source-size-baseline.txt` may only stay equal or shrink.
- **Crate-DAG & UI isolation**: `just arch` (`scripts/check-rust-architecture.sh`) enforces `scripts/rust-dependency-baseline.txt` across root `Cargo.toml` and `crates/superreader-typeset/Cargo.toml` and guarantees headless crates (`superreader-typeset`, `spike-bold-word-starts`, `spike-library`, `spike-report`, `spike-epub`, `spike-pdf`, `spike-icon`) never depend on `nsh-*` or AppKit/Cocoa.
- **Governance, IP & formal checks**: `just fmt-check`, `just lint`, `just test`, `just test-governance`, `just bold-word-starts-ip`, `just deny`, `just unused-deps`, and `just formal-check`. Keep `CLAUDE.md -> AGENTS.md` and run `just hooks-install` once per clone.
- **Workspace isolation**: Never unify `spike-shell` and `spike-measure` in a single Cargo invocation (`taffy` `calc` feature conflict).
- **UI verification & `Operated runtime:`**: Always invoke macOS UI verification via `just verify` (`scripts/verify-lock.sh`), never `scripts/verify` directly. Per `thinksmart-workflow`, every PR description must include an explicit `Operated runtime:` line (do not claim live GUI verification unless `just verify` actually ran).
