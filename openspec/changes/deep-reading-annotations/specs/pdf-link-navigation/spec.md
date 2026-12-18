## Purpose

Follow PDF internal links without losing the reader's place.

## ADDED Requirements

### Requirement: Hover preview
Hovering an internal link for 250 ms SHALL show a preview of its target region without moving the reading position.

#### Scenario: Preview a citation
- **WHEN** the pointer rests on a citation link
- **THEN** a preview of the target appears and the page does not scroll

### Requirement: Jump-back stack
Following an internal link SHALL push the origin on a bounded stack, except when the destination is already visible. Returning to the origin by scrolling SHALL dismiss its entry.

#### Scenario: Link to a visible page
- **WHEN** the destination is on a visible page
- **THEN** no back entry is added
