# Tasks

## 1. Workstream A · Annotations

- [x] 1.1 Order notes by reading position and keep unresolved notes visible with their passage. Test re-parse, deleted anchors and spine order.
- [x] 1.2 Make Cmd+Z undo a whole edit transactionally. Test create, edit, delete, reply, repeated undo and failure rollback.
- [x] 1.3 Export annotated PDF as an incremental update. Test exact prefix preservation, rotated pages, offset `MediaBox`/`CropBox`, xref table and stream, and a PDFium round trip.
- [x] 1.4 Export Markdown in reading order with unresolved marking, passages, bodies and replies.

## 2. Workstream B · PDF interaction

- [x] 2.1 Add link targets, hover preview and the jump-back stack. Test same-page suppression, auto-dismiss on scroll back and the stack bound.
- [x] 2.2 Add region annotations with idempotent migration. Test zoom and DPI round trips and legacy databases.
- [x] 2.3 Add the SHA-256 image asset store and Cmd+V paste. Test dedup, each cap, forged magic bytes, traversal and garbage collection.

## 3. Release gate

- [ ] 3.1 Run `just fmt-check`, `just lint`, `just deny`, `just test` and `just test-governance` on the integrated branch.
- [ ] 3.2 Verify on macOS with `just verify`: annotate, undo, export, link preview, region and paste. Record `Operated runtime:` in the PR.
