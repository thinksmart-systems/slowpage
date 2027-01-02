# Continue reading on another device after offline use

## Why

A laptop goes to sleep before another device opens the same book. A path
or layout page number cannot reliably find the passage there. Upload
order can silently discard a deliberate return to an earlier chapter.

## What Changes

- Save a portable resume position locally and recover it after interruption.
- Let readers consult a passage, annotate it and return without losing
  their place, or deliberately continue from the passage.
- Offer opt-in exchange across disjoint online windows. Keep independent
  reading branches until a reader chooses how to continue.
- Keep an open page stable during background delivery.

See [ADR-0001](../../../docs/adr/0001-local-first-reading-resume.md) for the storage and ownership decisions.

## Capabilities

### New Capabilities

- `reading-resume-sync` — [portable positions, offline commits and reconciliation](specs/reading-resume-sync/spec.md).

### Modified Capabilities

None. [Reading state](../organize-library-and-review-reading/specs/reading-state/spec.md)
and [reading history](../organize-library-and-review-reading/specs/reading-history/spec.md)
are active proposals. Reuse their identity and cycle decisions. Their local
scope remains unchanged.

## Impact

Affects local reader persistence, Resume Home, the library's read-only
reading view and optional exchange. Existing sources stay read-only.
This proposal does not ship a client, choose a cloud vendor or change
the annotation writer. No changes to Alan are required.
