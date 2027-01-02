# Tasks

## 1. Workstream A · Annotations

- [x] 1.1 Order notes by reading position and keep unresolved notes visible with their passage. Test re-parse, deleted anchors and spine order.
- [x] 1.2 Make Cmd+Z undo a whole edit transactionally. Test create, edit, delete, reply, repeated undo and failure rollback.
- [x] 1.3 Export annotated PDF as an incremental update. Test exact prefix preservation, rotated pages, offset `MediaBox`/`CropBox`, xref table and stream, and a PDFium round trip.
- [x] 1.4 Export Markdown in reading order with unresolved marking, passages, bodies and replies.
- [ ] 1.5 Support range correction on EPUB and PDF text. Test cancel, invalid endpoints, one-step undo, retained replies and delayed previews after reflow and deletion.
- [ ] 1.6 Share the complete filtered set across counts, review and export. Test pagination, mixed editions, changed membership, skipped PDF annotations and return navigation.
- [ ] 1.7 Add local source links to copied citations and Markdown. Test migration, corrected ranges, unavailable sources, same-title editions and preview without changing resume.
- [ ] 1.8 Support manual Markdown updates. Test moved, edited, deleted and duplicate blocks, repeated updates, concurrent edits and interrupted writes.

## 2. Workstream B · Links and figures

- [x] 2.1 Add link targets, hover preview and the jump-back stack. Test same-page suppression, auto-dismiss on scroll back and the stack bound.
- [x] 2.2 Add region annotations with idempotent migration. Test zoom and DPI round trips and legacy databases.
- [x] 2.3 Add the SHA-256 image asset store and Cmd+V paste. Test dedup, each cap, forged magic bytes, traversal and garbage collection.
- [ ] 2.4 Extend EPUB footnote recognition and multi-paragraph excerpts. Test CJK markers, explicit references, adjacent notes, numeric navigation, missing targets and unchanged source anchors.

## 3. Release gate

- [ ] 3.1 Run `just fmt-check`, `just lint`, `just deny`, `just test` and `just test-governance` on the integrated branch.
- [ ] 3.2 Verify on macOS with `just verify`: annotate, undo, export, link preview, region and paste. Record `Operated runtime:` in the PR.
- [ ] 3.3 Include EPUB note previews, range correction, filtered review and export, following a copied citation and refreshing an edited Markdown file in the same verification run.
