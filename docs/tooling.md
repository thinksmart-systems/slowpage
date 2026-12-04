# Tooling

SuperReader is moving toward **Rust and shell** for repo automation. **`just`** at the repository root is the supported entry point for common tasks. The Cargo workspace root is the repo `Cargo.toml`. The NSH macOS app is `apps/macos`. The libraries `report`, `pdf`, `epub`, `measure`, `bold-word-starts`, `icon`, and `library` live under `crates/`. `spikes/` keeps the time-boxed `justify` experiment, `fetch-fixtures.sh`, and `rust-toolchain.toml`. `crates/superreader-typeset` is excluded and stays on its own graph.

## `just` recipes

All `cargo` recipes use `--manifest-path Cargo.toml`. Build artifacts live under the workspace **`target/`** at the repo root. This does not set `CARGO_TARGET_DIR`.

| Recipe | Action |
|--------|--------|
| `just build` | Release `spike-shell` |
| `just test` | Headless lib tests (`spike-report`, `spike-epub`) plus `spike-bold-word-starts` |
| `just fmt` / `just fmt-check` | `cargo fmt` on `spike-report` and `spike-bold-word-starts` |
| `just lint` | Fast-model scan (`scripts/lint-no-fast-models.sh`), then `clippy -D warnings` on `spike-report` and `spike-bold-word-starts` |
| `just doc` | `cargo doc` with `RUSTDOCFLAGS=-D warnings` |
| `just bold-word-starts-ip` | Prefix-length tests plus the name and input scan |
| `just deny` | `cargo deny check` on the repo `Cargo.lock` |
| `just verify` | Serialized `scripts/verify` (see below; macOS UI harness) |
| `just fixtures-fonts` | Checksummed OFL test fonts into `/tmp/superreader-fixtures` (not committed) |
| `just clean-worktrees` | `scripts/cleanup-worktrees.sh` |

Requires Rust **1.98.1** and, on macOS for full verify, NSH **0.5.0** plus fixtures from `spikes/fetch-fixtures.sh`.

### Verify serialization (morris-mac)

`just verify` runs `scripts/verify-lock.sh`, which wraps `scripts/verify` with a **machine-wide lock** at `/tmp/superreader-verify.lock` via **`mkdir`** (only one holder). The holder then writes **pid**, **git branch**, and **UTC start time** into that directory. If that lock is already held by a live process, the script exits **75** once. It does not wait. A lock whose pid is no longer running is removed. A lock directory **without** pid metadata is removed only if it is older than 60s. Verify runs as a **background child**; `EXIT` releases the lock and returns verify’s status. `INT`/`TERM` forward to the child, wait for it, then release the lock and exit.

After acquiring the lock, the script reads the **1-minute load average** once (`sysctl -n vm.loadavg` on macOS, `/proc/loadavg` elsewhere). The prescribed ceiling is **8**. `SR_VERIFY_MAX_LOAD` can lower that ceiling and cannot raise it. If the load is not under the ceiling, or `spike-shell` is already running, the script exits **75** once. It does not wait, and it does not kill another process. **`verify starting`** is printed only when the gate passes. That 1-minute figure is `load_start` in `summary.json`. `load_end` is the 1-minute figure when the summary is written. Timing rows taken at or above the ceiling are `pending`, not a pass or a fail.

Do not invoke `scripts/verify` directly; always use **`just verify`** so the lock and the load gate apply. Agent operating rules are in [AGENTS.md](../AGENTS.md).

## Python in the repository

| File | Lines | Purpose | Replacement | Keep? |
|------|------:|---------|-------------|-------|
| `scripts/verify` | 3518 | macOS UI driver: doctor, builds, window/reading/chrome checks, artifact capture | **Phase 2:** shell + small Rust helpers (xtask) in incremental steps; same behavior as today | **Keep** until migration; do not add new Python |
| `crates/epub/fixtures/build_books.py` | 186 | Build minimal EPUB fixtures with Literata for epub crate tests | **Keep** (fixture generator; low churn) or **Phase 2:** Rust in `xtask` | **Keep** until the fixture xtask |

Policy: new automation must not be Python. Extend `just`, shell, or Rust (`xtask`) instead.

## Phase 2 layout and migration (after open PRs merge)

Planned once branches that touch the app and `scripts/verify` have landed (PRs #8, #10, #13, #14, #15, panel shell, Books-white, and related):

1. **Workspace root** — The repo-root `Cargo.toml` / `Cargo.lock` is in place because the app left `spikes/`. `cargo fmt --all` and a verify run on morris-mac are still open.
2. **Directory layout** — The NSH macOS app is `apps/macos`. The seven libraries now live at `crates/<name>` with the same `spike-*` package names. `spikes/` keeps `justify`, `fetch-fixtures.sh`, and `rust-toolchain.toml`.
3. **Documentation per crate** — `README.md` in each crate directory plus a `//!` crate doc on the library root. Still open.
4. **CI expansion** — Every workspace crate in `fmt`, `clippy -D warnings`, `test`, and `doc` after clippy is fixed on `spike-shell`, `spike-pdf`, and `spike-epub`. Still open.
5. **`scripts/verify` migration** — One verifiable slice per PR: doctor and subprocess spawn in shell; parsing of `webkit.json` / summaries in Rust. Still open. This slice only retargeted paths that pointed at `spikes/shell`.
6. **Fixture build** — Optional: fold `build_books.py` into xtask. Still open.

Phase 1 touches **no** files under `spikes/` or `scripts/verify`.

## CI scope (Phase 1)

GitHub Actions runs from the repo root. `spikes/` no longer holds a workspace `Cargo.toml`, so cargo is not started there. `cargo deny` does not walk up, so deny checks the repo workspace from the repo root with `--config deny.toml`, then checks `crates/superreader-typeset` on its own graph:

| Job | Crates / scope |
|-----|----------------|
| `fmt` | **`spike-report`**, **`spike-bold-word-starts`** |
| `clippy` | **`spike-report`** (`--lib`), **`spike-bold-word-starts`** (`--all-targets`, `-D warnings`) |
| `test` | **`spike-report`**, **`spike-epub`** (`--lib`), **`spike-bold-word-starts`** (lib and integration tests) |
| `doc` | **`spike-report`**, **`spike-epub`**, **`spike-bold-word-starts`** (`RUSTDOCFLAGS=-D warnings`) |
| `deny` | Repo `Cargo.lock` and the typeset graph (licenses, advisories, bans, sources) |
| `no-fast-models` | `scripts/lint-no-fast-models.sh` on tracked `.cursor/`, `AGENTS.md`, and `docs/agents` |
| `bold-word-starts-ip` | `scripts/lint-bold-word-starts.sh` |
| `macos` | Phase 1 typography census: release `spike-shell` WKWebView reader and `typeset-gate` on the same GitHub-hosted macOS runner, Iowan Old Style and Songti SC. `scripts/typeset-census.sh`. A failed gate is recorded and does not by itself fail the job. A missing report does. |

**Excluded from clippy / fmt sweep (Phase 1)**

| Crate | Why |
|-------|-----|
| `spike-epub` | Open typesetter PRs (#10, #13); clippy fixes collide |
| `spike-shell` | Open chrome/shell PRs (#8, #14, #15, panel); GUI + NSH |
| `spike-pdf` | pdfium dylib for integration tests |
| `spike-measure` | Binary-only benchmark harness |

**Excluded from lib `test` / `doc`**: same as clippy except `spike-epub` stays in test/doc (passes today).
