## Purpose

Let readers narrow a large library by what a work is, what it is about and what they remember.

## ADDED Requirements

### Requirement: Independent, editable classification
The library SHALL separate material (图书, 论文, 研究报告, 预印本, 教材与参考书, 杂志与期刊, 文档), format (EPUB or PDF), multiple topics and personal tags. Field precedence SHALL be reader correction, embedded metadata, source catalogue, approved lookup, then accepted assistance. Unsupported classifications stay 未分类. Single and bulk edits SHALL stay local.

#### Scenario: Correct conflicting metadata
- **WHEN** an EPUB subject disagrees with a source category and the reader supplies a correction
- **THEN** the correction wins on refresh and removing it reveals the embedded subject
- **AND** no external lookup occurs without approval

#### Scenario: Different uses of PDF
- **WHEN** a programming textbook, a paper and an unidentified document arrive as PDFs
- **THEN** all match PDF, only the identified paper matches 论文 and the unidentified item's type stays 未分类
- **AND** assigning 计算机与技术 and 人工智能 locally survives reimport without modifying the source

#### Scenario: Work offline
- **WHEN** the reader classifies a cloud-only entry offline
- **THEN** available catalogue fields and local edits remain usable without fetching the book or contacting a metadata service

### Requirement: Composable queries
Readers SHALL combine search with status, 想读, lists (once available in stage 3), material, format, topic, tag, author, series, publisher, language, source, download state, annotation presence and dates added or read. Values within a facet match any, distinct facets match all. Counts SHALL use distinct books, with edition-specific constraints satisfied by the same edition. Sorting SHALL include recent reading, date added, title, author and whole-book progress.

#### Scenario: Pack for a flight
- **WHEN** the reader selects 未读, 计算机与技术 and 已下载
- **THEN** only matching offline books remain, with removable criteria, updated counts and a single reset action even at zero results
- **AND** adding PDF excludes a book with a cloud PDF and only a downloaded EPUB

#### Scenario: Retrieve a past interest
- **WHEN** the reader filters 已读完, 历史 and 有笔记
- **THEN** the result contains only finished history books with notes and remains unchanged when sorted by author

### Requirement: Search with context
Search SHALL cover title, author, topics, tags, indexed body text, notes and highlights. Results SHALL identify the source category and count matches by category. Passage hits SHALL show context and open at their original anchors. Coverage SHALL distinguish searched, partially indexed, unavailable and failed content without forcing downloads.

#### Scenario: Remember a phrase
- **WHEN** a phrase occurs in a local note and an indexed chapter while another book is unavailable
- **THEN** both hits identify their book and location, uncovered content is indicated and opening a hit then returning restores the query, filters, sort, view and scroll position

#### Scenario: A search stops early
- **WHEN** the reader cancels a search or replaces the query while a book is still being searched
- **THEN** incomplete results are never presented as a complete zero and late matches cannot enter a newer query

### Requirement: Reusable local text index
The reader SHALL resume interrupted indexing from completed chapters or pages of the same edition and extraction version. It SHALL invalidate changed text and remove deleted notes from results independently of reading progress.

#### Scenario: Interrupt and repeat a large search
- **WHEN** indexing stops halfway through a book, the reader turns a page and indexing restarts
- **THEN** completed units are reused without duplicate hits
- **AND** a repeat query with thousands of matches can show excerpts without repaginating the book or resolving every match to screen coordinates

#### Scenario: Replace text and remove a note
- **WHEN** a file changes in place and a matching note is deleted
- **THEN** stale text and the deleted note disappear from results, coverage reflects pending work and unaffected editions remain searchable

### Requirement: Trace earlier mentions locally
回看前文 SHALL search the current edition's body text before the selection, without requiring Alan or network access. It SHALL show the first and up to two most recent distinct matches in reading order, with a count and access to all earlier matches. The same boundary SHALL apply to snippets and counts throughout the visit.

#### Scenario: Recall a name during a reread
- **WHEN** the reader selects a name with five earlier occurrences, one later in the same sentence and others beyond the current chapter
- **THEN** the Annotation Margin shows occurrences 1, 4 and 5, and 查看全部 lists only those five earlier occurrences
- **AND** neither the current occurrence nor later text appears, even if the reader previously finished the book
- **AND** after visiting two hits, one return restores the original sentence and selection context

#### Scenario: No earlier match
- **WHEN** the selection is the first mention and all earlier text has been searched
- **THEN** the reader sees no earlier mention, with no automatic expansion to later text or another edition

### Requirement: Quiet full-width browsing
The library SHALL keep 网格, 书衣 and 列表 without a persistent sidebar. 全部, 未读, 在读, 已读完, 想读 and, from stage 3, 书单 SHALL be readily reachable, with 重读中 included in 在读 and 搁置 discoverable through filters. Compact windows SHALL retain access to every criterion.

#### Scenario: Inspect the shelf at either width
- **WHEN** the reader switches views or narrows the window
- **THEN** unread covers remain unbadged, active books show a thin progress line when measurable, finished books a check and cloud copies a download affordance
- **AND** unknown whole-book progress never displays chapter progress, 想读 is available contextually, and keyboard and VoiceOver users can identify status and invoke actions without hover tooltips or color cues
