---
name: verify-slowpage
description: Drive the spike shell on macOS and score the walkthroughs plus the bars in docs/design/north-star.md. Use when a reader change needs a pass or fail, when the user says verify-slowpage, or before calling a Slowpage PR done.
---

# Verify Slowpage

The product Morris reads is still the spike shell. `scripts/verify` is the pass or fail. A check that the spike does not implement is `pending`. Pending does not pass, and it does not fail the exit code. A failing check exits nonzero.

Read [features/README.md](features/README.md) before driving one feature by hand. The entry command already runs every check in that map.

## Launch

From the repo root:

```sh
just verify --out docs/verify/runs/$RUN_ID
```

`just verify` takes `/tmp/slowpage-verify.lock` with `mkdir`, exiting 75 once if already held or if `spike-shell` is already running (no waiting, nothing killed), and releases it with `rmdir` when the run exits. It records 1-minute `loadavg` telemetry (`load_start` / `load_end`) without refusing startup on load. Do not start a second window run while the lock is held. Pass `--compact-summary` for a compact agent-facing `summary.json` (only `fail`/`blocked` rows plus `counts`). `scripts/verify` launches `spike-shell` with `NSH_AGENT_BACKGROUND=1` (also supported via `SLOWPAGE_NSH_BACKGROUND=1`) and a per-run `SLOWPAGE_CONTROL_SOCKET` (`nsh-agent/0.3`, enabled by default; opt out with `SLOWPAGE_CONTROL_IPC=0`). For headless library/TOC/notes inspection without launching a window, use the `slowpage` JSON CLI (`cargo run -p spike-library --bin slowpage -- ...`). See [Tooling](../../../docs/tooling.md#agent-control-ipc-controlsock--background-mode) for registered semantic controls and CLI subcommands.

The script builds `spike-shell` and `spike-measure` in release, then starts each drive as its own process. A PDF drive is ready when Accessibility shows the paper title and a `N pages left` footer. An EPUB drive is ready when the footer shows `N/M` with more than one page and `page left in this chapter` or `pages left in this chapter`. There is no shared server and no seeded database.

Use the separate package commands in [Tooling](../../../docs/tooling.md) to build the two binaries.

Fixtures live outside the repo, where the spike already looks:

- `$SPIKE_GPT3` or `/tmp/superreader-fixtures/gpt3.pdf`
- `$SPIKE_PRIDE` or `/tmp/superreader-fixtures/pride-se.epub`
- `$SPIKE_PDFIUM` or `/tmp/pdfium/lib`, the directory that holds `libpdfium.dylib`. A path that already ends at the dylib file is accepted too.

If doctor says one is missing, run `spikes/fetch-fixtures.sh`. That script downloads into `/tmp`. Do not invent a second fixture path.

## Doctor

```sh
scripts/verify --doctor
```

This is read-only. It checks `nsh` is 0.10.0, the shell crate pins `nsh-core`, `nsh-base`, and `nsh-platform-macos` at `=0.10.0`, the fixtures exist, Cargo.lock has neither the `epub` crate nor `mupdf`, the machine is macOS, and no `spike-shell` process is already running. A running shell belongs to someone else. Do not kill it.

Bookmarks and whole-book find are library tests in `spike-library` (`column`) plus `dom_text` in `spike-epub`. They cover a bookmark that survives reopen, undo, and a second book; the add path storing an excerpt or a place fallback; an EPUB anchor that survives a column-page change while a PDF page stays its own bookmark; a query that crosses units; EPUB next and previous by spine order, including the current hit, the adjacent hit, and a wrap; a scan that does not jump to an earlier chapter while the current one is still ahead; a late result and an unfinished composition; empty text versus a failed read versus an unfinished scan; Escape restoring only the same editor; and one return origin. `dom_text_matches_the_page_script` is the character contract with the reading page script: named and numeric entities, a leading em dash, the word joiner, UTF-16 and astral offsets, and the nodes the page walker drops. Shift+Return is bound only while find is open. The Mac window, WebKit, and `nsh test` are still required before those paths can pass. A green library run is not that pass.

## Drive

Two drivers. Do not swap them.

Headless `nsh test` reads the NSH tree. The test file is `apps/macos/shell.test.tsx`. It opens the Rust root `SpikeApp` from `apps/macos/nsh.json`. The texts it can see are the toolbar and the footer slots. It asserts the tree contains no `SuperReader spike`, no `night`, no `theme`, and no `spread`.

`nsh test` does not see pixels inside a native `NSView`. pdfium bitmaps and WKWebView are invisible to it. The headless runner also does not construct `reader.stage`, so it never receives the footer strings the stage publishes.

The window driver launches the release `spike-shell` from the target directory `cargo metadata` reports. It does not assume `spikes/target/release`, and it does not set `CARGO_TARGET_DIR`. It captures that process's window with `screencapture -l` after `CGWindowListCopyWindowInfo` finds the window id. It does not click the user's other apps and it does not call `screencapture` on a rectangle of the desktop. PDF footer strings come from Accessibility. WKWebView hides those NSH texts from Accessibility, so the EPUB footer is read with Vision from the captured PNG.

The env vars are the same commands the keys send. The reading window hides the traffic lights and the book title until the pointer is at the top. `just verify --subset reading-chrome` scores that fade from one library session. The blur file and the status log exist only while `SLOWPAGE_VERIFY_SESSION` (legacy fallback: `SUPERREADER_VERIFY_SESSION`) is set on that process. The structure rows read status and AppKit values. The shot rows pass only for a PNG, and that pass does not score pixels. The GPUI title row and the visual row stay `blocked`. `nsh test` does not see either. `--self-test` scores the sample log and does not launch the app. A `blocked` row is not a pass. `SPIKE_DRAG=1` is the two-line drag. `SPIKE_SCALE=zoom-2x` is Command plus. `SPIKE_MODE=webkit` is the EPUB page. `SPIKE_SELECT=1` with `SPIKE_RELOAD=1` marks `truth universally acknowledged` and reloads. `SPIKE_TURN=1` turns one page. `SPIKE_PLAY=1` turns three times so a recording can see the slide. `SPIKE_BOOK` selects `pride`, `zhaohua`, `styled`, `plain-en`, `plain-zh`, or `fixed`. The trim is the View menu. A real launch saves it in `~/Library/Application Support/app.slowpage.reader/settings.json`. `scripts/verify` sets `SLOWPAGE_SUPPORT_DIR` to a fresh temp directory for that run, and the shell reads settings and the line-break cache from there. An empty override is the real directory. The footer is `N/M页` and `本章还剩X页`.

Perf numbers come from `spike-measure pdf pdfium retina-1x`, five release runs. The open-to-first floor is under 100 ms. The later-page median floor is at or under 16.7 ms. The median is the lower middle sample, the same rule as `spike-report`. The timed work is `Document::raster`. Each sample checks the bitmap length, the error count, and the two title phrases.

## Evidence

The run directory holds `summary.json`, `diagnostics.json`, the screenshots, the Accessibility dumps, `nsh-junit.xml`, and `measure.json`. `summary.json` is the agent-facing result (status, `counts`, check rows, and a pointer to `diagnostics.json`); host `loadavg`, `top` process snapshots, `warm_phases`, and full rows live in `diagnostics.json`. With `--compact-summary`, `summary.json` is compact JSON containing only `fail`/`blocked` checks. The run replaces any previous summary with a `running` file before the checks, and that file is not reusable. `ok` is true only when no check has status `fail` or `blocked`. A finished file records `run_id`, `head`, and `session`. `status` `failed` is not reusable. Its `head` field is `git rev-parse HEAD`. Each check has `id`, `feature`, `status` of `pass`, `fail`, `pending`, or `blocked`, `driver`, and `detail`.

A proof shows the action and the resulting state. The PDF shots are the highlight at retina 1x and at zoom 2x. The EPUB shot is Pride with the footer and the mark. The highlight check counts yellow paper pixels and dark ink pixels inside that band. A yellow band with no ink fails.

Run outputs go under `docs/verify/runs/`, which is gitignored. Copy a sample into the repo only when someone explicitly asks to keep one.

## Cleanup

The script terminates the `spike-shell` pid it started. It does not signal a process by name. Screenshots and `summary.json` stay in the run directory. The spike itself still writes `/tmp/slowpage-spike/webkit.json` and `drag.txt`. The script copies those into the run directory and does not delete the `/tmp` originals.

One verify at a time. A second run is refused while a shell is up, because both would write the same `/tmp` anchor file and both would own a window.

## Helpers

```sh
scripts/verify --self-test
scripts/verify --doctor
scripts/verify --out docs/verify/runs/manual
```

## Preflight

Before the full suite, prove the shell form on its own. This builds the release shell, launches the fixture library in an isolated temp support directory, and scores only that form. It walks 1440, the 578 by 528 minimum, and fullscreen enter, settled, and exit, and it requires the accessibility titles and a shelf wheel that moves pixels. It does not install to `/Applications` and it does not set `CARGO_TARGET_DIR`.

```sh
just verify --subset preflight --out /tmp/slowpage-preflight-s2-1-9
```

`shell-form-fixture`, `shell-shelf-scroll`, and `shell-clip` have to pass. `frames/` has to contain `1440`, `minimum`, `fullscreen-enter`, `fullscreen-settled`, and `fullscreen-exit`. `form-minimum.png`, `form-fullscreen.png`, and `form-restored.png` have to exist, and the fullscreen capture has to differ from the windowed one. The wheel before and after captures have to differ. A pass here is the gate for the full suite. The full suite uses a new run directory and still scores every other row.

`--self-test` checks the median, the footer patterns, and the highlight pixel rule. It does not launch the app.

Keep the map honest with `/maintain-verification-skill` when the reader gains a real feature or a check starts lying.
