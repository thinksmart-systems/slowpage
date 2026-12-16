## ADDED Requirements

### Requirement: Size a reflowable book to the reading area
The reader SHALL choose automatic type size from available column width and page height while honoring an explicit size.

#### Scenario: Resize a spread
- **WHEN** the type size changes without changing the number of columns
- **THEN** the spread keeps its leaf edges and gutter and preserves the held passage.

#### Scenario: Preview and commit
- **WHEN** a reader moves the slider rapidly and releases it
- **THEN** only the final choice persists and older layout results cannot replace it.

#### Scenario: Cancel a preview
- **WHEN** a reader dismisses an uncommitted preview
- **THEN** the saved layout remains in effect.
