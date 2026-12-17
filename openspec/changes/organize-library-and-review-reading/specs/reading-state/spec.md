## Purpose

Keep the reader's intent, reading status and saved location independent across every surface.

## ADDED Requirements

### Requirement: Intent is independent of status
Each book SHALL have one current status (未读, 在读, 搁置, 已读完 or 重读中) and an independent 想读 flag. The library SHALL offer contextual and bulk actions to add or remove 想读, start, pause, resume, mark finished, mark unread or reread, including for cloud-only books. Only applicable transitions SHALL be offered, with an affected count for mixed selections.

#### Scenario: Plan to read several titles
- **WHEN** the reader adds an unread cloud title and a finished book to 想读 twice
- **THEN** each appears once in 想读, retains its status and requires no content download
- **AND** removing either from 想读 changes only its membership

### Requirement: Reading starts deliberately
The reader SHALL distinguish committed reading from inspection. Starting explicitly, advancing through body text in reading order or saving a body annotation starts an unread book or resumes a paused one. An open, contents visit, search jump, preview or scrub alone SHALL NOT start a cycle.

#### Scenario: Inspect then read
- **WHEN** the reader checks a table of contents, seeks to a page and closes the book
- **THEN** it stays 未读 even if a position was saved
- **WHEN** the reader advances through body text, sets the book aside and later resumes
- **THEN** it moves through 在读, 搁置 and 在读 in the same cycle with its place intact

### Requirement: Only confirmed completion ends a reading
The library, 续读, 下一本, review and Alan SHALL share one completion decision. Finishing requires explicit confirmation and SHALL be reversible. Marking unread SHALL preserve saved places, annotations and prior history.

#### Scenario: Consult references
- **WHEN** an active reader reaches the end of an EPUB chapter, scrubs to 100% or opens the last PDF page
- **THEN** the book stays active and eligible for 续读 and no completion is counted

#### Scenario: Correct a mistake
- **WHEN** the reader marks two books finished and undoes the action
- **THEN** both previous states and cycle records are restored without phantom completions
- **AND** subsequently marking a book unread retains its notes and prior reading records

#### Scenario: Consult or reread
- **WHEN** the reader opens a finished book to check a passage
- **THEN** it stays 已读完 and the original completion remains intact
- **WHEN** the reader explicitly starts a reread
- **THEN** it becomes 重读中 with a new cycle and separate resume position while earlier notes remain accessible
