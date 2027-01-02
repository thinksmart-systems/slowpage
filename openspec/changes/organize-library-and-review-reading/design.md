# Design

## Context

The macOS shell currently projects path-keyed `ReadingRecord` values from `settings.rs`. `shelf.rs` and `alan.rs` independently infer completion from the last PDF page. 想读 has a menu identifier but no membership. The existing source catalogue, resume anchors and annotation store already serve the reader. Preserve their links and keep the headless model independent of window code.

## Goals / Non-Goals

- Make status reliable across surfaces before adding filters or statistics. Collect real sessions from stage 1.
- Keep common searches and 下一本 local. Preserve the [Swiss shell](../../../docs/design/shell/spec.md) and [full-width library](../../../docs/design/north-star.md).
- Exclude source-file writes, forced downloads, mandatory accounts, social rankings, streaks, automatic AI tagging and cross-device sync from this change.

## Decisions

### Separate identity, intent and location

| Owner | Durable facts |
| --- | --- |
| Book | Stable work ID, reader metadata overrides, topics, tags, status and 想读 |
| Edition | Format, source aliases, availability, edition-specific resume anchors and annotation links |
| Reading cycle | One reading or reread, explicit start or first qualifying action, optional confirmed completion and reflection |
| Reading session | Focused intervals, local dates with offsets, edition, cycle where known and boundary anchors |
| Collection | Explicit work IDs or a saved query using the same filter semantics as 书库 |

Match a stable source identity first, then verified identical content when local. Group other editions only on reliable evidence or reader confirmation. Retain unresolved legacy links for repair. A path changes on moves and a title can describe several works. Neither alone proves cross-source identity.

Use one transition function across the reader, shelf, home and Alan. Keep the current position separate from the last activity. Save a committed seek without treating it as evidence of reading. A deliberate body advance, saved body annotation or explicit start qualifies. Pausing preserves the current cycle, including whether it is a reread. Marking unread closes the active cycle without completion. Finishing without a start records only the known completion. Undo restores the previous state and reverses the corresponding event atomically.

### Capture once and derive review locally

Checkpoint focused intervals on a monotonic clock and on focus, sleep, idle and close boundaries. Use a testable inactivity cutoff shared across surfaces. A qualifying action resumes counting without filling an idle gap. Attribute overlapping windows to one foreground reader. Split time at recorded local midnights and count days by distinct local date. Store EPUB document-relative offsets and PDF page anchors so reflow cannot move a historical passage.

Compute statistics from retained evidence. Count distinct works for starts and completions, additional cycles for rereads, and distinct works per topic with multi-topic overlap disclosed. A reference visit may add time without a new start. Keep undated legacy completions out of dated totals. Deleting history invalidates corresponding aggregates, indexes and assistant context. Keep lifecycle state independent of the history log, including when recording is paused. Never reconstruct deleted intervals from a resume row or replay a completed migration after erasure.

### One query serves browsing, lists and choice

Use the same query and stable work-ID tie break for facets, sorting, smart lists and return navigation. Recompute relative dates on wake or day change. Group qualifying editions after evaluating edition-level predicates.

Seed topics with 文学, 历史, 哲学, 社会科学, 心理学, 经济与商业, 计算机与技术, 自然科学, 艺术与设计 and 生活与健康. Allow multiple topics and free tags. Store provenance per field and allow clearing a correction to reveal the next reliable source. Keep unknowns filterable. Offer local 下一本 candidates from 想读, unfinished and recently added books, honoring explicit preferences and explaining uncertainty.

Use a compact status row and a single filter control in 书库. Move overflow into the filter menu at narrow widths, retain active criteria and restore focus to the originating book. Keep dates, detailed activity and reflections in 回顾 or book details. Show optional Alan actions only in context and filter inputs before assembling any request.

### Reuse passage locations across searches

Keep a disposable local text index per verified edition. Checkpoint completed EPUB resources or PDF pages against source content and extraction version. Progress, type size and window geometry do not change this text. Keep note indexes private and update them independently on edits and deletions. Distinguish unindexed, unavailable and no-match results.

Map normalized matches back to [source positions](../add-local-first-reading-resume/design.md#identify-a-place-before-moving-it) so a snippet can be displayed before any page is laid out. Resolve only a requested destination or visible highlight. Measure repeated common-term searches separately from opening a hit, including the [large-book case reported in Readest](https://github.com/readest/readest/issues/8114).

Book search, 书库, 回看前文 and permitted Alan reads share the same extracted text and anchors. Keep their scopes distinct. For 回看前文, freeze the selection start in the originating window before any jump. Restrict the source range before matching, counting, constructing excerpts or supplying context to Alan. Apply the same limit to direct block reads and any reused context. If the boundary cannot be resolved, withhold the uncertain text. The [citation ledger](../../../docs/design/alan-integration.md#25-readsourceledger-crateslibrarysrcslowpage_fscitationsrs) verifies sources after retrieval.

Keep lookup results in the active selection's view until dismissed or explicitly saved. Check the edition, source range and request before displaying a result. A word alone cannot identify its meaning in context.

## Risks / Trade-offs

- Accidental starts or undercounted long pages — verify the idle cutoff and body-action policy with controlled EPUB, PDF and reference visits before enabling metrics.
- Incorrect merges or misleading totals — keep uncertain matches separate and provide a record-level explanation for counts.
- Index cost and privacy — keep indexes disposable, avoid reading cloud placeholders and benchmark catalogue queries separately from body search.

## Migration Plan

1. Version the local store and preserve the original records. Import path aliases, existing positions and annotation references in restartable transactions keyed by legacy identity.
2. Honor explicit finished flags. Keep credible prior body progress active, retain ambiguous opens as resumable with unknown history and allow correction. Never infer completion from page count or assign an opening timestamp to a completion.
3. Compare counts, unresolved references, anchors and note links before switching readers to the new projection. On failure keep the previous store active and allow safe retry. Rebuild derived views only from committed data.
