# Design

## Ownership and isolation

All logic is headless (`spike-pdf`, `spike-library`) with zero `nsh-*` or AppKit dependency. `apps/macos` only wires entry points.

| Concern | Location |
| --- | --- |
| Note order, unresolved state, transactional undo | `spikes/library/src/margin/` and `apps/macos/src/form/` |
| Annotated PDF and Markdown export | `spikes/pdf/src/export.rs`, entry helpers in `apps/macos/src/form/notebook.rs` |
| Link targets, hover preview, jump-back stack | `spikes/pdf/src/links.rs`, wired in `apps/macos/src/visit/` and `stage/pdf_view.rs` |
| Region anchors | `spikes/library/src/margin/region.rs`, additive `region_json` column in `notes` |
| Image asset store | `spikes/library/src/margin/assets.rs` |

## Decisions

- **Order and unresolved fallback.** Notes sort by document position (spine, then page, then offset). A note whose anchor cannot be re-resolved is kept with its stored passage, flagged `unresolved`, and never deleted or re-anchored silently.
- **Transactional undo.** One user action (create, edit, delete, reply) is one transaction; Cmd+Z reverts it atomically in SQLite and the view. A failed undo leaves state unchanged.
- **Lossless PDF export.** Incremental update: the original bytes stay an exact prefix; annotation objects, `/AP` appearance streams, an updated `/Annots` and a new xref (table or `/XRef` stream) are appended. Highlights are `/Highlight`; underlines are 1.5 pt bottom highlight bars because PDFKit renders `/Ink` with a white fill. Body and `@alan` replies go to `/Contents` as UTF-16BE. `/Rotate` and non-zero `MediaBox`/`CropBox` are honored. Export writes a temp file and renames; it refuses to overwrite its source.
- **Markdown export.** Reading order, passage, body and replies; unresolved notes are marked `[定位已失效]`.
- **Jump-back stack.** Bounded. Pushing is suppressed when the destination is on a visible page, and the entry dismisses itself once the reader scrolls back to the origin. Hover preview waits 250 ms.
- **Regions.** `RegionKind` (`Figure`, `Formula`, `Table`, `Other`) with a normalized `[f32; 4]` anchor, projected to viewport, pixel and PDF user space so zoom and DPI changes round-trip. The column is added with an idempotent migration.
- **Assets.** Content-addressed `<support>/assets/<sha256>.<ext>`, deduplicated, atomic writes. Caps: 10 MiB, 8192 px per side, 16,777,216 total pixels. PNG, JPEG and WebP are validated by magic bytes. Notes reference `![](assets/<sha256>.<ext>)`; path traversal is rejected; assets are garbage-collected by reference count.
