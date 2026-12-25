use super::*;
use crate::typeset_page::PageFrame;

// Keep the pointer's mount transaction free of page drawing. One common-mode
// callback takes the latest target, including when the mouse is tracking
// outside the rail. A pending chapter needs another poll, not another paint.
impl StageView {
    pub(super) fn schedule_preview(&self) {
        if !self.ivars().preview_scheduled.replace(true) {
            schedule_on_common_modes(self, sel!(pumpPreview), 1. / 120.);
        }
    }

    pub(super) fn flush_preview(&self) {
        self.ivars().preview_scheduled.set(false);
        let mut state = self.ivars().state.borrow_mut();
        let Some(session) = state.typeset.as_mut().filter(|s| s.preview_requested()) else {
            return;
        };
        if session.poll_preview() {
            self.schedule_preview();
        } else {
            let _: () = unsafe { msg_send![self, setNeedsDisplay: true] };
        }
    }
}

impl State {
    pub(super) fn sync_typeset_counts(&mut self) {
        let Some(session) = self.typeset.as_ref() else {
            return;
        };
        self.epub_page = session.page() as usize;
        self.web_pages = session.page_count() as usize;
        self.page_total = Some(session.page_count());
    }

    pub(super) fn layout_box(&self) -> Option<PageFrame> {
        let (w, h, x, y) = self.fit_box();
        if self.stage_w < 1. || self.stage_h < 1. || w < 1. || h < 1. {
            return None;
        }
        if self.declared.is_some() {
            let (rw, rh, _) =
                crate::reading::page_ratio(self.declared, crate::reading::trim(&self.trim_id));
            let f = crate::chrome::fitted_page(x, y, w, h, rw, rh);
            return Some(PageFrame {
                x: f.x,
                y: f.y,
                w: f.w,
                h: f.h,
            });
        }
        Some(PageFrame { x, y, w, h })
    }
    pub(super) fn typeset_raster_frame(&self) -> Option<PageFrame> {
        let outer = self.layout_box()?;
        let (w, h) = self.typeset.as_ref()?.page_size();
        Some(crate::typeset_page::contained_frame(outer, w, h))
    }

    /// Full-bleed paper sheet for the active reading column (`y = 0..stage_h`),
    /// spanning edge-to-edge in Immersive mode and cleanly bounded by the sidebar
    /// and right annotation drawer in Page-and-Panel mode.
    pub(super) fn reading_sheet_frame(&self) -> PageFrame {
        self.reading_sheet_frame_at(0.0, 0.0)
    }

    pub(super) fn reading_sheet_frame_at(&self, w: f64, h: f64) -> PageFrame {
        let stage_w = if w > 1.0 { w } else { self.stage_w.max(1.0) };
        let stage_h = if h > 1.0 { h } else { self.stage_h.max(1.0) };
        if !self.fits_card() {
            return PageFrame {
                x: 0.0,
                y: 0.0,
                w: stage_w,
                h: stage_h,
            };
        }
        let shown = self.presented_at(w, h);
        let inset = if shown.radius > 0.5 {
            crate::tokens::INSET
        } else {
            0.0
        };
        let left = (shown.card.x - inset).max(0.0);
        let right = (shown.card.x + shown.card.w + inset).min(stage_w);
        PageFrame {
            x: left,
            y: 0.0,
            w: (right - left).max(1.0),
            h: stage_h,
        }
    }

    /// Full reading sheet rectangle used for whole-page layered slide clipping,
    /// full-height edge shadow, per-sheet folio drawing, and stride.
    pub(super) fn typeset_slide_frame(&self) -> Option<PageFrame> {
        let frame = self.typeset_raster_frame()?;
        let sheet = self.reading_sheet_frame();
        if sheet.w >= frame.w && sheet.h >= frame.h {
            return Some(sheet);
        }
        Some(PageFrame {
            x: sheet.x.min(frame.x),
            y: 0.0,
            w: sheet.w.max(frame.w),
            h: self.stage_h.max(frame.y + frame.h),
        })
    }
    pub(super) fn change_layout(&mut self, name: &str, args: &Value) {
        use crate::layout::{MAX_SIZE, MIN_SIZE};
        let draft = if name == "preview-size" {
            let Ok(size) = serde_json::from_value::<u8>(args.clone()) else {
                return;
            };
            Some(size.clamp(MIN_SIZE, MAX_SIZE))
        } else {
            let Ok(mut prefs) = serde_json::from_value::<crate::layout::Preferences>(args.clone())
            else {
                return;
            };
            prefs.size = prefs.size.map(|n| n.clamp(MIN_SIZE, MAX_SIZE));
            self.prefs = prefs;
            None
        };
        if self.mode != Mode::Typeset || self.declared.is_some() {
            return;
        }
        self.flush_scroll(true);
        self.drop_typeset_gesture();
        if let Some(s) = self.typeset.as_mut() {
            let was_preview = s.draft_size().is_some();
            s.set_draft_size(draft);
            // If the final frame already landed while dragging, there is
            // no geometry change left to trigger the usual location write.
            if was_preview && draft.is_none() && s.reading_size() == self.prefs.size {
                self.save_viewport();
            }
        }
    }
    pub(super) fn reflow_typeset(&mut self) {
        self.reflow_typeset_with(!crate::material::reduce_motion());
    }

    pub(super) fn reflow_typeset_live(&mut self, now: Instant) {
        if crate::visit::on_library()
            || self.typeset_motion.is_some()
            || self.typeset_drag != 0.
            || self.typeset_glide.is_some()
            || self.typeset_cross.is_some()
        {
            return;
        }
        let Some(frame) = self.layout_box() else {
            return;
        };
        let Some(session) = self.typeset.as_ref() else {
            return;
        };
        let mut prefs = self.prefs;
        prefs.size = session.draft_size().or(prefs.size);
        let next = session.geometry(frame.w as f32, frame.h as f32, prefs);
        let columns_changed = next.columns != session.columns();
        let elapsed_ms = self
            .last_live_reflow
            .map(|prev| now.saturating_duration_since(prev).as_millis());
        if !live_reflow_due(elapsed_ms, columns_changed) {
            return;
        }
        self.last_live_reflow = Some(now);
        self.reflow_typeset_with(false);
    }

    fn reflow_typeset_with(&mut self, animate: bool) {
        if crate::visit::on_library()
            || self.typeset_motion.is_some()
            || self.typeset_drag != 0.
            || self.typeset_glide.is_some()
            || self.typeset_cross.is_some()
        {
            return;
        }
        let Some(frame) = self.layout_box() else {
            return;
        };
        let Some(session) = self.typeset.as_mut() else {
            return;
        };
        let draft = session.draft_size();
        let mut prefs = self.prefs;
        prefs.size = draft.or(prefs.size);
        let had_caret = session.caret_sentence().is_some();
        let g = session.geometry(frame.w as f32, frame.h as f32, prefs);
        if !session.reconcile(g, animate) {
            return;
        }
        if had_caret && self.reading_caret {
            let held = session.held();
            session.restore_caret(held);
        }
        self.clear_selection();
        if draft.is_some() {
            self.sync_typeset_counts();
            self.publish();
        } else {
            self.save_viewport();
        }
    }
    pub(super) fn is_stream(&self) -> bool {
        self.typeset.as_ref().is_some_and(|s| s.scrolling())
    }
    pub(super) fn move_rail(&mut self, name: &str, args: &Value) {
        if self.mode != Mode::Typeset || self.declared.is_some() {
            return;
        }
        let Some(value) = args.as_f64().filter(|n| n.is_finite()) else {
            return;
        };
        let scroll = name.ends_with("-seek");
        if scroll != self.is_stream() {
            return;
        }
        self.drop_typeset_gesture();
        if let Some(s) = self.typeset.as_mut() {
            if name.starts_with("preview-") {
                s.preview_position(value);
                return;
            }
            let previous = s.href().to_owned();
            if scroll {
                s.cancel_preview();
                s.seek(value as f32);
            } else {
                s.jump_leaf(value as u32);
            }
            if s.href() != previous {
                self.typeset_fragment.clear();
                self.typeset_land = None;
                self.paint_typeset_hits();
            }
        }
        self.clear_selection();
        self.save_viewport();
    }
    pub(super) fn scroll_text(&mut self, dy: f32, cross: bool) {
        if dy == 0. || !dy.is_finite() {
            return;
        }
        let Some(s) = self.typeset.as_mut() else {
            return;
        };
        if s.scroll_by(dy) {
            self.scrolled_at = Some(Instant::now());
            self.sync_typeset_counts();
            self.publish();
        } else if cross {
            self.flush_scroll(true);
            self.turn_chapter_edge(if dy > 0. { 1 } else { -1 });
        }
    }
    pub(super) fn flush_scroll(&mut self, force: bool) {
        if self
            .scrolled_at
            .is_some_and(|t| force || t.elapsed().as_millis() > 160)
        {
            self.save_viewport();
        }
    }
    pub(super) fn save_viewport(&mut self) {
        self.scrolled_at = None;
        let Some(s) = self.typeset.as_ref() else {
            return;
        };
        let (page, shared, href) = (
            s.page() + 1,
            s.shared_offset(s.held()),
            s.href().to_string(),
        );
        self.sync_typeset_counts();
        self.write_typeset_place(page, shared, &href);
        self.publish();
    }
}

const LIVE_REFLOW_INTERVAL_MS: u128 = 64;

pub(crate) fn live_reflow_due(elapsed_ms: Option<u128>, columns_changed: bool) -> bool {
    columns_changed || elapsed_ms.is_none_or(|ms| ms >= LIVE_REFLOW_INTERVAL_MS)
}

#[cfg(test)]
mod tests {
    use super::live_reflow_due;

    #[test]
    fn live_reflow_fires_immediately_on_column_switch_and_throttles_continuous_drag() {
        assert!(live_reflow_due(None, false));
        assert!(!live_reflow_due(Some(16), false));
        assert!(live_reflow_due(Some(16), true));
        assert!(live_reflow_due(Some(64), false));
    }
}
