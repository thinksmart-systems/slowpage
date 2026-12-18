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
