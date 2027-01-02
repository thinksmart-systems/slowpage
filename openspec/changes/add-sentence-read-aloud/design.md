## Context

Screen coordinates and page numbers change during EPUB reflow. A speech engine can finish an utterance after the reader has left the passage.

## Decisions

- Map each utterance to a source sentence in the open edition using the [existing position model](../add-local-first-reading-resume/design.md#identify-a-place-before-moving-it). Resolve its visible range again after reflow. Keep the marker separate from stored annotations.
- Keep playback and cancellation local to the reading window. The app adapter reports the active utterance. Ignore callbacks for a stopped session, a replaced book or a previous utterance. A manual seek cancels follow before moving the viewport.
- Treat automatic follow as a view update. Only accepted reading actions reach the ordinary resume and history paths. Playback needs no separate progress database.

## Risks / Trade-offs

Uncertain reading order can mix columns or skip content. Stop at an unsupported passage, keep it visible and let the reader choose where to restart. Test these transitions without requiring an installed voice, then verify speech and text alignment with a real local voice.
