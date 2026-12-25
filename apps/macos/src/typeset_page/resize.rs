//! Size drags can outpace composition. Only one chapter job runs per session.
//! Always reconcile its result against the latest requested viewport.
use super::*;
use slowpage_typeset::PlacedGlyph;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Resize {
    draft: Option<u8>,
    job: Option<(Geometry, Receiver<Result<ChapterLayout, String>>)>,
    pub(super) motion: Option<Motion>,
}

// Cull only glyphs well outside the viewport. Ascenders and descenders
// straddle the baseline, so let the CGContext clip the boundary lines.
fn intersects_tile(g: &PlacedGlyph, top: f32, bottom: f32) -> bool {
    g.ch != ' ' && g.baseline_y + g.size > top && g.baseline_y - g.size < bottom
}

impl Session {
    pub(crate) fn reading_size(&self) -> Option<u8> {
        self.flow
            .map(|g| (g.size - Geometry::type_size(0, self.english)) as u8)
    }

    pub(crate) fn draft_size(&self) -> Option<u8> {
        self.resize.draft
    }

    pub(crate) fn set_draft_size(&mut self, size: Option<u8>) {
        self.cancel_preview();
        self.resize.draft = size;
    }

    pub(crate) fn composing(&self) -> bool {
        self.resize.job.is_some()
    }

    pub(crate) fn reconcile(&mut self, g: Geometry, animate: bool) -> bool {
        if self.flow == Some(g) {
            if self
                .resize
                .motion
                .as_ref()
                .is_some_and(|m| m.pending.is_some())
            {
                let from = self.resize.motion.take().and_then(|m| m.current());
                if animate {
                    self.resize.motion = from.map(|old| Motion::new(old, self.visible_ink()));
                }
            }
            // An in-flight result cannot replace a newer return to this size.
            if self
                .resize
                .job
                .as_ref()
                .is_some_and(|(_, rx)| !matches!(rx.try_recv(), Err(TryRecvError::Empty)))
            {
                self.resize.job = None;
            }
            return false;
        }
        if !g.reflowable || self.flow.is_none_or(|old| old.size == g.size) {
            let draft = self.resize.draft;
            let changed = self.configure(g);
            self.resize.draft = draft;
            return changed;
        }
        if animate && self.resize.draft.is_some() {
            self.follow_drag(g);
        }
        if let Some((target, rx)) = &self.resize.job {
            let ready = match rx.try_recv() {
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => Err("composition stopped".into()),
                Ok(result) => result,
            };
            let matches = *target == g;
            self.resize.job = None;
            if matches {
                match ready {
                    Ok(layout) => {
                        self.install_size(g, layout, animate);
                        return true;
                    }
                    Err(err) => {
                        self.resize.motion = None;
                        eprintln!("Could not resize chapter: {err}");
                        return false;
                    }
                }
            }
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let setter = self.setter.clone();
        let (sections, xhtml, css, href) = (
            self.sections.clone(),
            self.xhtml.clone(),
            self.stylesheet.clone(),
            self.href.clone(),
        );
        let bold = self.bold && self.bold_ready;
        std::thread::spawn(move || {
            let _ = tx.send(compose_chapter(
                &sections,
                &setter,
                &xhtml,
                &css,
                &href,
                Some(g),
                bold,
            ));
        });
        self.resize.job = Some((g, rx));
        false
    }

    // Start moving the visible glyphs immediately, even if composing a long
    // chapter takes longer than a slider step. Keep the old line breaks only
    // until the new ones arrive. Never change anchors or counts here.
    fn follow_drag(&mut self, target: Geometry) {
        if self
            .resize
            .motion
            .as_ref()
            .is_some_and(|m| m.pending == Some(target))
        {
            return;
        }
        let Some(flow) = self.flow else { return };
        let from = self
            .resize
            .motion
            .take()
            .and_then(|m| m.current())
            .unwrap_or_else(|| self.visible_ink());
        let mut to = self.visible_ink();
        // In a spread keep the original horizontal anchors while waiting
        // for new line breaks. Scaling the entire strip pulls in the edges.
        let ratio = target.size / flow.size;
        let factor = if flow.columns == 2 {
            ratio.clamp(0.94, 1.03)
        } else {
            ratio.clamp(0.90, 1.08)
        };
        for i in &mut to {
            if flow.columns == 1 {
                i.g.x *= factor;
            }
            i.g.baseline_y *= factor;
            i.g.size *= factor;
        }
        let mut motion = Motion::new(from, to);
        motion.pending = Some(target);
        self.resize.motion = Some(motion);
    }

    pub(crate) fn animating_resize(&self) -> bool {
        self.resize.motion.is_some()
    }

    fn install_size(&mut self, g: Geometry, layout: ChapterLayout, animate: bool) {
        let from = animate.then(|| {
            self.resize
                .motion
                .take()
                .and_then(|m| m.current())
                .unwrap_or_else(|| self.visible_ink())
        });
        self.flow = Some(g);
        self.layout = layout;
        self.rebuild_stream();
        self.clean.clear();
        self.neighbor.clear();
        self.show_sentence(self.held);
        self.generation += 1;
        self.resize.motion = from.map(|old| Motion::new(old, self.visible_ink()));
    }

    // Express positions relative to the viewport axis. A new measure or a
    // transition between one and two leaves must not move that axis.
    pub(super) fn visible_ink(&self) -> Vec<Ink> {
        Self::tile_ink(
            &self.layout,
            self.visible(self.page),
            self.page_size().0 / 2.,
        )
    }

    pub(super) fn tile_ink(
        layout: &ChapterLayout,
        tiles: Vec<viewport::Leaf>,
        center: f32,
    ) -> Vec<Ink> {
        let mut frame = Vec::new();

        for tile in tiles {
            for run in layout.glyph_runs(tile.index) {
                for mut g in run.glyphs {
                    g.x += tile.x - center;
                    g.baseline_y += tile.y;
                    if intersects_tile(&g, tile.top, tile.bottom) {
                        frame.push(Ink { g, alpha: 1. });
                    }
                }
            }
        }
        frame
    }

    pub(crate) fn animated_ink(&mut self) -> Option<Vec<Ink>> {
        let motion = self.resize.motion.as_ref()?;
        let frame = motion
            .current()
            .filter(|_| !crate::material::reduce_motion());
        if frame.is_none() {
            self.resize.motion = None;
        }
        frame
    }
}

pub(crate) struct Ink {
    pub g: PlacedGlyph,
    pub alpha: f32,
}

pub(super) struct Motion {
    pending: Option<Geometry>,
    height: f32,
    start: Instant,
    paths: Vec<(Ink, Ink)>,
}

impl Motion {
    fn new(from: Vec<Ink>, to: Vec<Ink>) -> Self {
        let height = from
            .iter()
            .chain(&to)
            .map(|i| i.g.baseline_y)
            .fold(1., f32::max);
        let mut paths = Vec::with_capacity(from.len() + to.len());
        // Key by source location and shaped glyph, never by character alone.
        let mut old = std::collections::HashMap::new();
        let key = |g: &PlacedGlyph| (g.node, g.offset, g.font, g.glyph_id, g.hyphen);
        for ink in from {
            let k = key(&ink.g);
            let best = old.entry(k).or_insert_with(|| Vec::<Ink>::with_capacity(1));
            best.push(ink);
        }
        for dest in to {
            let prior = old.get_mut(&key(&dest.g)).and_then(|group| {
                let index = group.iter().position(|i| {
                    (i.g.x - dest.g.x).abs() < dest.g.size * 5.
                        && (i.g.baseline_y - dest.g.baseline_y).abs() < dest.g.size * 2.
                })?;
                Some(group.swap_remove(index))
            });
            // Wraps dissolve locally instead of sweeping through other lines.
            let start = prior.unwrap_or_else(|| Ink {
                g: dest.g.clone(),
                alpha: 0.,
            });
            paths.push((start, dest));
        }
        for start in old.into_values().flatten() {
            if start.alpha > 0.02 {
                let end = Ink {
                    g: start.g.clone(),
                    alpha: 0.,
                };
                paths.push((start, end));
            }
        }
        Self {
            pending: None,
            start: Instant::now(),
            height,
            paths,
        }
    }

    fn current(&self) -> Option<Vec<Ink>> {
        let elapsed = self.start.elapsed().as_secs_f32();
        if self.pending.is_some() {
            return Some(self.sample((elapsed / 0.095).min(1.)));
        }
        (elapsed < 0.160).then(|| self.sample(elapsed / 0.160))
    }

    fn sample(&self, t: f32) -> Vec<Ink> {
        let u = (1. - (std::f32::consts::PI * t).cos()) * 0.5;
        let mix = |a: f32, b: f32| a + (b - a) * u;
        self.paths
            .iter()
            .filter_map(|(a, b)| {
                // Retire a wrapped line before revealing its replacement.
                // Stagger by baseline so the whole spread never flashes blank.
                let phase = (t - 0.72 * b.g.baseline_y / self.height) / 0.28;
                let alpha = if b.alpha == 0. {
                    a.alpha * (1. - phase * 2.).clamp(0., 1.)
                } else if a.alpha == 0. {
                    (phase * 2. - 1.).clamp(0., 1.)
                } else {
                    mix(a.alpha, b.alpha)
                };
                if alpha <= 0. {
                    return None;
                }
                let mut g = b.g.clone();
                g.x = mix(a.g.x, g.x);
                g.baseline_y = mix(a.g.baseline_y, g.baseline_y);
                g.size = mix(a.g.size, g.size);
                g.x_scale = mix(a.g.x_scale, g.x_scale);
                Some(Ink { g, alpha })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Preferences;

    fn glyph(offset: u32, x: f32, y: f32, size: f32) -> Ink {
        Ink {
            alpha: 1.,
            g: PlacedGlyph {
                font: slowpage_typeset::FontId(2),
                glyph_id: 1,
                x,
                baseline_y: y,
                advance: size,
                node: 1,
                offset,
                span: 1,
                ch: '字',
                size,
                line_end: false,
                line_start: false,
                paragraph_start: false,
                hyphen: false,
                x_scale: 1.,
            },
        }
    }
    #[test]
    fn animation_keeps_partial_lines_at_both_scroll_edges() {
        let visible = |baseline| intersects_tile(&glyph(0, 0., baseline, 18.).g, 0., 100.);
        assert!(visible(-2.));
        assert!(visible(107.));
        assert!(!visible(-30.));
        assert!(!visible(130.));
    }

    #[test]
    fn repeated_glyphs_can_reverse_midflight_and_wrap_without_crossing_the_page() {
        let m = Motion::new(
            vec![glyph(0, 0., 25., 18.), glyph(1, 240., 25., 18.)],
            vec![glyph(0, 8., 29., 22.), glyph(1, 0., 62., 22.)],
        );
        let mid = m.sample(0.5);
        assert!((mid[0].g.x - 4.).abs() < 0.01);
        assert!((mid[0].g.size - 20.).abs() < 0.01);
        for t in [0., 0.25, 0.5, 0.75, 1.] {
            let frame = m.sample(t);
            assert!(frame.iter().filter(|i| i.g.offset == 1).count() <= 1);
            assert!(frame
                .iter()
                .filter(|i| i.g.offset == 1)
                .all(|i| i.g.x == 0. || i.g.x == 240.));
        }
        let reverse = Motion::new(mid, vec![glyph(0, 0., 25., 18.), glyph(1, 240., 25., 18.)]);
        let start = reverse.sample(0.);
        assert!((start[0].g.x - 4.).abs() < 0.01);
        assert_eq!(
            reverse.sample(1.).iter().filter(|i| i.alpha > 0.).count(),
            2
        );
    }

    #[test]
    #[ignore = "requires the Chinese EPUB and fixture fonts"]
    fn fast_scrub_coalesces_and_lands_on_the_same_sentence() {
        let mut s = Session::open(&spike_report::zhaohua_path(), "").unwrap();
        let g = |size| {
            Geometry::fit(
                1220.,
                700.,
                Preferences {
                    size: Some(size),
                    ..Default::default()
                },
                false,
                false,
            )
        };
        s.configure(g(19));
        let section = s
            .sections
            .iter()
            .find(|r| r.title == "范愛農")
            .unwrap()
            .clone();
        s.open_href(&section.href, section.offset.unwrap_or_default())
            .unwrap();
        let at = s.anchor_sentence(&section.fragment).unwrap();
        s.show_sentence(at);
        s.show_page(s.page() + 1);
        s.hold(s.sentence_near());
        let held = s.held();
        let count = s.chapter_pages().1;
        assert!(held > 0 && s.columns() == 2);
        s.set_draft_size(Some(25));
        assert!(!s.reconcile(g(25), true));
        let projected = s.resize.motion.as_ref().unwrap();
        assert_eq!(projected.pending, Some(g(25)));
        assert!(!projected.paths.is_empty());
        assert!(projected.paths.iter().all(|(a, b)| a.g.x == b.g.x));
        assert_eq!(s.held(), held);
        assert_eq!(s.chapter_pages().1, count);
        s.set_draft_size(None);
        let now = Instant::now();
        while !s.reconcile(g(28), false) {
            assert!(s.composing() && now.elapsed().as_secs() < 120);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        assert_eq!(s.columns(), 1);
        assert!(s.chapter_pages().1 > count);
        assert_eq!(s.held(), held);
        assert_eq!(s.page(), s.page_of_sentence(held));
        assert!(s.resize.motion.is_none());
        assert!(!s.reconcile(g(18), true));
        while s.composing() {
            assert!(!s.reconcile(g(28), true));
            assert!(now.elapsed().as_secs() < 180);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        assert_eq!(s.reading_size(), Some(28));
        assert_eq!(s.held(), held);
    }
}
