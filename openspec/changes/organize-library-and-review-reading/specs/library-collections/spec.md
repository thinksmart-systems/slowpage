## Purpose

Make recurring choices reusable and help the reader decide what to open next from their own library.

## ADDED Requirements

### Requirement: Manual lists
Readers SHALL create, rename and delete lists, add or remove multiple books and keep a book in several lists independently of 想读.

#### Scenario: Retire a project
- **WHEN** the reader deletes a project list containing a book also in another list
- **THEN** the book, other membership, reading history, notes and source file remain intact

### Requirement: Smart lists
Readers SHALL save, edit and delete named filter rules. Membership SHALL update on import, metadata, annotation, status, download or date changes. 最近添加 and unfinished reading SHALL be available without constructing a rule.

#### Scenario: Follow a field
- **WHEN** the reader saves 人工智能 papers added in the last three months
- **THEN** new matches enter automatically and items outside the rolling window leave without a reimport

#### Scenario: Return to a neglected book
- **WHEN** a book in 在读 has a known last read more than 30 days ago
- **THEN** it matches that saved rule until reading resumes, while unknown dates never qualify as stale

### Requirement: Book details and 下一本
Details SHALL show cover, title, available author and synopsis, topics, editions, lists and last location with actions to edit, queue and open. 下一本 SHALL support explicit time, energy and interest preferences, show local reasons, and work offline without invented estimates.

#### Scenario: Choose a short read
- **WHEN** the reader has limited time, selects a topic and opens a candidate from 下一本
- **THEN** they can inspect the matching evidence, distinguish unknown reading time and cloud availability, and choose to read or save for later without changing other books' statuses
