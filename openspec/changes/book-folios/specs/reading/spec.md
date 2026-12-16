## ADDED Requirements

### Requirement: Use one full-book address space for paginated EPUBs
The page field, rail and type controls SHALL use the same whole-book total for a reflowable book in paginated mode.

#### Scenario: Seek beyond the current chapter
- **WHEN** the user selects a page in another spine item
- **THEN** open the containing view and keep the passage there on reopen.

#### Scenario: Repaginate a book
- **WHEN** a type, emphasis or window change invalidates an incomplete calculation
- **THEN** discard its result and indicate that a total is pending until the current layout is counted.

#### Scenario: A spine item cannot be composed
- **WHEN** a complete total is unavailable
- **THEN** do not substitute a partial or chapter total for the book.
