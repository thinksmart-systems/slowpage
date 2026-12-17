## Purpose

Preserve meaningful local reading evidence across imports, device interruptions and repeated readings.

## ADDED Requirements

### Requirement: Stable identity across sources
The library SHALL count a confirmed work once, retain its editions and sources, and tie positions and passage annotations to their original edition. An ambiguous match SHALL remain separate until confirmed.

#### Scenario: Resolve a cloud item
- **WHEN** an identified cloud edition downloads, moves to a verified new path or reappears on refresh
- **THEN** its book count, reading status, lists, position and annotations remain unchanged

#### Scenario: Distinguish editions
- **WHEN** two different files have the same title and no reliable shared identity
- **THEN** the library keeps both and never applies a PDF page or EPUB anchor from one to the other
- **AND** grouping them as editions later preserves both sets of anchors

### Requirement: Effective reading sessions
The reader SHALL record local sessions with book, edition, cycle, start and end times, start and end anchors and active duration. Background, sleep, idle and overlapping windows SHALL NOT inflate totals. Reference visits to completed books SHALL remain distinguishable from rereads.

#### Scenario: Interrupt and resume
- **WHEN** a reader actively reads for five minutes, sleeps the Mac, reads for three more minutes and switches apps
- **THEN** the two intervals contribute eight minutes, with their corresponding locations
- **AND** only the focused reading window contributes when two books are open

#### Scenario: Recover after interruption
- **WHEN** the process exits unexpectedly after a saved checkpoint and restarts the next day
- **THEN** the last durable interval is counted once and the intervening night contributes nothing

### Requirement: Honest migration and erasure
Upgrades SHALL preserve known positions, explicit completion flags, timestamps and annotation links without fabricating sessions, start dates or completion dates. Readers SHALL be able to pause recording and erase recorded history for a book or the whole library independently of positions, status and notes.

#### Scenario: Retry an interrupted migration
- **WHEN** an upgrade retries with a legacy PDF at its last page without a finished flag and an explicitly finished EPUB
- **THEN** only the EPUB is finished, both locations remain available and no historical minutes or dated completions appear

#### Scenario: Erase a completed book’s activity
- **WHEN** the reader clears history for one finished book and the catalogue refreshes
- **THEN** the book remains 已读完 but its past dates, minutes and completion events no longer contribute to summaries or rediscovery
- **AND** other books retain their records and no deleted interval is rebuilt from a saved place

#### Scenario: Control the record
- **WHEN** the reader clears a book's history and continues with recording paused
- **THEN** review, aggregates, indexes and future suggestions omit the cleared and unrecorded activity after restart
- **AND** the reader can still resume the book and open existing annotations
