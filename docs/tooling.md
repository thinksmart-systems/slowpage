# Tooling

Slowpage uses **Rust and shell** for repo automation. **`just`** at the repository root is the supported entry point for common tasks.

- **Workspace root (`Cargo.toml`)**: `apps/macos` (`spike-shell`), `crates/report`, `crates/pdf`, `crates/epub`, `crates/measure`, `crates/bold-word-starts`, `crates/icon`, and `crates/library`.
- **Excluded from the root workspace**: `crates/slowpage-typeset` (independent Cargo graph) and `fuzz`.
- **Package checks**: `justfile` and CI run all root workspace `--all-targets` crates together (`--features spike-library/fixture`) alongside `spike-pdf --lib` and `crates/slowpage-typeset`, and consolidate workspace tests into one `cargo nextest run` invocation using `.config/nextest.toml` to serialize `spike-shell`. The old shared `taffy` feature conflict no longer applies: the EPUB stack enables `calc` on `taffy` 0.15, while NSH uses 0.17.

## `just` recipes

All `cargo` recipes use `--manifest-path Cargo.toml` (plus `crates/slowpage-typeset/Cargo.toml` where applicable). Build artifacts live under the workspace **`target/`** at the repo root. This does not set `CARGO_TARGET_DIR`.

| Recipe | Action |
|--------|--------|
| `just build` | Release `spike-shell` |
| `just test` | Headless Rust tests across the root workspace (one `cargo nextest run` invocation with `.config/nextest.toml` serializing `spike-shell`), `spike-shell --test material_host`, `slowpage-typeset`, plus JS, reader-bundle, and governance script tests |
| `just fmt` / `just fmt-check` | `cargo fmt --all` across the root workspace and `crates/slowpage-typeset` |
| `just lint` | Fast-model scan, UI design lint, Python-size ratchet, source-size ratchet, crate-DAG architecture ratchet, and consolidated `clippy -D warnings` across all workspace crates and `crates/slowpage-typeset` |
| `just fast-check` | Parallel static and governance gate (`fmt-check`, `source-size`, `arch`, `test-governance`, `bold-word-starts-ip`, `python-size`, `ui-design`, `ast-check`) |
| `just verify-fast [base]` | Inner-loop verification: runs `fast-check` plus `clippy` and tests only for Rust crates changed relative to `base` (default `origin/main`) |
| `just doc` | `cargo doc --no-deps` with `RUSTDOCFLAGS=-D warnings` (`spike-report`, `spike-epub`, `spike-bold-word-starts`, `spike-library`) |
| `just bold-word-starts-ip` | Prefix-length tests plus the name and input IP scan (`scripts/lint-bold-word-starts.sh`) |
| `just deny` | `cargo deny check` on root `Cargo.lock` and `crates/slowpage-typeset` |
| `just source-size` | `scripts/check-rust-source-size.sh` (1,200-line cap and shrinking baseline ratchet) |
| `just arch` | `scripts/check-rust-architecture.sh` (crate-DAG baseline and UI isolation) |
| `just test-governance` | `scripts/test-governance-scripts.sh` (self-tests for all four governance scripts) |
| `just formal-check` | Typecheck and bounded simulation of `formal/settings_persistence.qnt`; fails if Quint is missing. Install the version pinned in `.github/workflows/ci.yml`. |
| `just unused-deps` | `cargo machete` across root workspace and `crates/slowpage-typeset` |
| `just hooks-install` | Configure `core.hooksPath` to `.githooks` |
| `just verify` | Serialized `scripts/verify` via `scripts/verify-lock.sh` (macOS UI harness) |
| `just icons-fetch` | Fetch IconMCP SVGs from `assets/icons/manifest.toml` |
| `just fixtures-fonts` / `just fixtures-epubs` | Fetch checksummed test fonts and admitted EPUBs into `/tmp/superreader-fixtures` (not committed) |
| `just clean-worktrees` | `scripts/cleanup-worktrees.sh` |
| `just app` / `just dmg` / `just install` | Package `Slowpage.app`, build DMG, or install locally |

Use the Rust version in `rust-toolchain.toml`. NSH CLI/core compatibility is pinned in CI and `apps/macos/Cargo.toml` (`=0.11.0`); `nsh-ui-sdk` is pinned separately (`v0.19.0`). Full macOS verify also needs fixtures from `spikes/fetch-fixtures.sh`.

## Agent Control IPC (`control.sock`) & Background Mode

Slowpage exposes a default-on, same-UID `0600` Unix domain socket speaking `nsh-agent/0.3` (`apps/macos/src/control_ipc.rs`, `apps/macos/src/agent_bridge.rs`) with fail-closed two-phase `confirmToken` confirmation on destructive actions:

- **Enable / opt-out**: Enabled by default on launch; set `SLOWPAGE_CONTROL_IPC=0` (`false`/`off`/`no`) to disable.
- **Socket path precedence**: `SLOWPAGE_CONTROL_SOCKET`, then legacy `SLOWPAGE_AGENT_SOCKET`, then `<support_dir>/control.sock` (falling back to `nsh_ui_sdk::app_socket_path("slowpage")` if `<support_dir>/control.sock` would exceed macOS `SUN_LEN`).
- **Background launch**: Set `NSH_AGENT_BACKGROUND=1` or `SLOWPAGE_NSH_BACKGROUND=1` (`apps/macos/src/window_launch.rs`) to order the window back without activating Slowpage or stealing OS focus/cursor/keyboard input. `scripts/verify` sets `NSH_AGENT_BACKGROUND=1` and a per-run `SLOWPAGE_CONTROL_SOCKET` automatically.

Available semantic controls:

| Section | Control IDs & Actions |
|---------|-----------------------|
| Library (`apps/macos/src/shelf.rs`) | `library-section` (tabs: `all-books`, `reading`, `want`, `done`, `pdf`, `notes`, `settings`, `source:<label>`), `library-search` (search input), `library-books` (list: `open`, `scroll`), `library-sidebar` (switch), `library-chat` (switch) |
| Reader (`apps/macos/src/reading/agent_controls.rs`) | `reader-navigation` (`nextPage`, `prevPage`, `goToPage`, `returnToShelf`, `openFile`), `reader-toc` (list: `jump` by index/href/title), `reader-immersive` (switch), `reader-margin` (switch), `reader-zoom` (select), `reader-pdf-fit` (select), `reader-notes` (panel: `noteCount`/`notes`, `createNote`, `export` to explicit absolute path, `cancelDraft`) |
| Appearance (`apps/macos/src/settings.rs`, revealed by `library-section=settings`) | `reading-trim` (select), `bold-word-starts` (switch) |
| Settings (`apps/macos/src/settings.rs`) | `settings-summary` (status: `refreshHistory`), `clear-reading-history` (button, `confirmToken`), `reset-reading-preferences` (button, `confirmToken`) |

### Headless JSON CLI (`slowpage`)

For external Agents and scripts without a running GUI window, `crates/library` provides the headless `slowpage` CLI (`cargo run -p spike-library --bin slowpage -- ...`, zero `nsh-*`/AppKit dependencies):

- **Commands**: `slowpage library list`, `slowpage library show <book_id>`, `slowpage book toc <book_id>`, `slowpage notes list <book_id>`, `slowpage notes add <book_id> --body <text> [--page <n>] [--author <name>] [--passage <text>] [--spine <href>]`.
- **Output**: Compact single-line JSON on pipes, pretty JSON on TTY (override with `--pretty` / `--compact`). Failures exit nonzero with `{ "ok": false, "error_code", "error", "remediation"? }`.
- **Error codes**: `INVALID_ARGUMENT`, `UNKNOWN_COMMAND`, `BOOK_NOT_FOUND`, `EMPTY_NOTE_BODY`, `NOTE_BODY_TOO_LARGE`, `INVALID_PAGE`, `STORAGE_ERROR`.
- **Environment**: `--support-dir` / `SLOWPAGE_SUPPORT_DIR` (fallback: `SUPERREADER_SUPPORT_DIR`) and `--library` / `SLOWPAGE_LIBRARY_DIR`.

### Verify serialization (morris-mac)

`just verify` runs `scripts/verify-lock.sh`, which wraps `scripts/verify` with a **machine-wide lock** at `/tmp/slowpage-verify.lock` via **`mkdir`** (only one holder). The holder then writes **pid**, **git branch**, and **UTC start time** into that directory. If that lock is already held by a live process, the script exits **75** once. It does not wait. A lock whose pid is no longer running is removed. A lock directory **without** pid metadata is removed only if it is older than 60s. Verify runs as a **background child**; `EXIT` releases the lock and returns verify’s status. `INT`/`TERM` forward to the child, wait for it, then release the lock and exit.

After acquiring the lock, the script checks whether `spike-shell` is already running and exits **75** once if so (it does not wait or kill another process). It records the **1-minute load average** once at startup (`load_start` in `summary.json`) and again when writing the summary (`load_end` in `summary.json`), without refusing startup on loadavg. Host `loadavg`, `top` process snapshots, `warm_phases`, and full check rows are written to `diagnostics.json` alongside `summary.json`. Pass `--compact-summary` to emit compact JSON in `summary.json` containing `counts` and only `fail`/`blocked` rows. Timing rows taken at or above the prescribed ceiling (**8**) stay `pending`, not a pass or a fail.

Do not invoke `scripts/verify` directly; always use **`just verify`** so the lock and running-shell guard apply. Agent operating rules are in [AGENTS.md](../AGENTS.md).

## Python in the repository

| File | Lines | Purpose | Replacement | Keep? |
|------|------:|---------|-------------|-------|
| `scripts/verify` | 12072 | macOS UI driver: doctor, builds, window/reading/chrome checks, artifact capture | Incremental migration to shell + small Rust helpers (`xtask`); same behavior | **Keep** until migration; do not add new Python |
| `crates/epub/fixtures/build_books.py` | 376 | Build minimal EPUB fixtures with Literata for epub crate tests | Fixture generator (low churn) or Rust in `xtask` | **Keep** |

Policy: new automation must not be Python. Extend `just`, shell, or Rust (`xtask`) instead.

## CI scope

GitHub Actions (`.github/workflows/ci.yml`) runs from the repository root (and `crates/slowpage-typeset` where separate):

| Job | Scope |
|-----|-------|
| `fmt` | `cargo fmt --all` across the root workspace and `crates/slowpage-typeset` |
| `clippy` | `-D warnings` across all workspace crates (`spike-shell` separate from `spike-measure`) and `crates/slowpage-typeset` |
| `test` | Shell/JS tests, `scripts/test-governance-scripts.sh`, headless workspace crates, `spike-pdf --lib` (with fetched pdfium), `spike-shell` unit/settings/material_host tests, admitted EPUB chapter check, `crates/slowpage-typeset`, and both NSH tree suites when shell inputs change |
| `doc` | `RUSTDOCFLAGS=-D warnings` on `spike-report`, `spike-epub`, `spike-bold-word-starts`, `spike-library`, and `crates/slowpage-typeset` |
| `deny` | Root `Cargo.lock` and `crates/slowpage-typeset` (licenses, advisories, bans, sources) |
| `no-fast-models` | `scripts/lint-no-fast-models.sh`, `scripts/harness-check`, and `scripts/verify --prebuilt-self-test` |
| `bold-word-starts-ip` | `scripts/lint-bold-word-starts.sh` |
| `governance` | `scripts/check-rust-source-size.sh` and `scripts/check-rust-architecture.sh` |
| `formal-check` | Typecheck, replay tests and simulate the settings persistence model using the TypeScript backend bundled with Quint |
| `macos` | Typography census: release `spike-shell` WKWebView reader and `typeset-gate` via `scripts/typeset-census.sh` |
