## Purpose

Let readers take annotations out of Slowpage without loss.

## ADDED Requirements

### Requirement: Lossless annotated PDF
Export SHALL append annotations to the original PDF as an incremental update that keeps the original bytes as an exact prefix. Note bodies and `@alan` replies SHALL be preserved in `/Contents`. Underlines SHALL render as thin highlight bars, not `/Ink`.

#### Scenario: Rotated page with offset box
- **WHEN** a page has `/Rotate 90` and a non-zero `MediaBox` origin
- **THEN** exported highlights cover the same text as in the reader

#### Scenario: Source protection
- **WHEN** the chosen destination is the source file
- **THEN** export refuses and leaves the source untouched

### Requirement: Structured Markdown
Markdown export SHALL list notes in reading order with passage, body and replies, and SHALL mark unresolved notes.

#### Scenario: Unresolved note
- **WHEN** a note is unresolved
- **THEN** its entry carries the `[定位已失效]` marker and keeps its passage

### Requirement: Explicit export scope
Export SHALL show counts for all matching notes and, for a single edition, all notes in the book. It SHALL use only the chosen set. Annotated PDF export SHALL require a single PDF edition and distinguish written and skipped annotations.

#### Scenario: Export a subset
- **WHEN** a book has 80 notes, 42 match and 30 are displayed
- **THEN** choosing matches for Markdown exports all 42 in reading order and choosing the whole book exports 80

#### Scenario: Some annotations cannot be placed on the PDF
- **WHEN** 42 selected notes include one unresolved anchor and one missing geometry, and the other 40 have valid page coordinates
- **THEN** the PDF reports 40 written and 2 skipped with reasons, and all 42 remain available for Markdown export

#### Scenario: A second edition appears beyond the first page
- **WHEN** the last match belongs to a different edition
- **THEN** Markdown groups all matches by edition and single-book actions require an explicit edition choice

### Requirement: Return to a cited passage
Copied citations and Markdown entries SHALL include the source title, author when known, location, any saved excerpt and a local link to the annotation. Opening the link SHALL follow the [edition and inspection rules](../../../add-local-first-reading-resume/specs/reading-resume-sync/spec.md).

#### Scenario: Reopen a corrected highlight
- **WHEN** a reader follows a copied link after adjusting the range and reflowing the EPUB
- **THEN** the preview shows the corrected passage in the original edition

#### Scenario: Missing target
- **WHEN** the annotation or verified edition is unavailable
- **THEN** Slowpage reports the missing target without opening another book with the same title and the exported excerpt remains readable

### Requirement: Refresh a Markdown export on request
Readers SHALL be able to add new matches and refresh unchanged generated blocks in an existing export. Slowpage SHALL preserve reader text, edits, deletions and blocks outside the chosen scope.

#### Scenario: Refresh an edited file twice
- **WHEN** the reader edits one block, deletes another and adds prose before all three source notes change
- **THEN** a manual update changes only the untouched third block and preserves the reader's prose
- **AND** the deleted block stays absent and a second update makes no further changes

#### Scenario: A block appears twice
- **WHEN** two blocks claim the same annotation ID
- **THEN** the existing file remains intact and the reader can export to a new file
