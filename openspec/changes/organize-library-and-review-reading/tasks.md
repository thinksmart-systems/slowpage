# Tasks

## 1. P0 · Trust reading state and retain history

- [ ] 1.1 Introduce work, edition and source identity. Test reimport, verified moves, cloud resolution, duplicate titles and distinct editions.
- [ ] 1.2 Migrate resume records, explicit finishes and annotation links. Test interruption, retry, rollback and unknown legacy dates with fixtures.
- [ ] 1.3 Share lifecycle transitions across reader, 续读, shelf, 下一本 and Alan. Replace last-page inference and test inspection, pause, undo, unread and reread.
- [ ] 1.4 Implement persistent 想读 and single or bulk status actions. Verify counts and that cloud-only changes never fetch content.
- [ ] 1.5 Record local cycles, reference visits and checkpointed sessions. Calibrate the idle cutoff and test focus, sleep, clock changes, overlapping windows and crash recovery with a controlled clock.
- [ ] 1.6 Add recording controls and scoped erasure. Verify restart retains positions and notes without recreating cleared history.

## 2. P0 · Find books in a large library

- [ ] 2.1 Ingest material, topics and catalogue fields with provenance from EPUB, PDF, Apple Books and calibre. Test missing metadata, approved lookup and persistent bulk corrections.
- [ ] 2.2 Implement shared facets, distinct counts, stable sorts, relative dates and edition matching. Test multi-select, zero results and reset.
- [ ] 2.3 Index local body text, notes and highlights incrementally by edition. Verify interruption and restart, source changes, deletion, progress-only writes and cancellation without stale results.
- [ ] 2.4 Integrate the status row, filters and quiet indicators in 网格, 书衣 and 列表. Verify wide and minimum widths, keyboard and VoiceOver against the design authority.
- [ ] 2.5 Benchmark release title and author searches over 10,000 books against the roadmap median target of under 50 ms. Record fixture, hardware and results separately from full-text timings.
- [ ] 2.6 Verify category counts, partial coverage, exact jumps and return navigation. Measure cold and repeat common-term queries in a long book and check how many destinations are resolved before opening a hit.
- [ ] 2.7 Add local 回看前文. Test zero, one, two and many matches, a boundary mid-sentence, CJK and non-BMP offsets, independent windows, rereads and nested visits in EPUB and text PDF.

## 3. P1 · Choose the next book

- [ ] 3.1 Add the 书单 entry and filter, manual lists, multiple membership and bulk actions. Test deletion without losing books or personal records.
- [ ] 3.2 Add saved queries and built-in lists. Test rolling three-month and 30-day rules across midnight, wake, imports and state changes.
- [ ] 3.3 Build book details with edition choice, corrections and resume actions. Test incomplete metadata and unavailable editions.
- [ ] 3.4 Integrate explicit time, energy and interest preferences into local 下一本. Verify offline choices, unknown durations and evidence for each suggestion.

## 4. P1 · Revisit reading

- [ ] 4.1 Introduce 回顾 with date, book and topic navigation. Test passage preview, return and missing sources without overwriting resume anchors.
- [ ] 4.2 Connect book details to sessions, cycle comparison, annotations and editable 读后感. Verify reread separation after restart.
- [ ] 4.3 Compute drillable monthly and annual summaries. Test midnight, year boundaries, repeated completions, overlapping topics, legacy gaps and erasure.
- [ ] 4.4 Add 去年的今天 and 重新发现. Verify populated, empty, erased and private histories with a deterministic local clock and return from a prior cycle during a reread.
- [ ] 4.5 Add local dictionary lookup and temporary results in the Annotation Margin. Verify offline use, late responses, dismissal and explicit save with undo while Alan is disabled.

## 5. P2 · Offer optional Alan assistance

- [ ] 5.1 Enforce consent, exclusions, revocation and cache deletion before building Alan requests. Inspect mocked payloads for sensitive or adversarial source material.
- [ ] 5.2 Add reviewable classification and book suggestions. Test rejection, confirmation, user corrections and offline fallback.
- [ ] 5.3 Support cross-book and reread reflection with navigable citations. Test missing evidence, revoked access and unsupported claims against mock responses.
- [ ] 5.4 Offer translation and contextual explanation from a selection under 5.1. Test opt-in, two meanings of the same word, cancellation and offline fallback.
- [ ] 5.5 Offer optional Alan explanations of earlier mentions. Inspect mocked requests, direct reads, snippets and reused context for future text. Check citations, ambiguous aliases and insufficient evidence.

## 6. Landed contracts · Library structure (Workstream C)

- [x] 6.1 Offline layout post-processing (`crates/pdf/src/layout_model.rs`, `crates/pdf/src/layout_model_cache.rs`, `crates/pdf/src/layout_onnx.rs`): multi-column reading order, header, footer and page-number stripping, formula-number merge without cross-column bleed, per-page fault isolation with raw-text fallback, concurrency cap of 2 (1 below 12 GiB RAM). The model manifest is fail-closed: empty or mismatched digests never verify. The release SHA-256 for `PP-DocLayoutV3-FP16` is now pinned (`8bb693ed...8209`, 67,372,587 bytes) with an atomic on-demand cache and feature-gated `ort` backend (PR #218).
- [x] 6.2 Unified navigation tree (`crates/library/src/navigation.rs`): outline, layout titles and bookmarks merge into one preorder tree. Rename and reparent overrides persist in SQLite, are cycle-protected, never touch source files, and re-match by `(page, normalized_title_hash, occurrence)`.
- [x] 6.3 Soft-delete trash (`crates/library/src/trash.rs`): annotations and history are kept, re-import recovers by content hash, and emptying needs a two-step token confirmation.
- [x] 6.4 Quiet cover progress (`CoverProgressState` in `apps/macos/src/form/library/feedback.rs`): one single-line stage at a time, fades on completion, static under Reduce Motion.

## 7. Landed contracts · Alan grounding (Workstream D)

- [x] 7.1 `/mnt/slowpage` read-only block and scoped search views. See `docs/design/alan-integration.md` §2.4.
- [x] 7.2 `ReadSourceLedger` citation verification. See §2.5.
- [x] 7.3 Four-channel streaming and idempotent turn recovery. See §3.1.
