## ADDED Requirements

### Requirement: Local resume survives interruption

Slowpage SHALL commit each accepted resume change and its publication
eligibility atomically on the device. Reading and recovery SHALL work
without Alan, a network or an account. Publication SHALL require opt-in.

#### Scenario: Interrupt a local save
- **WHEN** the app stops before commit or after commit but before upload
- **THEN** restart recovers either the prior complete position or the new complete position with its original publication state
- **AND** an offline reader can continue without waiting for exchange

#### Scenario: Close immediately after a turn
- **WHEN** the reader advances twice and closes the window while saving
- **THEN** normal close preserves the last accepted place across restart
- **AND** an older save or upload completing last cannot restore the earlier place

#### Scenario: Retry a legacy import
- **WHEN** migration stops and runs again with both matched and unresolved path-based positions
- **THEN** each known place is preserved once and unresolved places remain recoverable locally
- **AND** no history, reading cycle or remote update is fabricated
- **AND** after cutover Resume Home and the authorized reading-state view agree with the reader

### Requirement: Restore the same edition and passage

Slowpage SHALL bind a portable place to a verified edition and reading
cycle. It SHALL distinguish approximate from exact restoration.

#### Scenario: Reflow text across renderers
- **WHEN** an EPUB passage after a non-BMP character moves between WebKit and native layout with different fonts and widths
- **THEN** the same text is located despite different offset units and page numbers
- **AND** an unresolvable anchor offers a labeled fallback without overwriting the exact source

#### Scenario: Reopen a PDF at another zoom
- **WHEN** the same PDF opens with a different zoom, rotation and page label
- **THEN** the physical page and corresponding point are restored

#### Scenario: Avoid crossing reading boundaries
- **WHEN** a matching title belongs to another edition or another reading cycle
- **THEN** its position remains separate and the local place stays available

### Requirement: Preserve reading intent

Slowpage SHALL keep the live viewport, resume choices, furthest progress
and reading history independent. Only deliberate continuation or an
explicit resume choice SHALL change the local resume place or advance
a shared branch. Inspection SHALL leave both unchanged.

#### Scenario: Consult an earlier passage and return
- **WHEN** the reader follows a search result, annotation, footnote or Alan citation to an earlier passage and returns
- **THEN** the original passage is visible again and no resume change is queued

#### Scenario: Close a window during inspection
- **WHEN** one window holds the committed passage and another previews a reference in the same book as the first window closes
- **THEN** the remaining window can still show the reference without promoting it to the resume position

#### Scenario: Save a note during inspection
- **GIVEN** the reader last stopped at 80
- **WHEN** a deep link in an external note opens passage 150 and the reader annotates it, switches apps and quits
- **THEN** the annotation remains attached to 150 and Resume Home reopens the book at 80
- **AND** no resume record for 150 was created, even offline

#### Scenario: Continue from a search result
- **WHEN** the reader deliberately advances through body text from a search result
- **THEN** the new passage becomes the local resume place and remains so after restart

#### Scenario: Reflow without advancing
- **WHEN** the book opens, Alan reads the current page or resizing the text or window moves the page boundaries
- **THEN** the saved anchor and its commit time stay unchanged and no continuation is queued

#### Scenario: Receive a position while reading
- **WHEN** another device's position arrives during reading
- **THEN** the viewport and active branch stay unchanged
- **AND** no reading time, completion or reread is inferred

#### Scenario: Return deliberately
- **WHEN** the reader continues from 150 and explicitly sets the resume place to 80
- **THEN** 80 supersedes 150 on that branch even if the device clock is behind

### Requirement: Resolve only the choices the reader considered

Slowpage SHALL preserve concurrent choices and supersede only the
identified predecessors of a committed choice. The same valid records
SHALL produce the same choices in any delivery order.

#### Scenario: Independent offline reading
- **WHEN** two devices continue from 120 to 150 and 135 independently
- **THEN** both positions are available on next resume with distinguishable origins
- **AND** continuing locally without resolving the alternatives preserves the other branch

#### Scenario: A third update arrives after a choice
- **WHEN** the reader selects 150 over 135 and another device later reports 140 based only on 135
- **THEN** the selected continuation and 140 remain available
- **AND** replaying the old 135 record cannot resurrect it as a separate choice

### Requirement: Bridge non-overlapping devices reliably

Slowpage SHALL support asynchronous exchange through authorized durable
storage. Imported changes SHALL be idempotent and validated before use.
Remote failures SHALL NOT prevent local saves.

#### Scenario: Laptop sleeps before phone starts
- **WHEN** storage accepts a laptop change, its acknowledgement is lost and the laptop sleeps before the phone connects
- **THEN** the phone can import the change without a live laptop or Alan Host
- **AND** a later retry creates no duplicate and storage acceptance alone never implies phone application

#### Scenario: An ancestor is missing
- **WHEN** a child arrives first and the receiving device restarts
- **THEN** the previous valid choices remain until the missing ancestry is recovered
- **AND** the complete chain yields the same choices as ordered delivery

#### Scenario: A conflicting copy arrives
- **WHEN** an incoming record reuses an accepted ID with different content or references a parent from another edition
- **THEN** it cannot replace the accepted record or suppress any valid choice

### Requirement: Keep exchange private and scoped

Slowpage SHALL restrict exchange to authorized devices and protected
resume data. It SHALL keep local paths, credentials, book text, activity
history and unrelated settings out of the exchange.

#### Scenario: Enroll after private reading
- **WHEN** a reader enables exchange and chooses a local place to share
- **THEN** that place can be restored without publishing earlier private records
- **AND** disabling exchange prevents subsequent sends and retries while preserving local reading

#### Scenario: Lose authorization while disconnected
- **WHEN** a device reconnects after revocation or cannot verify its authority
- **THEN** it cannot publish or retrieve new protected records
- **AND** local reading still works with the positions already stored
