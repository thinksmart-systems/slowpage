# SuperReader

[![CI](https://github.com/thinksmart-systems/slowpage/actions/workflows/ci.yml/badge.svg)](https://github.com/thinksmart-systems/slowpage/actions/workflows/ci.yml)

SuperReader is an agent-native PDF and EPUB reader for macOS, written in Rust on [NSH](https://nsh.dev). The goal is Apple Books–level reading UX with first-class hooks for agents: search, summarization, and tooling over your library and annotations.

![Pride and Prejudice in the default paperback trim](docs/prototypes/reading-view/default-trim-pride.png)

![EPUB reading in the spike shell](docs/verify/epub-pride.png)

## Status

**Pre-alpha.** This repository is a spike shell and verification harness, not a shipping app. Today it includes a macOS reader window, PDF pages via pdfium-render, EPUB pages via WKWebView with an owned Knuth–Plass justification pass and on-disk line-break cache, trim presets, and `scripts/verify` to exercise real UI timings and layout checks. EPUB may move to a pure-Rust typesetter later; see [docs/design/north-star.md](docs/design/north-star.md) and [docs/roadmap.md](docs/roadmap.md).

## Build and run

You need **Rust 1.98.1** (`rust-toolchain.toml` at the repo root and `spikes/rust-toolchain.toml`), **macOS** for the spike shell, and [just](https://github.com/casey/just) for everyday tasks.

1. Toolchain (from the repository root):

   ```sh
   rustup toolchain install 1.98.1
   rustup default 1.98.1
   ```

2. Fetch public fixtures and the pdfium dylib (for PDF and full-shell builds):

   ```sh
   spikes/fetch-fixtures.sh
   ```

   Defaults: books under `/tmp/superreader-fixtures`, pdfium under `/tmp/pdfium`. Override with `SPIKE_FIXTURES` and `SPIKE_PDFIUM`.

3. Build and test:

   ```sh
   just build
   just test
   ```

   Release binary: `spike-shell` in the target directory reported by `cargo metadata`. A cargo wrapper may put that outside `spikes/target`.

4. Full UI verification (release build, NSH **0.10.0** on `PATH`):

   ```sh
   just verify
   ```

   See [docs/nsh.md](docs/nsh.md) for the NSH pin and [docs/tooling.md](docs/tooling.md#agent-control-ipc-controlsock--background-mode) for `control.sock` (`nsh-agent/0.3`), `SLOWPAGE_CONTROL_IPC`/`SLOWPAGE_CONTROL_SOCKET`, background launch (`NSH_AGENT_BACKGROUND=1` / `SLOWPAGE_NSH_BACKGROUND=1`), and the headless JSON CLI (`cargo run -p spike-library --bin slowpage -- --help`). Use `just verify --subset cache` for a shorter cache-focused pass or `--compact-summary` for a compact `summary.json`.

Other tasks: `just fmt`, `just lint`, `just doc`, `just deny`, `just clean-worktrees`. See [docs/tooling.md](docs/tooling.md).

## Repository layout

| Path | Purpose |
|------|---------|
| `apps/macos` & `crates/` | Rust workspace (`Cargo.toml`: `spike-shell` app plus `report`, `epub`, `pdf`, `measure`, `bold-word-starts`, `icon`, `library`, and standalone `superreader-typeset`) |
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
