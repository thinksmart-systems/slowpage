use super::*;
use crate::typeset_page::PageFrame;
impl State {
    pub(super) fn sync_typeset_counts(&mut self) {
        let Some(session) = self.typeset.as_ref() else {
            return;
        };
        self.epub_page = session.page() as usize;
        self.web_pages = session.page_count() as usize;
        self.page_total = Some(session.page_count());
    }

    fn layout_box(&self) -> Option<PageFrame> {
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
    pub(super) fn change_layout(&mut self, mut prefs: crate::layout::Preferences) {
        prefs.size = prefs.size.clamp(15, 28);
        self.prefs = prefs;
        if self.mode != Mode::Typeset || self.declared.is_some() {
            return;
        }
        self.flush_scroll(true);
        self.drop_typeset_gesture();
        self.reflow_typeset();
        self.publish();
    }
    pub(super) fn reflow_typeset(&mut self) {
        if crate::visit::on_library()
            || self.typeset_motion.is_some()
            || self.typeset_drag != 0.
            || self.typeset_glide.is_some()
        {
            return;
        }
        let Some(frame) = self.layout_box() else {
            return;
        };
        let Some(session) = self.typeset.as_mut() else {
            return;
        };
        let g = session.geometry(frame.w as f32, frame.h as f32, self.prefs);
        if !session.configure(g) {
            return;
        }
        self.clear_selection();
        self.save_viewport();
    }
    pub(super) fn is_stream(&self) -> bool {
        self.typeset.as_ref().is_some_and(|s| s.scrolling())
    }
    pub(super) fn seek_fraction(&mut self, fraction: f32) {
        if self.mode != Mode::Typeset || self.declared.is_some() || !fraction.is_finite() {
            return;
        }
        self.drop_typeset_gesture();
        if let Some(session) = self.typeset.as_mut() {
            session.seek(fraction);
        }
        self.clear_selection();
        self.save_viewport();
    }
    pub(super) fn jump_leaf(&mut self, n: u32) {
        if self.mode != Mode::Typeset || self.declared.is_some() {
            return;
        }
        self.drop_typeset_gesture();
        if let Some(s) = self.typeset.as_mut() {
            s.jump_leaf(n);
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
    fn save_viewport(&mut self) {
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
