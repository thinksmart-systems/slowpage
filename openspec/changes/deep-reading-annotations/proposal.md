# Read deeply with durable, portable annotations

## Why

Annotations are the reader's durable work product. Today they can be listed out of reading order, silently lose their place when a source re-parses, vanish on a mistaken edit, stay locked inside the app, and cannot cover a figure or an image. PDF readers also lose their place after following an internal link.

## What Changes

Two workstreams, each independently shippable:

| Workstream | Reader outcome |
| --- | --- |
| A · Annotations | Notes appear in reading order; notes whose anchor no longer resolves stay visible as unresolved; Cmd+Z undoes a whole edit; notes export losslessly to annotated PDF and Markdown |
| B · PDF interaction | Hover previews an internal link target; a jump-back stack returns to the origin; figures and formulas take region annotations; Cmd+V pastes images into notes and reflections |

Local reading, annotating and exporting work without an account, network access or Alan. No new dependency enters `Cargo.lock` beyond `sha2`, already locked.

## Out of scope

Offline layout analysis, navigation tree, trash and cover progress (`organize-library-and-review-reading`), and Alan grounding contracts (`docs/design/alan-integration.md`).
