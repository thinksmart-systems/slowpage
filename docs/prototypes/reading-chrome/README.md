# Reading chrome, three looks

Throwaway. Morris picks. Nothing here is the product default.

Open `index.html`. A, B, and C switch the look. 1, 2, and 3 switch the window. H fades the shared chrome.

The list glyph is the shipped IconMCP `generic` / `list`. These pages leave it in place. The AppKit toolbar stays off. Light Aqua only. The page and the card are `#ffffff`.

The traffic lights are a stand-in. Three 12px discs sit at left 12, top 12, with an 8px gap. The list is 26px after that stand-in, the shipped gap after the zoom button. This page does not measure an AppKit frame.

The sample is a short 范愛農 excerpt, so the chrome can be compared. It is not the admitted EPUB.

## Recommendation

A. The pill sits in the empty 8px under the footer strings and fades with the title. All four leftover glyphs are on the row at 1440 and at 1100.

C is the pick if search and bookmark are enough. B keeps all four, and the footer line stays a scrubber after the title has faded.

## A

Bookmark and note follow the list. Search and add-bookmark sit in front of the immersive button. The scrubber is a 36×4 pill, radius 2, `#C7C7CC`, in the footer band’s empty last 8px. It fades with the title.

Below 818 the right pair moves left of the covering margin. A glyph that would meet the title is left off. At 578 that glyph is add-bookmark.

The tradeoff is a Books-style pair on each side, with the pill clear of the footer strings, and one glyph left off at the library minimum.

![A at 1440×900](a-1440.png)

![A at 1100×760](a-1100.png)

![A at 578×528](a-578.png)

![A with the pointer away, 1440×900](a-1440-rest.png)

## B

The four leftover glyphs sit in one cluster before the immersive button. The scrubber is a 2px track between the footer strings, with 12px gaps, and an 8px thumb. The track stays with the footer.

Below 818 the cluster moves left. At 578 the note is left off.

The tradeoff is one cluster for every leftover glyph, with the footer line remaining a scrubber at rest.

![B at 1440×900](b-1440.png)

![B at 1100×760](b-1100.png)

![B at 578×528](b-578.png)

![B with the pointer away, 1440×900](b-1440-rest.png)

## C

Search and bookmark only. Add-bookmark and notes stay off this row. The scrubber is a 2px track on the text measure, 10px above the page bottom, with a 12×4 thumb. It stays with the footer. At 578 both glyphs fit.

The tradeoff is a short row that still fits at 578, with two of the PR 8 glyphs absent.

![C at 1440×900](c-1440.png)

![C at 1100×760](c-1100.png)

![C at 578×528](c-578.png)

![C with the pointer away, 1440×900](c-1440-rest.png)

## Tokens

Shared with the approved shell.

| Piece | Size | Weight | Color |
| --- | --- | --- | --- |
| Window field | | | `#EEEEF0` to `#E9E9EC` |
| Card and page | inset 6, radius 12 | | `#ffffff` |
| Card shadow | 0.5px ring, then 1px and 6px 20px | | `rgba(0,0,0,.07)`, `.04`, `.045` |
| Book title | 13px, box top 18, height 18 | 400 | `#5C544A`, Songti SC for CJK |
| Footer | 11px, band 64, row `calc(100% - 8px)` | 400, tabular | `rgba(60,60,67,0.72)` |
| Book glyphs | 18px in a 28×28 hit, top 10 | stroke 1.25, radius 2 | `#1D1D1F` outline |
| Immersive glyph | 16px, same hit | same stroke | same |
| Margin | 240, a column at width 818 and above | | field gradient |
| Note card | 208 wide, radius 12, left 16 | 13px, name 600, body 400 | `#ffffff`, 0.5px ring |

Extra glyphs are 6px apart. The gap after the list is 8px. The panel toggle is 16px from the right, top 10, and it does not fade. The immersive button is 6px to its left. New hits center on y 24, with the lights. The title keeps the shipped box, so its center is y 27.

| Scrubber | Size | Color | Fade |
| --- | --- | --- | --- |
| A pill | 36×4, radius 2, top at page height minus 6 | `#C7C7CC` | with the title |
| B track | height 2, thumb an 8px circle | track `rgba(60,60,67,0.28)`, thumb `#6E6E73` | stays |
| C measure | height 2, thumb 12×4 radius 2, 10px above the page bottom | same track and thumb | stays |

Solid fill is only for a selected bookmark. The screenshots stay outline.

## Proposed interaction

A pointer drag on the scrubber moves the page. ArrowLeft and ArrowRight, while the scrubber is focused, step one page. That behavior is a proposal on this throwaway page.

## Narrow window

At 578 the margin covers from x 338. The fitted page is about 336×516 and continues under that cover. The right footer string sits under it. That is the approved covering form. A glyph that would meet the title is left off, so the row is not clipped.

Headless Chrome checked each look at 1440×900, 1100×760, and 578×528. Hit centers stay within 0.5px of y 24. The title box center stays within 0.5px of y 27. The scrubber does not meet the footer strings or the prose. The sample text is fully inside the page.

## 朝花夕拾 columns

The narrow-window two-column bug was not demonstrated.

Glyph-run `compose_box` on current main, font size 20, for the paperback trim fitted into the 578 card (page 336×516), the full 566×516 card, paperback 534×819, and a 900×700 card. The CJK face is Droid Sans Fallback, standing in for Songti SC. Every case has `two_columns` false and no line gap over 40px. On the narrow page the worst interior gap is 16.25px, from fallback spacing around Latin. Glyphs run about 10px past the content box and stay inside the 336px page. The picture is page 0 of that case.

![Narrow fitted page, one column, Droid Sans Fallback](narrow-fitted-page.png)

The numbers are in `column-measure.json`.

A headless Chrome recreation of the current WKWebView column CSS, with `column-width` set to the viewport and overflow hidden, at 578×528 showed one visible column. 110 characters are visible, the worst visible gap is 5.22px, and `visibleTwoColumns` is false. 317 characters sit in later columns past the viewport edge. Those columns are the hidden next page, and overflow clips them. macOS WebKit was not run. This page does not change that path.

`css-column-probe.json` holds that count.

## What this does not change

`spikes/shell`, `chrome.rs`, `ease.rs`, and `spikes/library` are untouched. NSH stays 0.6.1.
