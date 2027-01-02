## Context

The [PDF layout](../../../apps/macos/src/layout/pdf.rs) keeps page geometry in original points. A printed binding margin can alternate even when the PDF uses Roman numerals or restarts page labels.

## Decisions

- Store four normalized insets and a mirror flag locally per verified edition. Preview changes in memory. Use the physical page index to swap left and right on alternating pages, in displayed orientation.
- Apply the crop to the viewing rectangle before fitting it. Use the same [page placement](../../../apps/macos/src/stage/pdf_view.rs) for drawing and inverse hit testing. Preserve the original PDF boxes and [region anchors](../deep-reading-annotations/specs/region-annotations/spec.md).
- Reset discards only the edition's crop. Keep the global PDF fit preference and the saved reading position.

## Risks / Trade-offs

A valid crop can hide a marginal note or link destination. When an explicit jump targets a hidden passage, temporarily reveal it on the full page and restore the previous crop on return. Reject nonfinite bounds or an empty rectangle before saving.
