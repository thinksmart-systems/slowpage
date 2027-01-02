## Purpose

Help readers understand a passage, choose books and compare ideas while keeping control of their data.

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

### Requirement: Temporary selection lookup
Reading Form SHALL offer dictionary lookup, translation and contextual explanation for selected text. The Annotation Margin SHALL show the result temporarily. Only an explicit save SHALL create a note anchored to that selection. Local lookup SHALL work with an available local dictionary independently of Alan. Sending a selection or surrounding text to a service SHALL require explicit approval.

#### Scenario: Look up a word offline
- **WHEN** a local dictionary has a definition but translation is unavailable
- **THEN** the reader can inspect the definition and dismiss it without any deferred request or saved note

#### Scenario: Change a selection during lookup
- **WHEN** the reader selects a different passage while an explanation is pending, even for the same word
- **THEN** a late answer cannot replace the new result or attach to the new selection
- **AND** dismissing a result leaves no note, reply or export entry

#### Scenario: Save an explanation
- **WHEN** the reader chooses 保存为笔记 on a current result
- **THEN** one note retains the selected passage, explanation and attribution, and participates in ordinary undo and export

### Requirement: Explain earlier evidence within the reading boundary
When requested from [回看前文](../library-discovery/spec.md#requirement-trace-earlier-mentions-locally), Alan SHALL use the selected term and only permitted earlier evidence in that edition. Slowpage SHALL enforce that boundary before retrieval results reach Alan. The reader SHALL be able to inspect the sources for a proposed alias, relationship or definition.

#### Scenario: A later chapter reveals an alias
- **WHEN** a later passage identifies two names as the same person and a previous reading reached that passage
- **THEN** the current lookup excludes the later text from search, block reads, cached answers and prior conversation supplied to Alan
- **AND** if earlier evidence is insufficient the response indicates that limit and keeps the local matches available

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
