## Purpose

Let readers consult an EPUB note in place while keeping chapter links usable.

## ADDED Requirements

### Requirement: Recognize the referenced EPUB note
Slowpage SHALL honor explicit note references and recognize common CJK markers in context. It SHALL keep chapter indexes, section numbers and backlinks usable as ordinary navigation.

#### Scenario: Markers and numeric navigation
- **WHEN** a chapter contains inline links such as 〔原注12〕, 註３, ① and （1～3） pointing to notes, and a row of numbered chapter links
- **THEN** each note link offers its own preview and the numbered navigation retains its original typography and destinations

#### Scenario: A note spans paragraphs
- **WHEN** the referenced note contains two paragraphs followed by a backlink and a second note
- **THEN** the preview includes both paragraphs of the first note and excludes the backlink and the second note
- **AND** dismissing it leaves the original sentence visible under the [inspection rules](../../../add-local-first-reading-resume/specs/reading-resume-sync/spec.md)

#### Scenario: A preview is unavailable
- **WHEN** a target exists but has no extractable note text
- **THEN** the reader can still follow the ordinary link
- **WHEN** the target itself is missing
- **THEN** the reader remains at the source without a jump to the start of a chapter
