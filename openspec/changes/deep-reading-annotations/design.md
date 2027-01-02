# Design

## Ownership and isolation

Domain logic stays in `spike-pdf`, `spike-library` and `slowpage-typeset` without NSH or AppKit dependencies. `apps/macos` wires the reader interactions.

| Concern | Location |
| --- | --- |
| Note order, unresolved state, transactional undo | `crates/library/src/margin/` and `apps/macos/src/form/` |
| Annotated PDF and Markdown export | `crates/pdf/src/export.rs`, entry helpers in `apps/macos/src/form/notebook.rs` |
| PDF link targets, hover preview, jump-back stack | `crates/pdf/src/links.rs`, wired in `apps/macos/src/visit/` and `apps/macos/src/stage/pdf_view.rs` |
| EPUB note markers and excerpt boundaries | `crates/slowpage-typeset/src/parse.rs` and `crates/slowpage-typeset/src/interact.rs` |
| Region anchors | `crates/library/src/margin/region.rs`, additive `region_json` column in `notes` |
| Image asset store | `crates/library/src/margin/assets.rs` |

## Decisions

- **Order and unresolved fallback.** Notes sort by document position (spine, then page, then offset). A note whose anchor cannot be re-resolved is kept with its stored passage, flagged `unresolved`, and never deleted or re-anchored silently.
- **Transactional undo.** One user action (create, edit, delete, reply) is one transaction; Cmd+Z reverts it atomically in SQLite and the view. A failed undo leaves state unchanged.
- **Range edits.** Preview endpoint changes in memory. On confirmation update the anchor, passage, geometry and reading order together on the existing note.
- **Review and export.** Resolve the complete query into ordered annotation IDs grouped by edition. Page the list for display only. Use the same set for counts, navigation and filtered export. Reconfirm scope if membership changes before writing.
- **Source links.** Pair the [verified edition](../organize-library-and-review-reading/specs/reading-history/spec.md) with a stable annotation ID that survives migration and edits. Resolve the current anchor locally under the [edition and inspection rules](../add-local-first-reading-resume/specs/reading-resume-sync/spec.md). Keep paths, page numbers, quoted text and database row keys out of the URL.
- **Manual Markdown updates.** Identify generated blocks by annotation ID and retain the last written fingerprint per export and block. Preserve edited blocks and remember deletions. If ownership is ambiguous or the file changes during an update, leave it intact and offer a new file. Replace atomically after validation.
- **Lossless PDF export.** Incremental update: the original bytes stay an exact prefix; annotation objects, `/AP` appearance streams, an updated `/Annots` and a new xref (table or `/XRef` stream) are appended. Highlights are `/Highlight`; underlines are 1.5 pt bottom highlight bars because PDFKit renders `/Ink` with a white fill. Body and `@alan` replies go to `/Contents` as UTF-16BE. `/Rotate` and non-zero `MediaBox`/`CropBox` are honored. Export writes a temp file and renames; it refuses to overwrite its source.
- **Markdown export.** Reading order, passage, body and replies; unresolved notes are marked `[定位已失效]`.
- **PDF jump-back stack.** Bounded. Pushing is suppressed when the destination is on a visible page, and the entry dismisses itself once the reader scrolls back to the origin. Hover preview waits 250 ms.
- **EPUB footnotes.** Prefer declared note references. For ambiguous inline markers check the surrounding links and target structure. Extract the referenced note up to its boundary, excluding navigation back to the text. Preserve the existing source offsets.
- **Regions.** `RegionKind` (`Figure`, `Formula`, `Table`, `Other`) with a normalized `[f32; 4]` anchor, projected to viewport, pixel and PDF user space so zoom and DPI changes round-trip. The column is added with an idempotent migration.
- **Assets.** Content-addressed `<support>/assets/<sha256>.<ext>`, deduplicated, atomic writes. Caps: 10 MiB, 8192 px per side, 16,777,216 total pixels. PNG, JPEG and WebP are validated by magic bytes. Notes reference `![](assets/<sha256>.<ext>)`; path traversal is rejected; assets are garbage-collected by reference count.
