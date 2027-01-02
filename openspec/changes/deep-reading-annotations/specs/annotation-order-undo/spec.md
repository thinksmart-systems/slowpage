## Purpose

Keep annotations trustworthy: ordered, never silently lost, and reversible.

## ADDED Requirements

### Requirement: Reading order with unresolved fallback
Notes SHALL list in document reading order. A note whose anchor no longer resolves SHALL remain visible with its stored passage and an unresolved marker, and SHALL NOT be deleted or re-anchored without the reader's action.

#### Scenario: Source re-parses differently
- **WHEN** a re-parse leaves a note's anchor unresolvable
- **THEN** the note stays listed as unresolved with its passage, body and replies intact

### Requirement: Transactional undo
Cmd+Z SHALL revert the most recent annotation action as one unit, or leave state unchanged if it cannot.

#### Scenario: Undo a delete with replies
- **WHEN** the reader deletes a note that has replies and presses Cmd+Z
- **THEN** the note and all its replies return in their original order

### Requirement: Adjust a highlighted passage
Readers SHALL be able to preview changes to either endpoint of an EPUB or PDF text highlight and confirm them as one undoable edit. Canceling or failing validation SHALL leave the stored note unchanged.

#### Scenario: Correct a highlight with a discussion
- **WHEN** the reader extends a highlight to include a missing sentence and confirms
- **THEN** the passage, highlight and list position reflect the new range while the note ID, body and replies stay intact
- **AND** one Cmd+Z restores the original range and order

#### Scenario: Cancel a correction
- **WHEN** the reader moves both endpoints and cancels
- **THEN** neither the saved range nor the undo history changes

#### Scenario: A preview arrives after the edit
- **WHEN** the reader adjusts the range twice, saves, and an earlier preview finishes after reflow
- **THEN** only the committed highlight and its single margin marker remain
- **AND** deleting it leaves no highlight or marker at any prior location

### Requirement: Revisit matching notes
Readers SHALL be able to review every matching note with one action, in reading order within each edition. Previous and next SHALL follow the results across list pages under the [inspection rules](../../../add-local-first-reading-resume/specs/reading-resume-sync/spec.md).

#### Scenario: Continue beyond the visible results
- **WHEN** 30 of 42 matches are displayed and the reader advances past match 30
- **THEN** match 31 opens at its passage or shows its stored excerpt as unresolved
- **AND** returning restores the query, filters and list position
