# Shell

Use [the approved native window](../../../../docs/design/shell/spec.md) and the three Window-04 references linked there. Only the reader has a contents sidebar. Run UI checks through `just verify` with isolated data. Unrun checks stay pending.

## Home

- Launch with no books. Confirm that the mark and wordmark stay centered above the black circular arrow. Hover the label and the arrow separately. Both reveal a single glass track. One click slides the arrow to the right and opens one picker. Check dismissal, keyboard focus and reduced motion.
- Apple Books import stays at the upper right. Denied access should offer a localized recovery action without moving the brand. Switch to Library and check the same top-right position. Confirm **打开系统设置** opens **文件与文件夹** without changing settings. Make the isolated fixture readable and return to Slowpage. Check that the notice clears and books appear without another press. Repeat after closing the notice and confirm there is no automatic retry.

## Library

- `shell-sidebar` checks that no Library sidebar appears on first visit or after import. `shell-sidebar-toggle` checks dismissal of **更多** with Escape. These names preserve reporting history.
- Check that **更多** opens notes, settings, source controls and optional chat. Choosing a filter closes the menu and keeps the filter. Hover a source and an index row. The number and arrow stay aligned with the rules, with space on both ends of the highlight. At minimum width, expand search in the toolbar, clear a query and close search with Escape. Switch among original covers, jackets and the text index without losing order or duplicating books.
- `shell-form-fixture` checks a seeded conversation and twelve books in order. The white Library fills its available width. Chat occupies 320 points when requested and space permits.
- `shell-form-parity` compares the Library with `docs/design/shell/window-04-library.png`. Inspect the side-by-side image and all overlays. Maximum mean deltas are 12% for toolbar and header, 28% for the gutter, 42% for covers and 18% for captions.
- `shell-fonts`, `shell-shelf-geometry` and `shell-shelf-scroll` cover typography, the raised count, adaptive cover widths, equal 30-point gaps, captions, and access to the last title.
- `shell-clip` checks 578 × 528, 1440 × 900 and full screen. Inspect the toolbar, traffic lights, titles, text truncation, coverless plates, composer, AX bounds, wheel scrolling and full-screen transitions. Check top alignment of the heading and count, and baseline alignment of the chat title and subtitle.

## Reading

Opening a book keeps the reading toolbar, contents controls and annotation margin independent of the Library. Verify return and immersive reading.

- `shell-reading-margin` is S3, and it has no pixel bar yet. Which margin facts are approved is the annotation margin section of `docs/design/shell/spec.md`. Do not invent an unset item in the check.
- `shell-immersive-no-gray` is S4. Immersive reading shows no gray field. The card meets the window edges.
