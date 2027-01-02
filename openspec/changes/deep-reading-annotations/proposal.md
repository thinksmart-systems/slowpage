# Read deeply with durable, portable annotations

## Why

Readers need to correct a highlight without losing its discussion and revisit a passage without losing their place. A filtered list can currently lead to a whole-book export. Exported notes need a route back to the source and a way to refresh them after the reader has added their own writing.

## What Changes

Two workstreams, each independently shippable:

| Workstream | Reader outcome |
| --- | --- |
| A · Annotations | Correct a highlight without losing replies. Keep unresolved notes visible in reading order and undo entire edits. Revisit and export matches to annotated PDF or Markdown, copy source links and refresh Markdown safely. |
| B · Links and figures | Preview [EPUB footnotes](specs/epub-footnote-preview/spec.md) and [PDF links](specs/pdf-link-navigation/spec.md), then return to the original passage. Annotate figures and formulas and paste images into notes and reflections with Cmd+V. |

Local reading, annotating and exporting work without an account, network access or Alan. No new dependency enters `Cargo.lock` beyond `sha2`, already locked.

## Out of scope

Background sync, importing edits from Markdown, offline layout analysis, navigation tree, trash and cover progress (`organize-library-and-review-reading`), and Alan grounding contracts (`docs/design/alan-integration.md`).
