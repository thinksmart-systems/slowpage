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
