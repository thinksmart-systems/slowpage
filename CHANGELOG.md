# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html) once it ships.

## [Unreleased]

## [0.1.5] - 2026-12-24

### Added

- **Whole-page slide & natural ease-out page turns (EPUB & PDF)**: Slide the full reading card with subtle page-edge seams using a 260 ms `cubic-bezier(0.22, 1.0, 0.36, 1.0)` curve.
- **Contextual selection & PDF region floating toolbar**: Anchor actions (`高亮`, `笔记`, `复制`, `搜索`, `问 Alan` for text; `存笔记`, `复制截图`, `问 Alan` for PDF regions) directly near the active selection in both Immersive and PageAndPanel modes.
- **Persistent Reading Caret (EPUB & text-layer PDF)**: Refined Slowpage orange pin-caret that persists across reopens, syncs with Home's Resume excerpt, and can be toggled in EPUB `Aa`, PDF `版式`, or the `View` menu.
- **Reading progress `%` & completed read count (`已读 N 遍`)**: Display reading progress percentages, `2pt` progress bars, and completion counts across Home and Library views, with automatic completion on sequential reading and a manual `+1 遍` control.
- **Centered standalone display / part-divider pages**: Automatically center short standalone title/part-divider pages horizontally across spreads and vertically at the 42% optical center while hiding the center gutter hairline.
- **Distinct link & footnote styling, inline footnote popover, and unified bottom-center return pill**: Render superscript footnotes in warm terracotta with a soft pill tint and ordinary body links with subtle dotted underlines; show pointer cursor on hover; hover or click footnotes to read/copy in-place without accidental jumps; and display a unified `← 返回 第 N 页 · ⌘[` pill at the bottom center of the reading area across EPUB and PDF.

### Changed

- **Narrowed macOS click-to-turn hotspots**: Removed wide 25% body click-to-turn zones on desktop macOS in favor of 44 pt edge hover arrow rails.

## [0.1.4] - 2026-12-22

### Fixed

- **CJK lining figures (`lnum`)**: Restrict OpenType old-style figures (`onum`) to Latin books and enable lining figures (`lnum`) for numerals inside CJK books and Resume excerpts so digits like `1940` sit evenly on the baseline alongside Chinese characters.
- **Symmetric CJK closing brackets (`》`/`」`/`』`/`）`/`】`)**: Tighten trailing spacing after closing CJK brackets from `0.5em` to `0.15em` so guillemets like `《如何阅读一本书》的第一` no longer leave a half-em gap after `》`.
- **Zero left-edge clipping on Resume opening brackets**: Reserve a `0.12em` left safety pad in `Typesetter::raster_excerpt` so optically aligned opening `《` never clips against `x=0`.

## [0.1.3] - 2026-12-22

### Added

- **Scanned PDF auto-region capture & toolbar toggle**: Automatically switch pointer drags on image-only / scanned PDF pages (zero selectable text layer) into region screenshot capture with Slowpage orange marquee feedback; add a visible **「框选」** toggle button (`框选截图`) in the PDF reader toolbar and clear PDF region-capture hints in the notes composer and floating notes panel.

## [0.1.2] - 2026-12-21

### Changed

- **Rename typesetter crate to `slowpage-typeset`**: Rename `crates/superreader-typeset` (`superreader-typeset` / `superreader_typeset`) to `crates/slowpage-typeset` (`slowpage-typeset` / `slowpage_typeset`) across the workspace, scripts, governance baselines, and workflows.
- **Typeset Resume excerpts with `slowpage-typeset`**: Wire the Resume (`续读`) screen quote to `slowpage_typeset::Typesetter::raster_excerpt` so display excerpts use our full HarfRust + Skrifa shaping, CJK punctuation squeeze, optical opening-bracket alignment (`《`/`「`/`“`), CJK–Latin/digit spacing, and balanced multi-line breaking (eliminating orphan tails on mixed CJK/digit/Latin sentences).

### Fixed

- **Stable release workflow Bash 3.2 compatibility**: Fix `prerelease_flags[@]: unbound variable` in `.github/workflows/release.yml` when publishing stable tags without a prerelease suffix on macOS `/bin/bash`.

## [0.1.1] - 2026-12-21

Stable release consolidating all `v0.1.1-beta.1` through `v0.1.1-beta.6` improvements plus headless CLI and Dock polish:

### Added

- **Headless JSON CLI & Agent hooks** (#236, #240): Add `slowpage` CLI for library, TOC, and notes JSON operations, plus reader TOC, `goToPage`, `createNote`, semantic export, and `/mnt/slowpage` `toc.json`.
- **NeoRead-inspired reading & library experience** (#211–#219): Enhanced EPUB/PDF typesetting, reading progress rail, library search/sections, PDF fit modes (`page`/`width`/`content`/`column`), and Alan reading companion integration.

### Fixed

- **Dock window list & minimize/restore** (#234, #239): Keep a non-empty `"Slowpage"` window title with `NSWindowTitleVisibility::Hidden` so the macOS Dock right-click menu and `Window` menu always list Slowpage, and deminiaturize properly via NSH `current_window().focus()` on Dock click.
- **Stable reading progress handle & live-resize auto-spread** (#237): Lock the bottom orange reading progress thumb to the rail with zero drift during window resize, enable live-resize EPUB reflow with `viewDidEndLiveResize` finalization, and lower the auto-spread threshold from `1160pt` to `980pt`.
- **Opaque floating popovers & drawers** (#230): Make all reader popovers (`Aa`, find, bookmarks, floating notes), source dropdown menu, and narrow overlay drawer opaque with a crisp hairline border so book text never bleeds through.
- **Reader toolbar & Library/Chat transitions** (#228): Fix top-right toolbar overlap and cleanly dismiss `Resume` when switching library sections, search, or chat.
- **Human-Agent Co-use isolation** (#221, #226, #227): Guard interactive dialogs/pasteboard in background agent mode and eliminate frontmost focus stealing in verification.

## [0.1.1-beta.6] - 2026-12-21

### Fixed

- **Stable reading progress handle & live-resize auto-spread** (#237): Remove spring transform + `NSGlassEffectView` lag from the bottom orange reading progress thumb so it stays locked to the rail during window resize, enable live-resize EPUB reflow (immediate on 1↔2 column auto-spread switches, 64ms throttled during continuous drag) with `viewDidEndLiveResize` finalization, and lower the auto-spread threshold from `1160pt` to `980pt`.

## [0.1.1-beta.5] - 2026-12-21

### Fixed

- **Dock minimize/restore on reopen** (#234): Use NSH-native `current_window().focus()` inside `on_reopen` so `WindowRequest::Focus` dispatches onto the macOS main thread and deminiaturizes the minimized window back onscreen when clicking the Dock icon (verified live on macOS with `AXMinimized` + `kAEReopenApplication`).

## [0.1.1-beta.4] - 2026-12-21

### Fixed

- **Opaque floating popovers, menus, and overlay drawers** (#230): Make all reader popovers (`Aa` appearance menu, find bar/results, bookmarks, floating notes), the source dropdown menu, and the narrow-window overlay drawer opaque with a crisp hairline border so underlying book text never bleeds through.
- **Dock minimize/restore on reopen** (#231): Register `on_reopen` in `ShellRoot` to deminiaturize minimized windows and bring Slowpage back to the foreground when clicking the Dock icon.

## [0.1.1-beta.3] - 2026-12-20

### Fixed

- **Reader toolbar overlap & Resume/Library/Chat transitions** (#228): Prevent reader top-right fullscreen/margin buttons from overlapping Library chrome after `returnToShelf`, automatically dismiss `Resume` (`续读`) when switching `Library Section`, searching, or opening the Alan `Library Chat Panel`, and expose `PDF Fit` (`page` / `width` / `content` / `column`) on the NSH control surface.
- **Background verification & programmatic shelf scroll** (#224–#227): Drive shelf scroll verification directly via NSH `Shelf Books -> scroll` action with zero `CGEvent` / cursor hijacking / `loadavg` idle blocking.

## [0.1.1-beta.2] - 2026-12-19

### Fixed

- **Human-Agent Co-use modal & pasteboard isolation** (#221): Guard `NSSavePanel::runModal()` and `NSPasteboard::generalPasteboard()` reads behind `save_panel::interactive_dialog_allowed()` so `NSH_AGENT_BACKGROUND=1` / `SLOWPAGE_NSH_BACKGROUND=1` runs and `nsh-ui-sdk` Agent-driven actions can never steal focus, keyboard, or mouse, stall the main runloop, or read the user's shared clipboard.

## [0.1.1-beta.1] - 2026-12-18

### Added

- **Deep-reading annotations & transactional undo** (#206, #217): Reading-order note listing with unresolved-anchor fallback (preserving stored passage, body, and replies without silent deletion) and atomic reading-mode `Cmd+Z` undo.
- **Lossless annotated PDF & Markdown export** (#212, #217): Incremental PDF export preserving original bytes as an exact prefix (UTF-16BE `/Contents` with `@alan` replies, 1.5 pt bottom highlight bars for underlines, `/Rotate` and non-zero `MediaBox`/`CropBox` support) and structured reading-order Markdown export via native `NSSavePanel`.
- **PDF deep-reading interactions** (#210, #214, #217): Internal link 250 ms hover preview popover and bounded jump-back stack (`"上一处"` pill), `⌥`-drag normalized figure/formula/table region annotations with cropped thumbnails, and `Cmd+V` clipboard image paste into a SHA-256 deduplicated, magic-byte-validated asset store with reference-counted GC.
- **Offline PDF layout analysis & library structure** (#208, #209, #217, #218): Pure-Rust multi-column reading-order post-processor with formula-number merge and per-page fault isolation, pinned `PP-DocLayoutV3-FP16` SHA-256 model cache with feature-gated `ort` (CoreML/CPU) backend, unified preorder navigation tree (outline + layout titles + bookmarks with SQLite rename/reparent overrides), soft-delete trash with content-hash recovery, and quiet single-line cover-bottom progress respecting `Reduce Motion`.
- **Alan grounding & streaming reliability** (#211, #219): Read-only `/mnt/slowpage` book text blocks and consent-scoped search populated from real EPUB/PDF sources, `ReadSourceLedger` live streaming citation verification suppressing unverified IDs, and 4-channel streaming (`activity`, `draft`, `reasoning`, `delta`) with `alan_turn_commits` idempotent recovery.
- **OpenSpec & workspace hygiene** (#204, #205, #213, #215, #216): Zero-baseline Rust source-size ratchet, `spikes/` to `crates/` workspace layout migration, `AgentPresenceOverlay` (`nsh-ui-sdk` v0.16.0), zero-steal native panel guards, and `openspec/changes/deep-reading-annotations/` specification.

## [0.1.0]

### Added

- macOS spike shell (`spike-shell`) on NSH 0.4.0: PDF via pdfium-render, EPUB via WKWebView, Knuth–Plass justification with on-disk line-break cache, trim presets, window chrome prototypes.
- Rust workspace crates: `spike-report`, `spike-epub`, `spike-pdf`, `spike-measure`, `spike-shell`.
- `scripts/verify` UI verification harness and `docs/verify` records.
- Open-source docs: README, CONTRIBUTING, SECURITY, CI, Dependabot, issue forms (Phase 1; no edits under `spikes/` or `scripts/verify`).
- Dual license **MIT OR Apache-2.0** (`LICENSE-MIT`, `LICENSE-APACHE`; workspace `license` already on `spikes/Cargo.toml` on `main`).

### Changed

- Pin the macOS shell to NSH 0.5.0.
- EPUB direction under evaluation toward an owned pure-Rust typesetter (WKWebView remains default until then).
- `SPIKE_TYPESET=1` paints the owned typesetter's glyph runs. The default EPUB page stays WKWebView.
- `SPIKE_TYPESET=1` keeps the 160 ms page slide, the sentence, contents, in-book links, annotations, bookmarks, in-book find, live reflow, and Bold Word Starts. The stored sentence stays the WKWebView body offset, and the glyph-run page translates it. The default EPUB page stays WKWebView.
- `SPIKE_TYPESET=1` follows the finger and jumps to an in-book footnote named with `id` or `name`. A margin note's start and end stay body Unicode scalars, the numbers WKWebView already stores. The selection anchor stays a UTF-16 body offset. A 2026-11-27 Phase 1 crate run on EB Garamond and Noto Serif CJK SC did not include the WKWebView census, so the default EPUB page stays WKWebView.
- The Phase 1 Iowan Old Style and Songti SC census runs on the official `macos` CI job (`scripts/typeset-census.sh`, GitHub-hosted macOS). [Run 45991366032](https://github.com/realmorrisliu/slowpage/actions/runs/45991366032) recorded `phase1_pass` true in `docs/design/typeset-gate/ci/census.json`. Pride chapter 1, Iowan 22px, column 343.47: crate p95 1.9780 and max 3.9429 against the reader's 3.4286 and 5.4286, warm median 14.849 ms. Column 383.78: crate p95 1.7174 and max 2.1754 against 3.1429 and 4.5714, warm median 11.777 ms. 朝花夕拾 范愛農, Songti 20px, column 372.06: no scored Latin gaps, warm median 11.063 ms. Kinsoku 0, overflow 0, font expansion and letter-spacing off. “acknowledged” measured 138.40px. The EPUB default is the glyph-run page. `SPIKE_TYPESET=0` and a failed open stay on WKWebView.
