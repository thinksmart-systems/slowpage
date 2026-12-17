## ADDED Requirements

### Requirement: Navigate a PDF without reflow
The reader SHALL offer whole page, page width, content width and column views with one persisted PDF preference independent of EPUB layout.

#### Scenario: Inspect original content
- **WHEN** a page is wider or taller than the reading area
- **THEN** keep its aspect ratio, allow vertical scrolling in width modes and keep selection and link hit testing on the original PDF coordinates.

#### Scenario: Read by column
- **WHEN** a reliable gutter separates two columns
- **THEN** move between columns before turning the physical page, retaining original page numbers.
- **WHEN** a split is uncertain
- **THEN** fit the content or the page without dropping regions.
