//! Headless PDF internal link targets, hover-preview state, and jump-back stack.
//!
//! Zero UI / AppKit / `nsh-*` dependencies.

use pdfium_render::prelude::{PdfAction, PdfDestination, PdfDestinationViewSettings, PdfLink};

use crate::{PageLink, Rgba};

/// Hover delay before showing an internal-link preview popover (milliseconds).
pub const HOVER_PREVIEW_DELAY_MS: u64 = 250;

/// Maximum depth of the PDF jump-back stack.
pub const MAX_JUMP_BACK_DEPTH: usize = 32;

/// One internal PDF link destination: 1-based `page`, optional PDF user-space
/// focus `(x, y)` measured from the page bottom-left in points, and optional
/// explicit target rectangle `[left, bottom, right, top]` in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkTarget {
    pub page: u32,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub rect: Option<[f32; 4]>,
}

/// Pixel crop rectangle inside a rasterized destination page for hover preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewCrop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// One saved origin on the PDF jump-back stack.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JumpOrigin {
    /// 1-based physical page number.
    pub page: u32,
    /// Optional vertical scroll offset in page points when the jump started.
    pub scroll_y: Option<f64>,
}

/// Bounded jump-back stack for internal PDF link navigation.
///
/// Suppresses recording when the destination is already on a visible page, and
/// automatically dismisses entries when the reader navigates/scrolls back to
/// the origin page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JumpBackStack {
    entries: Vec<JumpOrigin>,
}

impl JumpBackStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn peek(&self) -> Option<JumpOrigin> {
        self.entries.last().copied()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Record a jump from `from` to `dest_page`.
    ///
    /// Returns `true` if `from` was pushed onto the stack, or `false` if the
    /// jump was suppressed (invalid page, same page, or destination already
    /// visible on screen).
    pub fn record_jump(&mut self, from: JumpOrigin, dest_page: u32, visible_pages: &[u32]) -> bool {
        if from.page == 0 || dest_page == 0 || dest_page == from.page {
            return false;
        }
        if visible_pages.contains(&dest_page) {
            return false;
        }
        if self.entries.last().is_some_and(|top| top.page == from.page) {
            if let Some(top) = self.entries.last_mut() {
                top.scroll_y = from.scroll_y;
            }
            return true;
        }
        if self.entries.len() >= MAX_JUMP_BACK_DEPTH {
            self.entries.remove(0);
        }
        self.entries.push(from);
        true
    }

    /// Notify the stack that the reader moved or scrolled to `current_page`
    /// (with `visible_pages` currently on screen).
    ///
    /// Pops top entries whose origin page is now visible so the "上一处" pill
    /// disappears once the user returns manually.
    pub fn on_page_changed(&mut self, current_page: u32, visible_pages: &[u32]) -> bool {
        let mut dismissed = false;
        while let Some(top) = self.entries.last() {
            if top.page == current_page || visible_pages.contains(&top.page) {
                self.entries.pop();
                dismissed = true;
            } else {
                break;
            }
        }
        dismissed
    }

    /// Pop the most recent origin to jump back to.
    pub fn pop(&mut self) -> Option<JumpOrigin> {
        self.entries.pop()
    }
}

/// Active hover candidate on an internal PDF link.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkHoverCandidate {
    /// 1-based source page containing the hovered link.
    pub source_page: u32,
    /// Index of the hovered link on `source_page`.
    pub link_index: usize,
    /// Resolved internal destination.
    pub target: LinkTarget,
}

/// Headless 250ms hover-preview state machine for internal PDF links.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkHoverState {
    candidate: Option<LinkHoverCandidate>,
    started_ms: u64,
    visible: bool,
}

impl LinkHoverState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Update hover pointer state at timestamp `now_ms`.
    ///
    /// Returns `Some(target)` when the preview popover should be displayed
    /// (either newly revealed after `HOVER_PREVIEW_DELAY_MS` or already visible).
    pub fn update(
        &mut self,
        candidate: Option<LinkHoverCandidate>,
        now_ms: u64,
        visible_pages: &[u32],
    ) -> Option<LinkTarget> {
        let Some(next) = candidate else {
            self.clear();
            return None;
        };
        if next.target.page == 0 || visible_pages.contains(&next.target.page) {
            self.clear();
            return None;
        }
        let same = self.candidate.is_some_and(|prev| {
            prev.source_page == next.source_page && prev.link_index == next.link_index
        });
        if !same {
            self.candidate = Some(next);
            self.started_ms = now_ms;
            self.visible = false;
            return None;
        }
        if now_ms.saturating_sub(self.started_ms) >= HOVER_PREVIEW_DELAY_MS {
            self.visible = true;
            Some(next.target)
        } else {
            None
        }
    }

    /// Currently visible preview target, if the hover delay has elapsed.
    pub fn active_target(&self) -> Option<LinkTarget> {
        self.visible.then(|| self.candidate.map(|c| c.target))?
    }

    /// Dismiss any pending or visible hover preview (on click, scroll, or leave).
    pub fn clear(&mut self) {
        self.candidate = None;
        self.started_ms = 0;
        self.visible = false;
    }
}

/// Extract an internal link destination (page + optional coordinates) from a
/// `pdfium-render` `PdfLink`.
pub(crate) fn extract_pdfium_link_target(link: &PdfLink<'_>, pages: usize) -> Option<LinkTarget> {
    match link.action() {
        Some(PdfAction::LocalDestination(action)) => {
            let dest = action.destination().ok()?;
            extract_pdfium_destination(&dest, pages)
        }
        Some(_) => None,
        None => {
            let dest = link.destination()?;
            extract_pdfium_destination(&dest, pages)
        }
    }
}

fn extract_pdfium_destination(dest: &PdfDestination<'_>, pages: usize) -> Option<LinkTarget> {
    let index = dest.page_index().ok()?;
    if index < 0 || index as usize >= pages {
        return None;
    }
    let page = index as u32 + 1;
    let (x, y, rect) = match dest.view_settings() {
        Ok(PdfDestinationViewSettings::SpecificCoordinatesAndZoom(x, y, _)) => {
            (x.map(|p| p.value), y.map(|p| p.value), None)
        }
        Ok(PdfDestinationViewSettings::FitPageHorizontallyToWindow(y)) => {
            (None, y.map(|p| p.value), None)
        }
        Ok(PdfDestinationViewSettings::FitPageVerticallyToWindow(x)) => {
            (x.map(|p| p.value), None, None)
        }
        Ok(PdfDestinationViewSettings::FitPageToRectangle(r)) => (
            Some(r.left().value),
            Some(r.top().value),
            Some([
                r.left().value,
                r.bottom().value,
                r.right().value,
                r.top().value,
            ]),
        ),
        _ => (None, None, None),
    };
    Some(LinkTarget { page, x, y, rect })
}

/// Compute a pixel crop rectangle around `target` on a rasterized page of size
/// `(img_w, img_h)` representing PDF dimensions `(page_w_pt, page_h_pt)`.
pub fn target_preview_crop(
    target: LinkTarget,
    page_w_pt: f32,
    page_h_pt: f32,
    img_w: u32,
    img_h: u32,
    max_w: u32,
    max_h: u32,
) -> Option<PreviewCrop> {
    if !(page_w_pt > 0.0 && page_h_pt > 0.0) || img_w == 0 || img_h == 0 || max_w == 0 || max_h == 0
    {
        return None;
    }
    let crop_w = max_w.min(img_w);
    let crop_h = max_h.min(img_h);
    let sx = img_w as f32 / page_w_pt;
    let sy = img_h as f32 / page_h_pt;

    let (focus_x_px, focus_y_px) = if let Some([left, _bottom, right, top]) = target.rect {
        let cx = ((left + right) * 0.5).clamp(0.0, page_w_pt) * sx;
        let cy = (page_h_pt - top.clamp(0.0, page_h_pt)) * sy;
        (cx, cy)
    } else {
        let fx = target
            .x
            .map(|x| x.clamp(0.0, page_w_pt) * sx)
            .unwrap_or(0.0);
        let fy = target
            .y
            .map(|y| (page_h_pt - y.clamp(0.0, page_h_pt)) * sy)
            .unwrap_or(0.0);
        (fx, fy)
    };

    let pad_x = (crop_w as f32 * 0.15).round();
    let pad_y = (crop_h as f32 * 0.15).round();
    let max_x = img_w.saturating_sub(crop_w);
    let max_y = img_h.saturating_sub(crop_h);
    let x = ((focus_x_px - pad_x).max(0.0).round() as u32).min(max_x);
    let y = ((focus_y_px - pad_y).max(0.0).round() as u32).min(max_y);

    Some(PreviewCrop {
        x,
        y,
        width: crop_w,
        height: crop_h,
    })
}

/// Crop a sub-rectangle from a rasterized RGBA page image.
pub fn crop_rgba(image: &Rgba, crop: PreviewCrop) -> Option<Rgba> {
    if crop.width == 0 || crop.height == 0 {
        return None;
    }
    let end_x = crop.x.checked_add(crop.width)?;
    let end_y = crop.y.checked_add(crop.height)?;
    if end_x > image.width || end_y > image.height {
        return None;
    }
    let expected = (image.width as usize)
        .checked_mul(image.height as usize)?
        .checked_mul(4)?;
    if image.bytes.len() != expected {
        return None;
    }
    let row_bytes = crop.width as usize * 4;
    let src_stride = image.width as usize * 4;
    let mut bytes = Vec::with_capacity(row_bytes * crop.height as usize);
    for row in crop.y..end_y {
        let start = row as usize * src_stride + crop.x as usize * 4;
        bytes.extend_from_slice(&image.bytes[start..start + row_bytes]);
    }
    Some(Rgba {
        width: crop.width,
        height: crop.height,
        bytes,
    })
}

/// Find the topmost link index under PDF user-space point `(x, y)`.
pub fn hit_page_link_index(links: &[PageLink], x: f32, y: f32) -> Option<usize> {
    let mut found = None;
    for (index, link) in links.iter().enumerate() {
        let left = link.left.min(link.right);
        let right = link.left.max(link.right);
        let bottom = link.bottom.min(link.top);
        let top = link.bottom.max(link.top);
        if x >= left && x <= right && y >= bottom && y <= top {
            found = Some(index);
        }
    }
    found
}

/// A cross-page GoTo. The same page, a page this file does not contain,
/// and a page of 0 stay. The first move records `here`. A later move keeps it.
pub fn pdf_link_jump(
    here: u32,
    dest: u32,
    pages: u32,
    back: Option<u32>,
) -> Option<(u32, Option<u32>)> {
    if dest == 0 || pages == 0 || dest > pages || dest == here {
        return None;
    }
    let back = if back.is_none() { Some(here) } else { back };
    Some((dest, back))
}

/// Opening a book drops the return page. The same open book keeps it.
pub fn link_back_for_book(back: Option<u32>, same_book: bool) -> Option<u32> {
    if same_book {
        back
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_back_stack_suppresses_same_or_visible_page_and_auto_dismisses_on_return() {
        let mut stack = JumpBackStack::new();
        // Same page suppressed.
        assert!(!stack.record_jump(
            JumpOrigin {
                page: 3,
                scroll_y: None
            },
            3,
            &[3]
        ));
        assert!(stack.is_empty());

        // Destination already visible suppressed.
        assert!(!stack.record_jump(
            JumpOrigin {
                page: 3,
                scroll_y: Some(120.0)
            },
            4,
            &[3, 4]
        ));
        assert!(stack.is_empty());

        // Cross-page jump recorded.
        assert!(stack.record_jump(
            JumpOrigin {
                page: 3,
                scroll_y: Some(120.0)
            },
            12,
            &[3]
        ));
        assert_eq!(
            stack.peek(),
            Some(JumpOrigin {
                page: 3,
                scroll_y: Some(120.0)
            })
        );

        // Chained jump pushes second origin.
        assert!(stack.record_jump(
            JumpOrigin {
                page: 12,
                scroll_y: None
            },
            25,
            &[12]
        ));
        assert_eq!(stack.len(), 2);

        // Manually scrolling back to page 12 auto-dismisses the top entry (page 12),
        // leaving page 3 beneath it.
        assert!(stack.on_page_changed(12, &[12]));
        assert_eq!(stack.len(), 1);
        assert_eq!(stack.peek().map(|o| o.page), Some(3));

        // Navigating to an unrelated page keeps page 3.
        assert!(!stack.on_page_changed(9, &[9]));
        assert_eq!(stack.len(), 1);

        // Returning via pop yields page 3 and empties stack.
        assert_eq!(
            stack.pop(),
            Some(JumpOrigin {
                page: 3,
                scroll_y: Some(120.0)
            })
        );
        assert!(stack.is_empty());
    }

    #[test]
    fn jump_back_stack_caps_depth() {
        let mut stack = JumpBackStack::new();
        for p in 1..=(MAX_JUMP_BACK_DEPTH as u32 + 5) {
            assert!(stack.record_jump(
                JumpOrigin {
                    page: p,
                    scroll_y: None
                },
                p + 100,
                &[p]
            ));
        }
        assert_eq!(stack.len(), MAX_JUMP_BACK_DEPTH);
        assert_eq!(
            stack.peek().map(|o| o.page),
            Some(MAX_JUMP_BACK_DEPTH as u32 + 5)
        );
    }

    #[test]
    fn hover_preview_waits_250ms_and_suppresses_visible_targets() {
        let mut hover = LinkHoverState::new();
        let target = LinkTarget {
            page: 10,
            x: Some(72.0),
            y: Some(500.0),
            rect: None,
        };
        let cand = LinkHoverCandidate {
            source_page: 2,
            link_index: 0,
            target,
        };

        // Visible target is suppressed immediately.
        assert_eq!(hover.update(Some(cand), 1000, &[2, 10]), None);
        assert_eq!(hover.active_target(), None);

        // Non-visible target starts timer; not visible before 250ms.
        assert_eq!(hover.update(Some(cand), 1000, &[2]), None);
        assert_eq!(hover.update(Some(cand), 1249, &[2]), None);
        assert_eq!(hover.active_target(), None);

        // Visible at 250ms.
        assert_eq!(hover.update(Some(cand), 1250, &[2]), Some(target));
        assert_eq!(hover.active_target(), Some(target));

        // Pointer leave clears.
        assert_eq!(hover.update(None, 1300, &[2]), None);
        assert_eq!(hover.active_target(), None);
    }

    #[test]
    fn target_preview_crop_and_rgba_slice_are_bounded() {
        let target = LinkTarget {
            page: 4,
            x: Some(100.0),
            y: Some(600.0),
            rect: None,
        };
        let Some(crop) = target_preview_crop(target, 600.0, 800.0, 1200, 1600, 400, 240) else {
            panic!("valid preview crop");
        };
        assert_eq!(crop.width, 400);
        assert_eq!(crop.height, 240);
        assert!(crop.x + crop.width <= 1200);
        assert!(crop.y + crop.height <= 1600);

        let img = Rgba {
            width: 8,
            height: 6,
            bytes: (0..(8 * 6 * 4)).map(|i| (i % 251) as u8).collect(),
        };
        let Some(sub) = crop_rgba(
            &img,
            PreviewCrop {
                x: 2,
                y: 1,
                width: 3,
                height: 2,
            },
        ) else {
            panic!("crop rgba");
        };
        assert_eq!(sub.width, 3);
        assert_eq!(sub.height, 2);
        assert_eq!(sub.bytes.len(), 3 * 2 * 4);
        // Verify first pixel matches (x=2, y=1) in source.
        let src_offset = (8 + 2) * 4;
        assert_eq!(&sub.bytes[0..4], &img.bytes[src_offset..src_offset + 4]);
    }
}
