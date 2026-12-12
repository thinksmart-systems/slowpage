# Slowpage identity and website

The website borrows the grid, lowercase masthead and color of the [Mac shell](shell/spec.md).
The reader has its own quieter rules. See [reading interactions](reading-interactions.md)
and [shell tokens](shell-tokens.md).

## Mark

Three staggered pages share a diagonal cut. The spaces between them keep the
silhouette legible at 16 pixels. Use the single-color path in
[mark.svg](../../assets/icon/mark.svg) for the toolbar and masthead. Set the wordmark
in lowercase Helvetica Neue with tight spacing. Use ink on orange in the closing imprint.

Run `node scripts/brand-icons.mjs` on macOS after changing the path. It produces the
inset Mac artwork in `assets/icon` and the favicon, touch icon and square artwork in
`website/public`. The bundle still uses the regular iconset and ICNS pipeline.
Inspect the result at Dock and favicon sizes. Keep the touch icon square for system masking.

## Editorial grid

White paper, near-black text, #ff4d00 for the mark, punctuation, section numbers
and closing field. Interactive orange text uses the darker #ba3900. Set type and
rules against the same outer margins. Keep the wordmark, main links and language
controls on one line where possible. On small screens, put the index on a second line.

The opening image is a set of three illustrated paperback mockups. The five
library jackets use the Mac edition motifs. Neither surface represents an imported
publisher cover or a photograph of a particular edition. Selecting a jacket opens
the corresponding book, retaining the reader's last sample page for each title.
Source text in `website/src/books.ts` comes from the Chinese Project Gutenberg
edition of 朝花夕拾, Standard Ebooks' Pride and Prejudice, and Project Gutenberg's
Walden, Emma and The Great Gatsby. The example notes are editorial copy.

## One reading window

The two entry points share a single text selection, current book and page.
`#typography` starts in immersive reading. `#marginalia` opens a note in place.
Use [quiet.rs](../../apps/macos/src/form/quiet.rs) and
[form.rs](../../apps/macos/src/form.rs) as the interaction references.

- A resting page shows text, a faint counter and small ochre markers. The top
  edge reveals window controls, contents and return. The sides reveal individual
  page turns and the bottom reveals the remaining sample count.
- A 3 × 15 marker opens a 226 px preview without moving the text. Keep at least
  24 px between hit targets. Measure the selected words again after reflow.
- Select text and use the lower-right action to write a note. All notes and the
  editor use the 240 px margin. Below 818 px of window width, it overlays the page.
  Return saves outside IME composition. Escape dismisses the controls.
- Browser samples use two consecutive extracts per book. They demonstrate the
  interaction with real selectable text. Browser font metrics and page breaks can
  differ from native typesetting. The separate comparison uses the shared line breaker.
  Drafts, annotations and reading positions expire on reload. The demo makes no Alan calls.
- Test by adding two notes to one line, changing size, switching pages and books,
  then returning. Check the popover against the original selection and test all
  links after a direct fragment load. Check touch widths and reduced motion too.

## Delivery

[Website instructions](../../website/README.md) cover rendering, language negotiation,
release downloads, analytics and Cloudflare. Update both 1200 × 630 share cards
when changing the opening. Keep sample data and annotation bodies out of analytics.
The website previews work in development. Published downloads can differ.
