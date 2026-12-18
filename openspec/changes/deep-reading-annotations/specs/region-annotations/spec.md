## Purpose

Annotate figures, formulas and tables that have no selectable text.

## ADDED Requirements

### Requirement: Normalized region anchors
A region note SHALL store a kind and a normalized rectangle that maps to the same area at any zoom or DPI. Existing databases SHALL migrate additively and idempotently.

#### Scenario: Zoom change
- **WHEN** the reader zooms after drawing a region
- **THEN** the region covers the same figure area
