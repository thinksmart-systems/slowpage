# Slowpage

[![CI](https://github.com/thinksmart-systems/slowpage/actions/workflows/ci.yml/badge.svg)](https://github.com/thinksmart-systems/slowpage/actions/workflows/ci.yml)

Slowpage is an agent-native PDF and EPUB reader for macOS, written in Rust on [NSH](https://nsh.dev). The goal is calm, typeset reading UX with first-class hooks for agents: a headless `aP` FileServer (`/mnt/slowpage`) exposing your library, reading state, highlights, and margin notes to Alan, plus in-app grounded discussion and `@alan` marginalia.

![Pride and Prejudice in the default paperback trim](docs/prototypes/reading-view/default-trim-pride.png)

![EPUB reading in the spike shell](docs/verify/epub-pride.png)

## Status

**Active development.** Slowpage includes a macOS NSH desktop reader (`apps/macos`), a pure-Rust EPUB typesetter (`crates/slowpage-typeset` with HarfRust/Skrifa, Knuth–Plass justification, CJK/CLREQ line breaking, and bold word-start rendering), PDF rendering and lossless incremental annotation export (`crates/pdf`), a single-writer SQLite annotation and library crate (`crates/library`), a headless CLI and `/mnt/slowpage` `aP` FileServer (`slowpage fs-serve`), and `scripts/verify` for macOS UI checks. See [docs/design/north-star.md](docs/design/north-star.md) and [docs/roadmap.md](docs/roadmap.md).

## Build and run

You need **Rust 1.101.0** (`rust-toolchain.toml` at the repo root), **macOS** for the desktop shell, and [just](https://github.com/casey/just) for everyday tasks.

1. Toolchain (from the repository root):

   ```sh
   rustup toolchain install 1.101.0
   rustup default 1.101.0
   ```

2. Fetch public fixtures and the pdfium dylib (for PDF and full-shell builds):

   ```sh
   spikes/fetch-fixtures.sh
   ```

   Defaults: books under `/tmp/superreader-fixtures`, pdfium under `/tmp/pdfium`. Override with `SPIKE_FIXTURES` and `SPIKE_PDFIUM`.

3. Build and test:

   ```sh
   just build
   just fast-check
   just test
   ```

   Release binary: `spike-shell` in the target directory reported by `cargo metadata`.

4. Expose `/mnt/slowpage` to Alan (headless or alongside the desktop app):

   ```sh
   cargo run --locked -p spike-library --bin slowpage -- fs-serve --stdio
   ```

   When `Slowpage.app` is running, it also serves the live `/mnt/slowpage` `aP` socket at `<support>/run/slowpage.ap.sock` and publishes `nsh-agent/0.3` discovery metadata at `<support>/app.json`. See `packages/slowpage-fileserver/` for the Quartermaster `q` package manifest.

5. Full UI verification (release build, NSH **0.11.0** on `PATH`):

   ```sh
   just verify
   ```

   See [docs/nsh.md](docs/nsh.md) for the NSH pin and [docs/tooling.md](docs/tooling.md#agent-control-ipc-controlsock--background-mode) for `control.sock` (`nsh-agent/0.3`), `SLOWPAGE_CONTROL_IPC`/`SLOWPAGE_CONTROL_SOCKET`, background launch (`NSH_AGENT_BACKGROUND=1` / `SLOWPAGE_NSH_BACKGROUND=1`), and the headless JSON CLI (`cargo run -p spike-library --bin slowpage -- --help`). Use `just verify --subset cache` for a shorter cache-focused pass or `--compact-summary` for a compact `summary.json`.

Other tasks: `just fast-check`, `just fmt`, `just lint`, `just doc`, `just deny`, `just clean-worktrees`. See [docs/tooling.md](docs/tooling.md).

## Repository layout

| Path | Purpose |
|------|---------|
| `apps/macos` & `crates/` | Rust workspace (`Cargo.toml`: `spike-shell` app plus `report`, `epub`, `pdf`, `measure`, `bold-word-starts`, `icon`, `library`, and standalone `slowpage-typeset`) |
| `justfile` | Entry point for build, test, lint, deny, verify |
| `scripts/verify` | macOS verification driver (`nsh test`, window/chrome/reading checks) |
| `scripts/cleanup-worktrees.sh` | Remove merged agent worktrees (morris-mac) |
| `docs/design/` | North star, justification census, references |
| `docs/prototypes/` | Recorded UI screenshots and clips from the spike |
| `docs/verify/` | Verification summaries and replay artifacts |
| `.cursor/skills/` | Cursor agent skill for running verify (optional for contributors) |

## Further reading

- [North star](docs/design/north-star.md)
- [Roadmap](docs/roadmap.md)
- [NSH in this shell](docs/nsh.md)

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or http://www.apache.org/licenses/LICENSE-2.0)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.

Icons fetched from IconMCP are MIT, Copyright (c) 2026 UI8. The notice for each set in use is `assets/icons/NOTICE`.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
