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

### Requirement: Adjust scanned page margins per edition
Readers SHALL be able to preview, cancel, apply and reset a manual crop for one PDF edition. The crop SHALL preserve page geometry, page numbers, source bytes and original coordinates for selection, links, annotations and export.

#### Scenario: Alternate binding margins
- **WHEN** the reader crops an asymmetric scan and enables mirroring
- **THEN** consecutive physical pages swap left and right insets while retaining top and bottom insets, even when printed page labels restart
- **AND** reopening restores this choice for this edition alone, independently of the shared fit preference

#### Scenario: Verify a marked passage
- **WHEN** the reader annotates a rotated, cropped page and then resets the crop or exports an annotated copy
- **THEN** the annotation still covers the same source passage on the full page and links still resolve at their original coordinates

#### Scenario: Cancel or reject an unusable crop
- **WHEN** a draft is dismissed or would leave no visible area
- **THEN** the last valid view remains available and no invalid crop persists

#### Scenario: Follow a link outside the crop
- **WHEN** a link targets a marginal note outside the saved rectangle
- **THEN** its destination becomes visible without erasing the crop, and returning restores the cropped view
