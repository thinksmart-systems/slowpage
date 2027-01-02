# Find a book, choose what to read and revisit past reading

## Why

A reader with hundreds of imported books should be able to find an unread computing book for a flight, choose a short paper for tonight or return to a passage annotated last winter. Today 想读 matches nothing and inspecting the last page of a PDF can remove it from unfinished reading. A saved location alone cannot tell that story.

## What Changes

Deliver five independently testable stages. Begin recording trustworthy history with the first stage so review has real evidence when it ships.

| Stage | Reader outcome | Depends on |
| --- | --- | --- |
| 1 · P0 | Know what I have read, set aside or want to read, with a private record of each reading | Existing sources, positions and annotations |
| 2 · P0 | Find books by subject, material, availability or reading state. Search books and notes for remembered words and trace earlier mentions | 1 |
| 3 · P1 | Keep lists, inspect a book and choose the next one | 2 |
| 4 · P1 | Revisit a day, a book or a year and return to the original passage. Look up a selection in context | 1 and 2 |
| 5 · P2 | Ask Alan about earlier passages, compare readings and get suggestions within a chosen scope | 3 and 4 |

Keep the full-width Swiss library and its three views. Introduce 回顾 alongside 续读 and 书库 in stage 4. Local browsing, selection and review work without an account, network access or Alan.

In Reading Form, 回看前文 works locally. Readers can inspect earlier mentions in the Annotation Margin, return to the sentence they left and request an explanation separately. [Resume](../add-local-first-reading-resume/specs/reading-resume-sync/spec.md) owns the distinction between a visit and a continuation.

## Capabilities

### New Capabilities

- `reading-state` — [Reading status, intent and position](specs/reading-state/spec.md)
- `reading-history` — [Identity, sessions, rereads and migration](specs/reading-history/spec.md)
- `library-discovery` — [Classification, filtering, incremental search and earlier mentions](specs/library-discovery/spec.md)
- `library-collections` — [Lists, book details and 下一本](specs/library-collections/spec.md)
- `reading-review` — [Timeline, book history and period summaries](specs/reading-review/spec.md)
- `reading-assistance` — [Selection lookup, optional Alan explanations, suggestions and reflection](specs/reading-assistance/spec.md)

### Modified Capabilities

None. There are no archived capability specs for these behaviors yet.

## Impact

Changes the macOS library, home, reader lifecycle, notebook integration and Alan context. Adds local persistent data and rebuildable search indexes. Existing Apple Books, calibre and folder sources stay read-only. Migration preserves saved locations and annotations. No new mandatory service or change to EPUB/PDF layout.

See [design](design.md) for data boundaries and [tasks](tasks.md) for staged delivery and validation.
