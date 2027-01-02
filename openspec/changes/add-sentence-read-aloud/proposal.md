# Follow a book as it is read aloud

## Why

A reader who switches between listening and reading needs to find the spoken sentence even after text reflows or a page turns.

## What Changes

Offer opt-in local text-to-speech in Reading Form for EPUB and PDF passages with reliable text and reading order. Follow one sentence at a time with a temporary marker. Pause, resume or stop without creating a highlight or requiring Alan.

## Capabilities

### New Capabilities

- `sentence-read-aloud` — [Local playback and sentence tracking](specs/sentence-read-aloud/spec.md)

## Impact

This P2 change reuses existing text and source anchors. Keep the platform speech adapter in the app and sentence mapping independent of the UI. [Reading state](../organize-library-and-review-reading/specs/reading-state/spec.md), [history](../organize-library-and-review-reading/specs/reading-history/spec.md) and [resume](../add-local-first-reading-resume/specs/reading-resume-sync/spec.md) retain ownership of reading decisions. Audiobook import, voice downloads and cloud narration are outside this change.
