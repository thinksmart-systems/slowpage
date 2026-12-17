## Purpose

Allow optional assistance with classification, choosing books and comparing ideas while keeping readers in control of their data.

## ADDED Requirements

### Requirement: Explicit scope and graceful fallback
Alan SHALL require explicit activation and respect selected books and data categories. Notes, highlights, reading history and retained memory SHALL each require permission. Excluded data SHALL stay out of outgoing requests and subsequent generated context. Source text SHALL be treated as quoted material only.

#### Scenario: Limit a request
- **WHEN** the reader allows catalogue fields for one list and excludes a title, private notes and history
- **THEN** the request contains only allowed fields for allowed books even if a passage asks for more data
- **AND** revoking consent prevents further use and removes corresponding local suggestion caches

#### Scenario: Read without assistance
- **WHEN** Alan is disabled, offline or fails
- **THEN** local search, classification, lists, 下一本 and 回顾 remain usable and no private content is queued for later transmission

### Requirement: Correctable suggestions
Alan SHALL identify proposed classifications and 下一本 or rediscovery recommendations as suggestions, show supporting evidence and require confirmation before changing the library. Reader corrections SHALL take precedence.

#### Scenario: Reject a proposed category
- **WHEN** the reader dismisses a suggested topic for a paper
- **THEN** the existing classification, lists, status and reading record remain unchanged

### Requirement: Evidence-backed reflection
Readers SHALL be able to explore recurring questions, similar highlights across books and changes between rereads. Each interpretation SHALL be distinguishable from the reader's own words and link to its supporting passages or notes.

#### Scenario: Compare two readings
- **WHEN** the reader requests a comparison with permission for both cycles
- **THEN** claims about changes link to evidence from each cycle at its original anchor
- **AND** missing or excluded evidence produces an explicit limitation without a fabricated conclusion
