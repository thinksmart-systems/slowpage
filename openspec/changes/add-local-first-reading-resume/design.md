## Context

[ReadingPlace](../../../apps/macos/src/visit/navigation.rs) carries a page,
href and offset. [SettingsBook](../../../apps/macos/src/settings.rs)
persists history by path. The [FileServer view](../../../crates/library/src/slowpage_fs/views.rs)
reads settings. [Excerpt handling](../../../apps/macos/src/settings/resume.rs)
already distinguishes WebKit UTF-16 offsets from native scalar offsets.
Copying those raw fields would misplace a passage on another device.

## Goals / Non-Goals

Deliver one reader's continuation across two installations that already
have the book. Keep the native store independent of UI and network code.
Defer library-wide replication, remote control, collaborative editing and
a general replication framework.

## Decisions

### Identify a place before moving it

Use the existing edition and reading cycle when proven. For an initial
file-based match, verify identical content locally. Never infer a shared
cycle from device-local row numbers. Carry a stable cycle reference on
handoff. Keep unmatched editions and independent rereads separate until
confirmed. A local source path is only a lookup hint.

For reflowable EPUB, store a resource href and a position in a defined,
versioned text stream. Normalize renderer offsets to Unicode scalar
indices in the same canonical resource text. A block or nearby context
can disambiguate locally. If exact recovery fails, offer a marked chapter
or relative fallback. For PDF, use the physical page index and normalized
in-page location in the unrotated page. Display labels, zoom, typography
and viewport dimensions stay local.

### Distinguish inspection from continuation

Keep the return passage with the local view. Carry the reason for a jump
through layout and scrolling so landing on a target cannot commit it.
Return restores the origin. An explicit choice to continue here or a
deliberate advance through body text accepts the new place. A note uses
the passage on screen. Its effect on [reading status](../organize-library-and-review-reading/specs/reading-state/spec.md)
is independent of the resume decision.

Reflow preserves the passage anchor even when page boundaries move.
Order local commits by accepted reading actions. A delayed layout report,
save callback or transfer acknowledgement cannot select a new place.

### Commit one reading choice

Keep records immutable. Each carries a unique operation ID, edition,
cycle, portable locator and the IDs of the choices it continues. Persist
the ID before transmission and reuse it on retry. Keep enough provenance
to distinguish devices without uploading host paths or excerpts.

Use the existing reader's accepted navigation events. The active branch
is the one the reader followed. A normal save supersedes only that branch.
Background discovery does not change the active branch. An explicit
choice among alternatives records the presented alternatives as parents.
A branch arriving after the choice survives if it was not covered.

For each edition and cycle, current choices are the valid records that
no other accepted record supersedes. Apply only records whose parents
are available in the same scope. Hold incomplete records separately,
request missing parents and retry when complete. Reject invalid references,
cycles and conflicting payloads for an existing ID. A repeated identical
record is a no-op. Arrival order and device clocks do not select the winner.

| Event | Available choices after reconciliation |
| --- | --- |
| Both start from A at 120 | A |
| Laptop B at 150 and phone C at 135 each continue A | B, C |
| Reader chooses B over C, creating D with parents B and C | D |
| Phone E at 140 continued C before learning of D | D, E |

Numbers illustrate locations in one edition. The presentation can favor
the device's current branch without deleting any alternative.

### Own one durable write

Move resume commits and publication eligibility to one local SQLite transaction.
The record itself can serve as the outbox. Derive choices from the records
or update an index in that transaction. Keep I/O to peers outside the
transaction. Preserve the existing single writer for annotations.

On upgrade, import known positions once using stable migration keys.
Preserve unresolved path associations and page-only saves locally. Never
publish an inferred position. Switch the reader, Resume Home and the
existing reading-state view to the same owner after a successful cutover.
Settings retain unrelated preferences. Never maintain two writable copies
of the resume position. On failure, roll back and keep the old data usable.

### Exchange only with consent

Keep local-only saves out of the upload queue. On first opt-in, let the
reader choose the current place to share as a fresh root. Do not upload
its private ancestors. Turning sync off stops transfers, including retries.
On re-enrollment, reconcile a selected local place with remote alternatives
without silently superseding them. A network outage while enrolled preserves
pending changes for retry.

With sync enabled, upload committed records to an authorized durable
store and fetch missing records on the next device. Acknowledge a received
record only after durable local acceptance. Advance retrieval progress
only over records durably accounted for, including recoverable pending
dependencies. Repeat interrupted transfers with the original IDs.
Show local save, pending transfer, stored remotely and confirmed import
only when each is known. A direct peer connection is optional.

Before enabling remote storage, define and test device enrollment,
authenticated encryption with established libraries, recovery, revocation
and retention. Keep keys outside the exchange. Check authorization again
on reconnect. Revocation limits future access and cannot erase delivered
copies. The store has no role in resolving positions. Disable exchange
when trust is unavailable. Continue saving locally.

## Risks / Trade-offs

- Keeping causal history costs space. Preserve ancestry until a safe
  compaction rule can be justified. Keep this metadata out of reading
  statistics and search.
- The store may be offline when a laptop sleeps. Until publication,
  another device can only offer its last known choices.
- Local saves must survive an interrupted migration. A downgrade after
  cutover requires an explicit export or recovery path to avoid stale
  settings overwriting later positions.
