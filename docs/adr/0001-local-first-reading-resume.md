# ADR-0001 · Local-first reading resume

Status: Accepted direction, 2026-12-26. [OpenSpec proposal](../../openspec/changes/add-local-first-reading-resume/proposal.md) pending implementation.

## Problem

A reader closes one device before opening another. Both devices may have
advanced offline, or the reader may deliberately return to an earlier
passage. A later upload, a higher page number and an open window each
tell us something different. None establishes which passage to continue.

## Decision

Slowpage owns edition matching, passage location, reading intent, durable
commits and reconciliation. A device with a local book can read, save and
resume without an account, Alan or a network. Cross-device exchange is
optional and limited initially to one reader's resume positions for the
same verified edition and reading cycle.

Keep the viewport local. Preserve concurrent resume choices until the
reader resolves them. A later deliberate return can supersede a farther
position. Use the semantics of a multi-value register with explicit
predecessors. A general text CRDT or a clock-based winner adds no value
to this decision.

Use a Slowpage-owned SQLite transaction for the position and its pending
change. The native [library already uses bundled rusqlite](../../crates/library/Cargo.toml).
[SQLite transactions](https://www.sqlite.org/lang_transaction.html) fit
the local writer. [PGlite](https://pglite.dev/docs/about) brings PostgreSQL
to JavaScript via WebAssembly. Revisit it for a browser client with a
concrete PostgreSQL compatibility requirement. Neither SQL dialect
decides whether an earlier passage supersedes a later one.

Exchange identified records. Copying a database, journal or settings file
would also copy device paths, unrelated preferences and writer state.
An optional durable store can bridge different online windows. Leave
provider selection and large book transfers out of this decision.

## Boundaries and consequences

The [reader and library proposal](../../openspec/changes/organize-library-and-review-reading/proposal.md)
owns local identity, reading cycles, history and completion. Resume uses
those concepts without introducing a second catalogue or activity log.
Syncing a position never creates reading time or marks a book finished.

The existing [Alan integration](../design/alan-integration.md) exposes
Slowpage's views over aP. Alan ADR-0075 leaves domain storage with the
application. Slowpage requires no new Alan binary, service, mount or wire
type. A connected Agent may inspect a permitted view. Inspecting it does
not advance a reader's position.

The cost is occasional explicit choice and retained causal metadata.
Do not infer intent silently to avoid a choice. Keep histories, notes,
bookmarks, book blobs and shared editing out of this first exchange.
