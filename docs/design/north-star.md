# Goals and hard principles

SuperReader replaces Apple Books for Morris. The agent features matter equally with reading. Ask, explain, or translate a selection. Summarize a chapter. Search across the library. Let other agents read the library and the notes.

The product is opinionated. Settings stay few, and Morris's taste decides.

## How we work

Every line of work first lands the thinnest end-to-end path on main: a real AppKit window, real data, from input to screen. Then it thickens layer by layer. No big PRs accumulating on a branch.

One PR does one independently verifiable thing and merges as soon as it is verified. Push at least at every visible step, even as a draft.

Every step says what is still missing from the final bar: Apple Books-level UI, typesetter gate B, and the library targets that beat dalibre. Acceptance criteria are never lowered, only split into smaller steps.

Every change Morris can see gets screenshots.

The icon flow is in `CONTRIBUTING.md`, under Icons.

Verify runs on the Mac take `/tmp/superreader-verify.lock` and wait until the 1-minute load average is under 8. The summary records that load at the start and at the end. A timing check that failed while the load was high is run again under that rule before it is reported.

## Hard principles

No theme switching, and no night mode, ever. A reader with night mode is unacceptable.

## Adaptive layout, nothing clipped

No UI element may be clipped or overflow its container, and sizes adapt to the window instead of being fixed for one width.

- Every view defines its behavior from the minimum window to full screen. A container that only fits one window size is not allowed.
- Text truncates with an ellipsis. The full string stays in the tooltip and the accessibility label. A glyph is never cut in half.
- Home carries the last passage and book switcher. The library shows each book once. The cover grid shares its width and column calculation with hit testing. Sizes and minimums are in `docs/design/shell-tokens.md`.
- Hide chat when its 320-point column would crowd out the two-column shelf. The reading annotation margin follows its own layout rules.

Single-page reading only. There is no two-page spread, and there is no setting that turns one on.

The liked reference is Apple Books on one page of 《穷查理宝典》. The toolbar carries the book title. The footer shows the page as `590/1146` and the pages left in the chapter.

![Apple Books single page, the layout SuperReader keeps](references/books-single.png)

The disliked reference is the same book as a two-page spread.

![Apple Books two-page spread, a layout SuperReader does not build](references/books-double.png)

## Stack

The app is Rust on NSH, pinned at v0.9.0 with nsh-ui-sdk 0.11.0, macOS first. PDF pages ship `libpdfium.dylib` through pdfium-render. EPUB pages open on the glyph-run page from `crates/superreader-typeset`. `SPIKE_TYPESET=1` is that same request. `SPIKE_TYPESET=0`, a missing face, or a chapter the crate cannot open stays on the system WKWebView. Morris approved a 2.0 ceiling on all-lines word-gap p95 on 2026-12-02. The crate must also stay no worse than the reader on the same build, fonts, and width. The 2026-11-27 macOS census recorded crate p95 1.978 and 1.7174, which already sit under 2.0. That census was not run as a 2.0-bar check. The worst-line max is not capped. The page carries the reading interactions. LLM calls go through [openrouter-rs](https://github.com/realmorrisliu/openrouter-rs). Annotations live in SQLite. The full-text index is tantivy. AGPL dependencies stay out, including MuPDF. The GPL `epub` crate stays out. EPUB parsing uses rbook.

## NSH alignment

Recorded on 2026-11-10, against the 0.4.0 docs. The shell follows the Rust app in [Project structure](https://nsh.dev/docs/project-structure.md), the window and menu APIs in [nsh/desktop](https://nsh.dev/modules/nsh-desktop.md), and the headless checks in [Testing](https://nsh.dev/docs/testing-and-trace.md). The menu shape is the `examples/desktop` application menu. What still sits on objc2, and why, is in `docs/nsh.md`.

Patterns we follow:

- `apps/macos/nsh.json` is the app root. `rust` is `.` and `root` is `SpikeApp`. `lib.rs` registers that component with `#[native_module]` and `#[component]`, as the Rust example does.
- The window sets a hidden title bar through `window().attributes`, with `TitleBarStyle::Hidden` and height `chrome::TOP` (48 points). NSH 0.7.2 centers the traffic lights in that height and does not install a toolbar. The `run_app` host stays hidden. In full screen the title bar area is zero, and AppKit shows the bar when the pointer reaches the top of the screen.
- The page and the card are Books-white `#ffffff`, with no cream or yellow paper. Until S1 the spike uses that white as the root view background, and NSH copies an opaque view that fills the window onto the surface layer. S1 paints the window base the light gray field in `docs/design/shell/spec.md` and keeps the card white.
- The menu is the documented `AppMenu` pattern. An `effect` calls `set_application_menu` and rebuilds it when the trim signal changes. On macOS the first menu is the app menu of roles (About, Hide, Hide Others, Quit). Edit is the edit roles, including Select All. View items use `.checked` against the current trim. The Window menu's full screen item is `MenuRole::ToggleFullScreen`.
- `apps/macos/shell.test.tsx` imports `expect`, `open`, and `test` from `nsh/test`. Three checks use `toContain`. The title check uses `not.toContain` for `SuperReader spike`. `scripts/verify` runs them with `nsh test`.

Where we differ, on purpose:

- The book title is an `NSTextField` in the content view, and it fades with the traffic lights. The documented title bar is an NSH view with `window_drag` and padding from `title_bar().left`. That row stays hidden while an EPUB is open, because the title the reader sees has to fade.
- A drag on the page mat uses `performWindowDragWithEvent` on the native stage view. `window_drag` marks NSH views. The stage view keeps the click so a drag on the page can select text.
- The fitted window uses AppKit `setFrame`. The fit math reads `visibleFrame`, whose origin is the bottom left. `set_frame` measures from the top left of the primary screen, with y growing down.
- `SPIKE_FULLSCREEN` calls `toggleFullScreen` on the timer that owns the view. `toggle_full_screen` has to run under an NSH owner, and that timer has none. The menu item stays the role.
- The window is ordered front with `activateIgnoringOtherApps`. `order_front` calls `activate`.
- `FullScreenPrimary` is added to the window's collection behavior. `set_level` is the NSH call that sets collection behavior, and it replaces the behavior with `MoveToActiveSpace`.
- The titlebar hairline is cleared with `setTitlebarSeparatorStyle`. The traffic lights fade by setting the alpha of `standardWindowButton`. NSH exposes neither.
- EPUB pages paint the typesetter's glyph runs in the page rectangle, and PDF pages are a pdfium bitmap. The page is outside NSH's `WebView`. `SPIKE_TYPESET=1` is the same EPUB request. `SPIKE_TYPESET=0` stays on WKWebView, and so does a chapter the crate cannot open. PDF via pdfium-render stays.
- `main.rs` calls `run_app` so the spike can register the native stage and set the opening size. Verify launches that binary. `nsh test` still opens the app the documented way, from `nsh.json`.

## Agents and alan

Other agents, alan included, reach the library and the notes through a `superreader` command that prints JSON, plus a skill. An MCP server is a thin wrapper later, and only for clients that cannot run a terminal.

alan's bash runs under a macOS Seatbelt sandbox that denies writes outside mounted directories. A `superreader` write is applied by the running SuperReader app. The command does not open the database itself.

Picked on 2026-11-17. This decision supersedes the 2026-11-03 decision of no linking, a one-shot alan process, and a full reply. SuperReader owns the library, the SQLite annotations, tantivy, the comment threads, and the comment UI. SuperReader embeds alan in-process through the facade in [alan pull request 1109](https://github.com/thinksmart-systems/alan/pull/1109). That facade is `alan_os_host::embed` in crate `alan-os-host`. The types are `EmbeddedAlan` and `EmbeddedConfig::isolated`. `LlmSource::Factory` takes a host-supplied `LlmClientFactory`. SuperReader registers its app tools through `EmbeddedConfig::with_tools`, which takes a `ToolRegistry`. A reply is `EmbedEvent::TextDelta` from `EmbedEventStream::next_event`. `RootAgentClient::event_stream` opens that stream. SuperReader's SQLite owns the conversation history. Each ask sends that thread as context. The annotation id and the thread id live in SuperReader.

The reading form shows highlights, notes, and agent responses in an annotation margin. The library form's chat panel is a separate region. The margin's contents are the hard requirement in the next section. Which margin facts are approved is the annotation margin section of `docs/design/shell/spec.md`. The spike still keeps a stable anchor that a comment thread can hang on. Shell slices do not embed alan.

`EmbedEventStream::next_event` is on public alan. SuperReader integrates after shell slices S3 and S4. This repository does not start that work now.

## Annotation margin (hard requirement, 2026-11-10)

The right panel is an annotation stream aligned with the text, not a chat interface.

- Each annotation is a small card, vertically aligned with the line it highlights (like Google Docs or Notion comment margins). When cards crowd together they flow downward; when one is selected it snaps to its line in the text.
- @alan's replies are a thread under that annotation, so the conversation hangs on the original passage instead of becoming a separate chat window detached from the book.
- A single input box stays at the bottom of the panel for questions about the whole book or the current page that don't point to one sentence. Those conversations attach to "current page" and move with page turns.
- Cards stay collapsed to one or two lines by default, showing only the annotator and the first sentence, and expand on hover or select. The panel should look like marginalia on a book page, not an IM.

## Icons

IconMCP is the only icon library. The global parameters are outline, stroke 1.25, and radius 2. Solid is for a selected or active state only.

The shell rasterizes each SVG at runtime with resvg into a template image. AppKit tints that image for the window appearance. A selected icon can use the accent color. The SVG bytes are in the binary, so a run does not contact IconMCP.

The contents control is the first item in the unified toolbar. It is inserted once the traffic lights are shown, which leaves it 26pt after the zoom button and centered on that button. Inserting it while the lights are faded parks it on the minimize button, and it stays there. The glyph is IconMCP `generic` / `list`, outline, stroke 1.25, radius 2. S1 keeps this glyph as the sidebar toggle. While the sidebar is shown, the glyph sits on the sidebar's top row and the toolbar does not repeat it. While the sidebar is hidden, this toolbar placement still applies.

The paper is Books-white `#ffffff`. There is no night mode. A dark window appearance paints a template icon light, so the icon disappears on that paper. The light appearance is the one that sits on the page.

Attribution for IconMCP and each set in use is in `assets/icons/NOTICE`.

## App shell (2026-11-11)

Morris approved the shell on 2026-11-11, and it comes before any other feature. The layout reference is `docs/design/shell/spec.md`. The slices are S1 through S5, in that order, in the spec and in `docs/roadmap.md`.

The window base is a light gray macOS vibrancy field. No divider sits between the sidebar, the card, and the right region.

One white card fills the area between the sidebar and the right region. The radius is 12 points. The inset is 6 points on every side, with a soft shadow. Immersive reading sets the inset to 0, hides the gray field, and takes the card to the window edges.

Full is the launch form. The sidebar is shown, the card is the library, and the right region is the chat panel. The chat panel is 320 points wide, open at launch, and sits on the gray base. Page and panel is the reading form. Opening a book hides the sidebar, puts the page in the card, and replaces the chat panel with the annotation margin. Immersive reading shows the card edge to edge.

The annotation margin anchors each highlight, note, and agent response to the line it refers to, aligned with that line, and the notes move with the page. Asking about a selection adds one of those notes. The bottom input and the card rules are the 2026-11-10 hard requirement above. Which margin facts are approved is the annotation margin section of `docs/design/shell/spec.md`. The shell draws the approved column, cover, and control. It draws a stored note when that page has a line. Return in the existing bottom input saves a local note. There is still no edit or reply control, and the shell does not call an agent. S3 is not done.

The sidebar is the version B text rows, 220 points wide. The icon rail is rejected. The traffic lights and the sidebar toggle share the top row.

S1 removes the empty-window Open button, the `open -a` and Open With checks, and the bare shelf screen. It does not repair them. `spikes/library` stays.

## Reading interactions (2026-11-17)

Morris confirmed the reading-form interaction rule on 2026-11-17. S3, S4, and every slice after them get every interaction detail right. The checklist and the performance floors are in `docs/design/reading-interactions.md`. An item merges on the necessary cloud checks and an independent review. A GUI run, `nsh test`, or a Mac recording that did not happen stays not run, and it is not a pass.

## Left bar measurement (2026-11-10)

Until S1, the spike sizes the whole left bar from the traffic lights. `.cursor/skills/verify-slowpage/features/sidebar.md` scores that bar. The measured width is the zoom button's right edge plus the close button's left edge, after those frames are converted to window coordinates. The left gap is the close button's left edge. The right gap is that width minus the zoom button's right edge. The two gaps differ by at most 0.5 points. The width is read from AppKit after layout. It is not a hardcoded estimate. A resize does not change it. Read the buttons again when the window is created, when the toolbar style changes, when immersive reading starts or ends, and when the window enters or leaves full screen.

The shell sidebar is 220 points wide. The same measurement sizes only the top row's left inset, and those two inset gaps differ by at most 0.5 points.

Until S3, the spike centers the page in the area from the bar's right edge to the window's right edge. The book title stays centered on the full window. The toolbar title sits in the middle of the window, and the toolbar controls stay in a group just after the traffic lights. The shell puts the open book's page in the card. Below 818 points a shown margin covers the right side and the page box stays. At and above 818 a shown margin is the 240 point column and the page fits the card beside it. The gap that lines a card up with its line stays unset in `docs/design/shell/spec.md`.

## Decision log

- 2026-11-03. No night mode, and no theme switching.
- 2026-11-03. Single-page reading only. The spread in the disliked reference is out.
- 2026-11-03. alan is a one-shot process with piped stdin and a whole stdout reply. The comment path does not link alan into the reader, and it does not speak alan's socket protocol. Superseded on 2026-11-17.
- 2026-11-17. SuperReader embeds alan in-process, as written in Agents and alan. This supersedes the 2026-11-03 decision above. Integration waits for shell slices S3 and S4.
- 2026-11-03. PDF rendering is pdfium, because the later-page median stays under 16.7 ms and the glyph boxes are complete.
- 2026-11-03. EPUB pages use the system WKWebView, because it keeps the publisher CSS and a selection that survives reload. UNDER RE-EVALUATION (2026-11-10). Morris wants to consider a fully native, pure-Rust EPUB implementation on NSH, for cross-platform reach and full control of layout. Research is in progress. PDF via pdfium-render is unchanged.
- 2026-11-10. PDF still ships `libpdfium.dylib` through pdfium-render. The WebKit EPUB page is the part under re-evaluation, so a pure-Rust reader is open again for EPUB only.
- 2026-11-10. The shell follows NSH's Rust app, hidden title bar, application menu, and `nsh test` patterns. The fades, the fitted frame, the stage drag, and the page surfaces stay on objc2. The list is under NSH alignment above.
- 2026-11-10. The owned EPUB typesetter is `crates/superreader-typeset`. `Typesetter::open` loads the faces. `compose` returns glyph runs, a caret of node and offset with no page, hit testing, and selection rects. The Mac view that paints those runs is the next change. WKWebView stays the reader until phase 1 of the typesetter gate passes.
- 2026-11-10. Three fallbacks, and a book's own CSS wins over each one. CJK punctuation compresses by JLREQ and hangs a closing mark at the line end. English hyphenation uses the TeX defaults, penalty 50, two letters before the hyphen and three after. A CJK and Latin boundary takes a quarter em of glue. The checks are `jlreq_hang_drops_edge_aki_and_hangs_closing_marks`, `tex_hyphen_defaults_break_hyphenation_at_two_and_six`, and `cjk_latin_quarter_em_on_of_zhaohua_and_mid_line`. `publisher_hanging_punctuation_none_beats_the_fallback` and `publisher_hyphens_none_beats_the_fallback` keep an explicit publisher value in force.
- 2026-11-10. Latin lines use TeX's three passes. Pass 1 is the pretolerance pass and does not hyphenate. Pass 2 is the tolerance pass and does. Both stay inside the 0.75 adjustment cap, which is the visual target. Glue stretch equals the space width. TeX badness 100 and 200 allow ratios of 1 and about 1.26. A trial of those thresholds raised Pride chapter 1 word-gap p95 from 2.13 to 2.68, so the passes use the cap. Pass 3 adds emergencystretch to every word-space glue and tries 1em, then 2em, keeping that set only when its true ratios are tighter than the minimum-demerit set. A paragraph that is still infeasible is set by total demerits. `pride_chapter_one_breakpoints_match_the_javascript_breaker` matches the JavaScript breaker on the same item widths. CJK-heavy paragraphs use ICU strict line breaks and a longest fit, because a per-character active set does not finish. `zhaohua_has_no_kinsoku_violations_or_overflow` is clear. `mixed_phonetic_line_does_not_overflow` covers the phonetic line `la者“的”也；“兒”`.
- 2026-11-10. Phase 1 of the typesetter gate replaces the word-gap p95 ≤ 1.37 bar and the owned-line-only set. One gap is the drawn inter-word space divided by that font's natural space, sampled per space, nearest-rank p95. The sample is every justified line in the chapter. A paragraph's last line is out, and so is a line with fewer than two spaces, a CJK line, and a line that is not justified. The four conditions are: the crate's all-lines p95 is no worse than the reader's all-lines p95 measured on the same build, fonts, and width; zero CJK kinsoku violations; zero overflow; and at most 50 ms per chapter. The recorded baseline, which is not the bar, is Pride chapter 1, paperback, Iowan 22px, column 343.47 CSS px, where the reader scored p95 3.4286 and max 5.4286 (owned lines 1.2478/1.4799, WebKit-fallback lines 3.5714/5.4286), measured by bc-498e04f9 on cfe3404 at load 8.9. The gate runs on strict Knuth-Plass. `--font-expand` and `--letter-space` stay off by default, and a run with either on does not pass. Tighten later.
- 2026-11-10. EB Garamond Regular's space advance is 200 units in a 1000-unit em, read from the font's hmtx table at glyph 2426. The same physical gap therefore reads as a higher ratio than it would on a face with a wider space. A public advance width for the space glyph in Apple Iowan Old Style was not found, so this record does not rescale the figure. Phase 1 scores the face the reader is using, on that face's own space. The product's Iowan measure of the word acknowledged is 138.4 px at 22 px. EB Garamond sets that word at 119.9 px.
- 2026-11-10. An inline element stays inside its paragraph. Closing `abbr` or `em` used to flush the block, so Pride chapter 1 became 53 fragments and the breaker was fitting the wrong text. The chapter source has 34 `p` elements and one `h2`. The layout now has 35 blocks. `pride_chapter_blocks_match_source_paragraphs` locks that count, and it checks that “My dear Mr. Bennet” and the italic “You want to tell me” each stay one paragraph. A ligature is one harfrust glyph. The component characters no longer keep a half-em advance, which was the hole in “first”, “fixed”, and “Netherfield”. `fi_ligature_advance_matches_the_shaped_width` requires the placed advances to abut and to sum to the shaped width. Curly quotes are East Asian Width Ambiguous. Next to a CJK neighbour they are CJK punctuation, so the quarter-em boundary glue is not inserted. `ambiguous_quotes_take_no_cjk_latin_glue` locks that. The source of 叫做《一覺》 has no space before the bracket. The gap there is the half-em opening aki, because the character before it is 做.
- 2026-11-10. Pride chapter 1, after those three fixes, has 35 blocks and 114 lines. 49 scored lines fit the 0.75 cap and 15 do not. Over the lines that fit, gap p95 is 1.6635 and the max is 1.7027, on 376 gaps. Over every scored line, gap p95 is 2.2016 and the max is 3.3863, on 472 gaps. Of those 472 gaps, 318 have an adjustment ratio at or under 0.5, and 96 have a ratio above 0.75. The earlier 2.1088 was measured while paragraphs were split and ligature widths were inflated, so it is not the figure for this text. The worst line is still “But consider your daughters. Only”, adjustment ratio 2.3863, gap 3.3863, four spaces. Then “You mistake me, my dear. I have a” at 1.6898, “However little known the feelings or” at 1.6828, “to be anything extraordinary now. When a” at 1.2226, “that I am thinking of his marrying one of” at 1.2016, “It is a truth universally acknowledged,” at 1.1275, “Why, my dear, you must know, Mrs.” at 1.1198, “and ignorant like other girls; but Lizzy has” at 1.1088, “Depend upon it, my dear, that when” at 1.0134, and “It is more than I engage for, I assure” at 0.9839. Overflow is 0. Pass 3 still loses to minimum demerits on the true ratio, so the page keeps that set. Phase 1, recorded above, replaces that bar. The figure is not clamped, and justified lines still reach the measure.
- 2026-11-10. Release timing on a 4-core machine, uptime 3 hours 22 minutes, load 0.00, 0.01, 0.02. Fonts were already open. Five warm layouts followed one cold layout. Pride and Prejudice chapter 1 had a warm median of 6.308 ms, range 6.234 to 6.383, cold 6.758. Shaping took 3.424 ms and breaking 1.655 ms, so shaping is the limiter. 6 pages, 114 lines, 13 hyphenated, kinsoku 0, overflow 0. Word-gap p95 was 2.2016 and the max was 3.3863. The 朝花夕拾 opening file had a warm median of 15.689 ms, range 15.614 to 16.618, cold 17.959. Shaping took 4.914 ms and breaking 6.338 ms, so breaking is the limiter. 65 pages, 1286 lines, kinsoku 0, overflow 0, word-gap p95 1.000. Both chapters are under the 50 ms layout bar. The run reported no error. The faces are EB Garamond and Noto Serif CJK SC. `typeset-pages` takes those font paths plus `--measure` and `--size`. The default Latin measure is 384.48 px at 22 px. The product paperback measure is 383.78 px at 22 px. The default CJK measure is 416.52 px at 20 px.
- 2026-11-10. The typesetter's paper is Apple Books white, #FFFFFF. Rendered page images use that background. Ink stays #1c1915.
- 2026-11-10. A measurement pass, flags only, left the gate and the defaults alone. `typeset-pages` can set `--tex-shrink`, `--font-expand`, `--letter-space`, and `--tolerance`. At 343.47 px and 22 px on EB Garamond, the baseline word-gap p95 is 2.2280. TeX shrink of one third of the space does not move it. Font expansion of 2 percent and letter-spacing of 1 percent together bring it to 1.6415, with 0 of 54 scored lines over the cap, 4 hyphenated lines, and a hyphen run of 1. That is the best cell on this face. The phase 1 gate does not turn those flags on. The same pair at 383.78 px is 1.4758. Liberation Serif, whose space is 0.250 em against EB Garamond's 0.200 em, reaches 1.5506 at 343.47 px with the same pair. Tolerance and looseness, with the hyphen penalty left at 50, tie the EB Garamond baseline. 朝花夕拾 stays at 0 kinsoku and 0 overflow on every flag. Expansion is not applied to a CJK fill line.
- 2026-11-03. One EPUB reading view. The publication's font and layout win. Fallbacks live in `@layer spike-fallback` and fill only what the book leaves unset. Latin fallback is Iowan Old Style with the large narrow page. Chinese and Japanese fallback is Songti SC with the wider page. The paper is Books-white `#ffffff`, with no cream or yellow. The turn is the 160ms slide. The footer stays visible.
- 2026-11-03. The page box has a fixed ratio, centered and scaled uniformly. The choices are 32开 at 130 by 184 mm, paperback at 129 by 198 mm, and US Trade at 140 by 216 mm. A fixed-layout EPUB viewport and a PDF page box ignore that setting. Changing the trim repaginates a reflowable book and keeps the text anchor.
- 2026-11-03. Default trim is paperback, picked by Morris. 32开 and US Trade stay in the menu. A missing settings file opens at the paperback ratio.
- 2026-11-04. The reading window is the page. Traffic lights and the book title fade in at the top. The footer sits in the page's bottom margin, on the measure. Full screen scales the page with the type. The lights are the system buttons on an empty unified toolbar, so they match the current macOS window.
- 2026-11-10. The left bar has a fixed width that centers the traffic lights. The width is the zoom button's right edge plus the close button's left edge, read from AppKit after layout. A resize does not change it. The 2026-11-11 shell keeps this measurement for the sidebar's top-row inset.
- 2026-11-10. The reading-form right panel is the annotation margin in Annotation margin (hard requirement, 2026-11-10). Pull request 14's card, type size, connector, and drawer picks are in `docs/design/shell/spec.md`.
- 2026-11-11. The app shell lands before any other feature. The layout reference is `docs/design/shell/spec.md`. Full shows the library and the chat panel. Page and panel shows the page and the annotation margin. Immersive reading shows the card edge to edge. Shell slices still do not embed alan.
- 2026-11-20. Mochi conveyed Morris's choice at 15:49 Asia/Shanghai. The annotation margin section of `docs/design/shell/spec.md` records it. Items that section still marks unset stay unset. S3, S4, and checklist item 10 are not done.
- 2026-11-20. Mochi conveyed Morris's choice at 16:03 Asia/Shanghai, after the open drawer, the threshold, and the state frames. The same section records it. The shell uses that layout. The margin has no note cards. A trackpad lift starts the 160 ms slide. Checklist item 3's finger-following animation stays open. S3, S4, and checklist item 10 are not done.
- 2026-11-11. The sidebar is 220 points of text rows. Morris rejected the icon rail.
- 2026-11-17. Reading-form interactions follow `docs/design/reading-interactions.md`. An item merges on the necessary cloud checks and an independent review. A run that did not happen stays not run, and it is not a pass.
- 2026-11-20. Morris chose that an EPUB turn blocked at the first or last page of the open chapter eases back to that same column. The ease is at most 24 CSS pixels and at most 6 percent of the column width, over the existing 160 ms turn. The page number and the stored sentence stay. A contents choice, an in-book link, and a return still change chapters. PDF paging is unchanged. Checklist item 3 is not done. The page script has no reduce-motion switch, and this choice does not add one.
- 2026-11-20. On the shell reading window the traffic lights and the book title share one alpha. The pointer in the top 56 points shows them. Leaving that band holds them for 400 ms, then fades them by a 0.25 step. A key, Space, a trackpad swipe, and an edge click do not show them. Losing the window key hides them. Opening another book sets the reading identity before the first status and cuts the fade. A real size change drops the pending delay on the next pump. The lights crossing half alpha does not. The measured button frames and the fullscreen reparent coordinates stay. Checklist item 8 is not done. NSH stays at 0.5.1, and the AppKit toolbar stays off.
- 2026-11-20. Control-Command-I and the View menu item enter and leave immersive reading while a book is open. Escape returns to Page and panel with the margin shown.
- 2026-11-20. A trackpad finger moves the current page by the gesture's own points, clamped to the fitted page. The existing 160 ms cosine starts from that offset: the rest of the page on a commit, and back to the same page on a shorter lift. The footer and the stored page change when the glide lands. A PDF does not draw the blocked-edge ease and does not rubber-band past the first or last page. No rubber-band distance was approved. EPUB already painted this follow in the page script. Checklist item 3 is not done.
- 2026-11-20. Morris, through Mochi, at 20:15 Asia/Shanghai, approved the six-picture scheme. The window button and the 160 ms cosine are that scheme. The page keeps its departing frame until the motion lands. A second toggle or Escape returns from the current rectangle in at most 160 ms. The command drops the held finger, the flying page, and the queued page without writing. The toolbar stays off. S4 is not done, because the Mac window, `nsh test`, WebKit, and a real library were not run. Checklist item 3 is not done.
- 2026-11-24. Morris approved the S5 / post-S5 native material upgrade for the macOS shell: keep the `#FFFFFF` Books-white card and reading paper opaque and keep `Appearance::Light` locked (no night mode, no theme switching, no `NSToolbar`). Upgrade the light-gray window base field to real `NSVisualEffectView` (`BehindWindow`, `FollowsWindowActiveState`, `NSAppearanceNameAqua`), and upgrade floating reading HUD controls (`contents_button`, `hover_title`, `immersive_button`, `margin_toggle`), `source_menu`, and the `< 818pt` covering annotation drawer backdrop to macOS 26 `NSGlassEffectView` / `NSGlassEffectContainerView` via `objc2-app-kit` (`0.3.2` already ships the bindings) with runtime `objc2::available!(macos = 26.0)` -> `NSVisualEffectView` fallback. Inner `208pt` margin cards and the composer stay opaque `#FFFFFF`.
- 2026-11-24. Morris approved adding OS accessibility support (`NSWorkspace.accessibilityDisplayShouldReduceMotion` and `accessibilityDisplayShouldReduceTransparency`) in `ease.rs` and `chrome.rs` so slides and translucent glass degrade cleanly (superseding the 2026-11-20 "no reduce-motion switch" note).
- 2026-11-24. Morris approved starting Slowpage's official website and brand visual system in `website/` inside this repository using **Solid 2.0 (`solid-js@^2.0.0`, `@solidjs/vite-plugin`) + Vercel Labs UI SDK (`@ui-sdk/core`, `@ui-sdk/solid`) + Tailwind CSS v4**, paired with a standalone MIT-licensed Solid 2.0 port of `bilalgursen/liquid-glass` (`solid-liquid-glass`). The website applies Liquid Glass strictly to floating navigation, chrome controls, and interactive widgets against calm opaque `#FFFFFF` reading paper specimens (`docs/design/brand-and-website.md`).
- 2026-11-26. The Mac glyph-run view is behind `SPIKE_TYPESET=1`. It paints the typesetter raster of the glyph runs, on Books-white `#FFFFFF` with ink `#1c1915`, and it uses the crate's caret, hit test, and selection rects. A window reflow recomposes to the page slot and keeps the stored sentence. The 160 ms slide, a blocked-end nudge, sentence progress, contents, in-book links, annotations, bookmarks, in-book find, and Bold Word Starts run on that view. The stored sentence stays the WKWebView body offset, counted in UTF-16, and the glyph-run page translates it. An empty fragment target resolves to the following text. A chapter change refreshes the find marks. A missing face, or a chapter the crate cannot open, stays on WKWebView. The default page is still WKWebView. Phase 1 was not re-measured on this change: the reader comparison needs the WKWebView census on the same build, fonts, and width. Finger-following trackpad paging stays on the WKWebView page. PDF via pdfium-render is unchanged.
- 2026-11-27. The glyph-run page behind `SPIKE_TYPESET=1` follows the finger the way the WKWebView page does: the page moves with the finger, a lift past 48 points glides the rest of the way over 160 ms, a shorter lift glides back, and a lift that asks to leave the end while the page is still at rest plays the blocked ease. The footer and the stored sentence change when a commit glide lands. A key slide does not take a queued finger. WKWebView and PDF keep their own wheel paths. A footnote target is an `id` or a `name`. An empty target still resolves to the following text. A missing in-book fragment does not move the stored place. A note's start and end are body Unicode scalars, the same numbers `scalar_start` and `measureScalars` already use. A note that starts in whitespace the typesetter drops begins at the next kept character. The selection anchor stays a UTF-16 body offset. The glyph-run page translates the note range when it paints, and a new note on that page is written in body scalars. Phase 1 was run again on Linux with release `typeset-gate`, strict Knuth-Plass, fixture faces EB Garamond and Noto Serif CJK SC, five warm repeats, font expansion and letter-spacing off. Pride chapter 1 at 343.47 CSS px and 22px scored crate p95 2.2234 and max 2.6689, 638 gaps, kinsoku 0, overflow 0, warm median 11.398 ms. At 383.78 CSS px the crate scored p95 2.0957 and max 3.3466, 600 gaps, kinsoku 0, overflow 0, warm median 9.010 ms. 朝花夕拾 范愛農 at 372.06 CSS px and 20px had no scored Latin gaps, kinsoku 0, overflow 0, warm median 9.865 ms. The WKWebView all-lines census was not run, and the reader faces are Iowan Old Style and Songti SC. The Pride rows fail the gate because that reader p95 is missing. The default page stays WKWebView. The same comparison on this tree is the `macos` job in `.github/workflows/ci.yml`, on a GitHub-hosted macOS runner, Iowan Old Style and Songti SC, the widths above. `docs/design/typeset-gate/ci/census.json` is that record. It is not a Phase 1 pass unless `phase1_pass` is true. The 2026-11-10 Iowan numbers stay a historical baseline.
- 2026-11-27. Official macOS CI run 45991366032, on commit 99a1e72, measured this tree at the documented widths. The runner display was raised to 1600×1200 so the paperback page could host them. Iowan Old Style and Songti SC resolved, and “acknowledged” at 22px measured 138.40px. Pride chapter 1 at column 343.47: crate all-lines p95 1.9780 and max 3.9429, reader 3.4286 and 5.4286, warm median 14.849 ms. At column 383.78: crate 1.7174 and 2.1754, reader 3.1429 and 4.5714, warm median 11.777 ms. 朝花夕拾 范愛農 at column 372.06 and 20px had no scored Latin gaps and a warm median of 11.063 ms. Kinsoku was 0, overflow was 0, and font expansion and letter-spacing were off. One warm sample at column 343.47 took 66.730 ms on a runner whose load was 32.59. The gate uses the warm median, which is under 50 ms. `phase1_pass` is true. The record is `docs/design/typeset-gate/ci/census.json`. EPUB opens on the glyph-run page. `SPIKE_TYPESET=1` is that same request. `SPIKE_TYPESET=0`, a missing face, or a chapter the crate cannot open stays on WKWebView. The finger slide, footnotes, and notes on that page are the interactions already covered by the shell tests. This census did not click through a Mac window.
- 2026-12-02. Morris approved an absolute ceiling of 2.0 on all-lines word-gap p95. Equal to 2.0 passes. A crate p95 above 2.0 fails even when the crate is still tighter than the reader. The crate must also stay no worse than the reader's all-lines p95 on the same build, fonts, and width. Zero kinsoku violations, zero overflow, at most 50 ms per chapter, and a run with `--font-expand` or `--letter-space` still fail. A chapter with no scored gaps still skips the p95 compare. The worst-line max is not capped. The recorded Pride chapter 1 crate p95 values from run 45991366032 are 1.978 at column 343.47 and 1.7174 at column 383.78. Those values already sit under 2.0. That census was not run as a 2.0-bar check. The recorded Pride numbers stay a baseline, not the bar. The constant is `WORD_GAP_P95_CEILING` in `crates/superreader-typeset/src/gate.rs`.

## PDF reading

PDF reading is paged like EPUB. There is no continuous scroll.

A PDF is never reflowed. Keep the original page aspect ratio and layout. Scale each page uniformly so the whole page fits inside the white reading card, and recompute on window resize.

Reuse EPUB's page-turn interaction: keyboard, trackpad swipe, clicking the left and right edges, the same 160ms slide, and the footer page number.

Two-page spreads are out of scope for now. Revisit them later, depending on window width.

Rendering stays on pdfium through pdfium-render. No AGPL. Pre-render or cache adjacent pages so turns stay smooth. Selection, highlights, and annotation anchors must keep working per page.

The spike's pdfium path still renders as a continuous scroll, so it conflicts with this section. Before changing it, the implementing pull request must attach prototype screenshots for Morris's approval: fit-page in the card at two window sizes, and one mid-turn frame.

## Measurable bars

`docs/spike/report.md` is the source of the measured numbers. A cache-miss page raster has to stay at or under 16.7 ms, which is one frame at 60 Hz. Open to the first page has to stay under 100 ms. On the GPT-3 PDF at Retina 1x, five release runs gave pdfium an open-to-first median of 52 ms and a later-page median of 9.8 ms, and hayro 9.5 ms and 17.3 ms. A highlight drawn from its anchor still has to line up after a zoom re-render.
