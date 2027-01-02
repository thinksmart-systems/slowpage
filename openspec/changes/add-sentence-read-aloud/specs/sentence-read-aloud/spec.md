## ADDED Requirements

### Requirement: Read aloud from a passage
The reader SHALL be able to start local speech at a selected sentence or current passage, pause, resume and stop. Playback SHALL require explicit activation and remain usable offline with an installed voice.

#### Scenario: Follow a sentence across a page boundary
- **WHEN** the reader starts playback, changes type size mid-sentence, then pauses and resumes
- **THEN** the active sentence stays identifiable in the recomposed text and playback continues in source order without skipping or repeating a sentence
- **AND** stopping removes the temporary marker and leaves saved highlights, notes and exports unchanged

#### Scenario: Speech is unavailable
- **WHEN** a page has no reliable text order or a suitable local voice is missing
- **THEN** Slowpage explains the limitation, leaves the passage in place and sends no text to a remote service

### Requirement: Preserve reader control during automatic follow
Automatic page turns and speech callbacks SHALL NOT commit a resume position, mark a book finished or extend a session past its idle boundary. Manual navigation SHALL take precedence over queued speech.

#### Scenario: Leave a spoken passage
- **WHEN** the reader seeks elsewhere, switches books or closes the book during playback
- **THEN** playback stops and late callbacks cannot move the view or mark any sentence in the new location

#### Scenario: Reach the end during a preview
- **WHEN** the reader listens to the final paragraph while inspecting a citation
- **THEN** the book retains its prior status and resume position and no shared continuation is queued
