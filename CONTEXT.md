# Slowpage Domain Context & Glossary

This file is the canonical domain vocabulary for Slowpage. Use these terms consistently across code, specs, docs, UI copy, and reviews.

## Product & Naming Boundary

- **Slowpage** — The product, macOS application, bundle identity, repository, and user-facing brand for an opinionated, agent-native PDF and EPUB reader built in Rust on Longbridge NSH.
- **SuperReader** — Legacy working name retained strictly as read-only backwards-compatible env fallbacks (`SUPERREADER_*`) and fixture cache paths (`/tmp/superreader-fixtures`). Canonical env vars (`SLOWPAGE_*`), lock path (`/tmp/slowpage-verify.lock`), default IPC directory (`/tmp/slowpage-spike`, overridable via `SLOWPAGE_IPC_DIR`), crate names (`crates/slowpage-typeset`), docs, and user-facing surfaces all use **Slowpage**.

## Core Domain Terms

| Term | Meaning |
| --- | --- |
| **Resume Home** | The launch page with one saved reading position, an optional passage and up to two alternative books. |
| **Library Form** | One full-width collection with original covers, digital jackets or a text index. Search and collection actions live in the toolbar. Chat opens on demand. |
| **Reading Form** | The focused reading view for one EPUB or PDF book, paired with the line-aligned Annotation Margin. |
| **Reading layout** | Reflowable Typeset EPUBs default to automatic facing pages when the window and type size permit. Readers may lock one column or scroll continuously. PDF and fixed-layout publications retain their page geometry. |
| **Trim Preset** | A named page geometry preset (such as paperback trim) that adapts reading margins and measure cleanly across window widths. |
| **Annotation Margin** | The right-hand marginalia stream in Reading Form where highlights, notes, and `@alan` replies align vertically with their highlighted passage and stay collapsed until hovered or selected. |
| **Headless Typesetter (`slowpage-typeset`)** | The pure-Rust EPUB chapter typesetter (`crates/slowpage-typeset`) that shapes and breaks glyph runs off the UI thread (selected by default / `SPIKE_TYPESET=1`; `SPIKE_TYPESET=0` or unsupported chapters fall back to `WKWebView`). |
| **Bold Word Starts (词首加粗)** | Slowpage's independent hybrid prefix-emphasis rule (`crates/bold-word-starts`): onset-based through 6 letters and tier-based from 7 letters, guarded by `just bold-word-starts-ip`. |
| **Spike Shell (`spike-shell`)** | The macOS NSH application crate (`apps/macos`) that wires AppKit/NSH chrome, the reading stage, settings persistence, and the agent bridge. |
| **Support Directory** | Persistent local storage for settings, reading history, and glyph caches, overridable via `SLOWPAGE_SUPPORT_DIR` (legacy fallback: `SUPERREADER_SUPPORT_DIR`, or the `support-dir` file in the IPC directory for `open -a` launches). |
| **Verify Session & IPC Directory** | Run-scoped verification hooks (`SLOWPAGE_VERIFY_SESSION`, legacy fallback `SUPERREADER_VERIFY_SESSION`) and diagnostic JSON/flag files exchanged between `spike-shell` and `scripts/verify`. The IPC directory defaults to `/tmp/slowpage-spike` and can be overridden per run with `SLOWPAGE_IPC_DIR`. |
| **Evidence Classes** | Verification outcomes classified strictly as `Product defect`, `Verifier fault`, `Not executed`, or `Future scope` (see `docs/agents.md`); `failed`, `skipped`, and `not-run` are never reported as `pass`. |

## _Avoid_

- **Theme switching or night mode** — Slowpage is Books-white (`#ffffff`) on a light gray shell field; do not add dark reading themes or paper-color switches.
- **Two-page spreads** — Never add a two-page spread mode or toggle; reading is single-page only.
- **Detached chat in Reading Form** — Reading-view agent replies belong in the passage-aligned Annotation Margin, not a standalone IM sidebar.
- **Clipped or fixed-width layouts** — Every view must adapt from minimum window size to fullscreen; text truncates with an ellipsis while preserving the full string in tooltips and accessibility labels.
- **Shell and measurement builds** — Use the separate package commands in [Tooling](docs/tooling.md).
- **UI/AppKit dependencies in headless crates** — `slowpage-typeset`, `spike-bold-word-starts`, `spike-library`, `spike-report`, `spike-epub`, `spike-pdf`, and `spike-icon` must never depend on `nsh-*`, AppKit, or Cocoa (`just arch`).
- **Copyleft reader dependencies** — Do not introduce AGPL or GPL dependencies (such as MuPDF or the GPL `epub` crate); EPUB uses `rbook` and PDF uses `pdfium-render` / `hayro`.
- **Direct `scripts/verify` invocations** — Always run macOS UI verification through `just verify` (`scripts/verify-lock.sh`) so lock and load-average gates hold.
- **Claiming live GUI verification without running it** — Always declare the exact `Operated runtime:` surface actually exercised.
- **Third-party patented reading-aid branding or ratios** — Use only **Bold Word Starts** / **词首加粗** and the hybrid rule verified by `scripts/lint-bold-word-starts.sh`; never introduce frequency, period, or Zipf inputs.
