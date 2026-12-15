# Window measures

Use [Window-04](shell/spec.md) and the current brand master. The implementation reads `apps/macos/src/tokens.rs`. The 6 point card inset and 220 point side column belong to Page and panel only.

## Window

| CSS | Value | Rust |
| --- | --- | --- |
| `html, body` width / height | 1440px, 900px | `WINDOW_W`, `WINDOW_H` |
| `body` font-family | system stack, SF Pro and PingFang SC | `FONT_STACK` |
| `body` font-size, color, tracking | 13px, `#1d1d1f`, -0.005em | `BODY_SIZE`, `INK`, `BODY_TRACK_EM` |
| `.win` background | `#EEEEF0` to `#E9E9EC` | `FIELD_TOP`, `FIELD_BOTTOM` |
| `.side` width | 220px | `SIDEBAR_W` |
| `.agent` width | 320px | `CHAT_W` |
| `.card` top / bottom | 6px | `INSET` |
| `.card` radius | 12px | `CARD_RADIUS` |
| `.card` fill | `#fff` | `CARD` |
| `.card` shadow | 0.5px ring, 1px/2px, 6px/20px | `card_shadows` |

## Reading sidebar

| CSS | Value | Rust |
| --- | --- | --- |
| `.side` padding | 52px 10px 12px | `SIDE_PAD_TOP` (stylesheet only), `SIDE_PAD_X`, `SIDE_PAD_BOTTOM` is `WINDOW_CORNER` (18) |
| `.side-top` height | 52px in the stylesheet | `TOP_ROW_H` is `CHROME_H`, 48 |
| `.tb` | 28px, radius 7px | `TOGGLE_SIZE`, `TOGGLE_RADIUS` |
| sidebar glyph | 18px, IconMCP `sidebar-left` | `SIDEBAR_ICON` |
| `.sfield` | height 28, radius 8, pad 8, gap 6, 12.5px, `#8E8E93` | `SEARCH_H`, `SEARCH_RADIUS`, `SEARCH_PAD_X`, `SEARCH_GAP`, `SEARCH_SIZE`, `QUIET` |
| `.sfield` fill | `rgba(0,0,0,.05)` | `SEARCH_ALPHA` |
| `.slabel` | 11px / 600, tracking 0.04em, margin 18 0 4 | `LABEL_SIZE`, `LABEL_WEIGHT`, `LABEL_TRACK_EM`, `LABEL_MT`, `LABEL_MB` |
| `.row` | height 31, radius 7, pad 8/10, gap 8, 13px | `ROW_H`, `ROW_RADIUS`, `ROW_PAD_L`, `ROW_PAD_R`, `ROW_GAP`, `BODY_SIZE` |
| `.row.on` | `rgba(0,0,0,.07)`, label 600 | `ROW_ON_ALPHA`, `ROW_WEIGHT_ON` |
| `.row .rn` | 12px `#8E8E93` | `COUNT_ROW_SIZE`, `QUIET` |
| `.row.add` | `#8E8E93`, plus 14px | `QUIET`, `ADD_ICON` |
| `.dot` | 9px | `DOT` |
| `.srcic` | 16px, radius 4 | `SOURCE_BADGE`, `SOURCE_BADGE_RADIUS` |
| Apple Books badge | `#FFA53D` to `#F27A1A` | `APPLE_FROM`, `APPLE_TO` |
| calibre badge | `#6B5A4A` to `#4A3C30` | `CALIBRE_FROM`, `CALIBRE_TO` |
| `.side-foot` | height 31, gap 8, 13px `#6E6E73` | `FOOT_H`, `FOOT_GAP`, `BODY_SIZE`, `ICON` |
| settings glyph | IconMCP `sliders` | row icon `sliders` |

## Library

The minimum window is 578 × 528 points. The toolbar is 48 points high. The traffic-light center, brand, destination switcher and tools share one axis. Use measured traffic-light clearance. The book title and count align at the top. Search opens on demand in a separate input so typing preserves IME composition.

Content margins are 6% of available width, rounded to a point with a 40 point minimum. The heading starts 56 points below the toolbar, uses 52 point semibold type and a 15 point monospaced count. The heading row is 88 points tall. Below 720 points wide the title uses 34 points. Below 640 points tall the top gap contracts to 24 and the shelf gap to 20.

The first cover starts 48 points below the rule. Five 2:3 covers share the standard desktop row with 30 point gaps. The grid adapts at compact and extra wide sizes. `spikes/library/src/shelf_grid.rs` drives rendering, hit testing, opening transitions and layout measurements. The index uses 92 point rows beginning at the rule.

## Alignment grid

The title, rule, first cover and index number share the leading gutter. The rule and final column share the trailing gutter. Center the switcher in the window where it fits. At narrower widths, hide the wordmark first and keep navigation clear of the system buttons. Chat takes 320 points on request from 678 points wide. Its composer stays inside the window corners.

## Chat

| CSS | Value | Rust |
| --- | --- | --- |
| `.ag-head` | height 48, gap 6, pad from `.agent` 16 | `CHAT_HEAD_H` is `CHROME_H` (48), `CHAT_HEAD_GAP`, `CHAT_PAD_X` |
| Alan mark | Orange three-page mark, 18 points | `AVATAR` |
| `.ag-name` / `.ag-sub` | 16px / 600 and 11.5px / 400, gap 6 | `ALAN_SIZE`, `NAME_WEIGHT`, `SUB_SIZE`, `NAME_GAP` |
| header icons | compose `edit`, panel `sidebar-right`, 18px | `PANEL_ICON` |
| `.conv` | gap 14, padding-top 12 | `CONV_GAP`, `CONV_PT` |
| `.ctx-line` | 11px `#A1A1A6` | `TIME_RULE_SIZE`, `FAINT` |
| `.msg-u` | radius 14, pad 8 12, max 250, white | `BUBBLE_RADIUS`, `BUBBLE_PY`, `BUBBLE_PX`, `BUBBLE_MAX`, `CARD` |
| bubble shadow | 0.5px ring, 1px/2px | `bubble_shadows` |
| `.msg-a` | 13px `#1d1d1f` | `MSG_SIZE`, `INK` |
| `.chip` | 12px, pad 4 10, radius 999 | `CHIP_SIZE`, `CHIP_PY`, `CHIP_PX`, `CHIP_RADIUS` |
| `.composer` | stylesheet inset 12, radius 14, pad 12 10 8 14 | `COMPOSER_INSET` is `WINDOW_CORNER` (18), `COMPOSER_RADIUS`, `COMPOSER_PAD` (12) on every side |
| composer shadow | 0.5px ring, 2px/10px | `composer_shadows` |
| `.ph` | 13px `#A1A1A6` | `BODY_SIZE`, `FAINT` |
| `.cmp-row` | margin-top 20, gap 6 | `COMPOSER_ROW_MT`, `COMPOSER_ROW_GAP` |
| `.scope` | stylesheet height 22, radius 6, `#F2F2F4`, 11.5px | `SCOPE_H` is `COMPOSER_CONTROL` (26), `SCOPE_RADIUS`, `SCOPE_BG`, `SUB_SIZE`. The chip hugs its text. |
| `.send` | 26px, `#D8D8DD` | `SEND` is `COMPOSER_CONTROL`, `SEND_BG` |
| paperclip / send glyph | 16px, 14px | `ATTACH_ICON`, `SEND_ICON` |

With no stored chat lines the panel shows **阅读助手尚未连接**. The placeholder **问问 Alan…** stays on the composer. The fixture writes two exchanges when `SUPERREADER_FORM_FIXTURE=1`.

The composer is one card. Its outer gap is `COMPOSER_INSET` on the left, the right, and the bottom, and that gap is the window corner, so the radius is fully inside the window. Its inner pad is `COMPOSER_PAD` on every side. The placeholder and the paperclip share that left edge. The paperclip is the 16-point glyph in a control of height `COMPOSER_CONTROL`, not the 28-point sidebar toggle. The book chip is the same height as the send button and as wide as its icon, its text, and `SCOPE_PX`. The free space in the row sits between the chip and the send button. The chip does not grow.

## Icons

IconMCP only. Outline, stroke 1.25, radius 2. Solid is the selected row. `assets/icons/manifest.toml` lists them. `scripts/icons-fetch.sh` (the `just icons-fetch` recipe) writes the SVGs.

| Mockup glyph | IconMCP name | File |
| --- | --- | --- |
| sidebar toggle | `sidebar-left` | `sidebar-left.svg` |
| search | `search` | `search.svg` |
| 全部书籍 | `library` | `library.svg`, `library-solid.svg` |
| 正在读 | `book-open` | `book-open.svg`, `book-open-solid.svg` |
| 想读 | `bookmark` | `bookmark.svg`, `bookmark-solid.svg` |
| 已读完 | `check` | `check.svg`, `check-solid.svg` |
| PDF | `file` | `file.svg`, `file-solid.svg` |
| 高亮与笔记 | `note` | `note.svg`, `note-solid.svg` |
| Apple Books badge | `book-open` | `book-open.svg` |
| calibre badge | `library` | `library.svg` |
| folder source | `folder` | `folder.svg`, `folder-solid.svg` |
| 添加来源 | `plus` | `plus.svg` |
| 设置 | `sliders` | `sliders.svg`, `sliders-solid.svg` |
| 最近阅读 | `sort-desc` | `sort-desc.svg` |
| chevron | `chevron-down` | `chevron-down.svg` |
| grid | `grid` | `grid.svg` |
| list | `list` | `list.svg` |
| new chat | `edit` | `edit.svg` |
| panel | `sidebar-right` | `sidebar-right.svg` |
| attach | `paperclip` | `paperclip.svg` |
| scope chip | `book-open` | `book-open.svg` |
| send | `arrow-up` | `arrow-up.svg` |

The reading toolbar still uses `list` for the contents control. The sidebar toggle does not.
