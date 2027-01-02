## Purpose

Help readers retrace their reading by date, work or subject and return to the evidence behind each memory.

## ADDED Requirements

### Requirement: Navigable timeline
回顾 SHALL sit alongside 续读 and 书库. It SHALL group activity by month and day, filter by period, book and topic, and link sessions, chapter or page ranges, notes and highlights to their original edition. Preview SHALL preserve the current resume position.

#### Scenario: Find last winter's note
- **WHEN** the reader narrows the timeline by month and topic, previews a highlight and returns
- **THEN** the original passage opens at the saved location and both the filtered timeline and current reading place are restored
- **AND** an unavailable edition offers recovery while preserving the note and anchor

### Requirement: A book's reading history
Book details SHALL offer first and latest known reading dates, confirmed completions, cumulative active time, session count and progress per session, bookmarks, highlights, notes and editable 读后感. Readers SHALL be able to compare reading cycles.

#### Scenario: Revisit a book after a year
- **WHEN** a reader compares a first reading with a reread
- **THEN** each cycle retains its own dates, sessions, positions and reflections and both sets of annotations remain accessible
- **AND** unavailable dates and durations are identified as unknown

### Requirement: Explainable monthly and yearly summaries
Summaries SHALL show active days and time, distinct books started and finished, rereads, topic distribution, highlights and notes. Each metric SHALL expose its contributing records and distinguish books from papers and reference material. Missing history SHALL be identified.

#### Scenario: Cross a year boundary
- **WHEN** a reader spends two active minutes before local midnight on December 31 and three after, then finishes a reread
- **THEN** the two years receive two and three minutes respectively, each has one active day and only the new year contains the completion
- **AND** repeated completions in one period count the work once in distinct finished books, with rereads counted separately

### Requirement: Local rediscovery
回顾 SHALL offer 去年的今天 and 重新发现 using dated activity, saved passages or unfinished works with a visible reason and a path back to the book.

#### Scenario: No anniversary evidence
- **WHEN** no matching activity exists for the prior year's date
- **THEN** no anniversary is invented and other verifiable suggestions stay usable offline

#### Scenario: Follow a rediscovered highlight
- **WHEN** 去年的今天 offers a highlight from an earlier reading cycle and the reader opens it during a reread
- **THEN** the card identifies the original date and edition, and returning restores the current reading position and review filters
- **AND** clearing that history removes the dated suggestion while the retained highlight remains available in notes
