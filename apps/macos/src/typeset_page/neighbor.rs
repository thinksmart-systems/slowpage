//! Background pre-warming and instant O(1) commit for adjacent spine chapters,
//! allowing cross-chapter trackpad swipes and key turns to glide with the exact
//! same Apple Books layered sheet animation instead of hard-cutting.
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::time::Duration;

use super::scrub::Prepared;
use super::viewport::{spreads, tiles, Leaf};
use super::*;

#[derive(Default)]
pub(super) struct NeighborCache {
    prev: Option<NeighborSlot>,
    next: Option<NeighborSlot>,
    generation: u64,
}

enum NeighborSlot {
    Loading {
        href: String,
        generation: u64,
        bold: bool,
        rx: Receiver<Option<Prepared>>,
    },
    Ready(Box<NeighborChapter>),
    Failed {
        href: String,
        generation: u64,
    },
}

struct NeighborChapter {
    key_href: String,
    generation: u64,
    bold: bool,
    prepared: Prepared,
    spreads: Vec<u32>,
    breaks: Vec<u32>,
    clean: Vec<(u32, PageRaster)>,
}

pub(crate) struct NeighborTile {
    pub leaf: Leaf,
    pub image: PageRaster,
    pub opening: Option<(f32, f32)>,
}

pub(crate) struct NeighborPaint {
    pub leaf_w: f32,
    pub leaf_h: f32,
    pub page_w: f32,
    pub page_h: f32,
    pub columns: u32,
    pub is_display_page: bool,
    pub tiles: Vec<NeighborTile>,
    pub folio: (String, String),
}

impl NeighborChapter {
    fn from_prepared(key_href: String, generation: u64, bold: bool, prepared: Prepared) -> Self {
        let mut spread_starts = Vec::new();
        if prepared.flow.is_some_and(|f| f.columns == 2) {
            spread_starts.extend(spreads(&prepared.layout).map(|r| r.start));
        }
        let leaves = prepared.layout.report().page_count.max(1);
        let breaks = (1..leaves)
            .filter(|&index| prepared.layout.opens_chapter(index))
            .collect();
        Self {
            key_href,
            generation,
            bold,
            prepared,
            spreads: spread_starts,
            breaks,
            clean: Vec::new(),
        }
    }

    fn leaves(&self) -> u32 {
        self.prepared.layout.report().page_count.max(1)
    }

    fn page_count(&self) -> u32 {
        if self.spreads.is_empty() {
            self.leaves()
        } else {
            self.spreads.len() as u32
        }
    }

    fn first_in(&self, view: u32) -> u32 {
        if self.spreads.is_empty() {
            view.min(self.leaves())
        } else {
            self.spreads
                .get(view as usize)
                .copied()
                .unwrap_or_else(|| self.leaves())
        }
    }

    fn boundary_view(&self, delta: i32) -> u32 {
        if delta < 0 {
            self.page_count().saturating_sub(1)
        } else {
            0
        }
    }

    fn leaf_size(&self) -> (f32, f32) {
        (
            self.prepared.layout.page_width() as f32,
            self.prepared.layout.page_height() as f32,
        )
    }

    fn page_size(&self) -> (f32, f32) {
        let (w, h) = self.leaf_size();
        (self.prepared.flow.map_or(w, |f| f.span()), h)
    }

    fn visible_boundary(&self, delta: i32) -> Vec<Leaf> {
        let view = self.boundary_view(delta);
        let (w, h) = self.leaf_size();
        if self.prepared.layout.is_display_page() && view == 0 {
            let x = ((self.page_size().0 - w) * 0.5).max(0.0);
            let y = self
                .prepared
                .layout
                .line_band(0)
                .map(|(top, bottom)| {
                    let mid = (top + bottom) * 0.5;
                    let optical = h * 0.42;
                    (optical - mid).clamp(0.0, (h - bottom).max(0.0))
                })
                .unwrap_or(0.0);
            return vec![Leaf {
                index: 0,
                x,
                y,
                top: 0.0,
                bottom: h,
            }];
        }
        tiles(
            self.first_in(view)..self.first_in(view + 1),
            w,
            h,
            self.prepared.flow.map_or(0.0, |f| f.gap),
        )
    }

    fn raster_cached(
        &mut self,
        setter: &Typesetter,
        pixels: Option<(u32, u32)>,
        index: u32,
    ) -> Option<PageRaster> {
        if let Some((_, existing)) = self.clean.iter().find(|(n, _)| *n == index) {
            return Some(existing.clone());
        }
        let (w, h) = pixels.unwrap_or((
            self.prepared.layout.page_width(),
            self.prepared.layout.page_height(),
        ));
        let image = setter.raster_at(&self.prepared.layout, index, w, h)?;
        if self.clean.len() >= 4 {
            self.clean.remove(0);
        }
        self.clean.push((index, image.clone()));
        Some(image)
    }

    fn opening(&self, index: u32) -> Option<(f32, f32)> {
        let columns = self.prepared.flow.map_or(1, |f| f.columns);
        if columns != 1 || !self.prepared.layout.opens_chapter(index) {
            return None;
        }
        let y = self.prepared.layout.line_band(index)?.0;
        let bottom = self.prepared.layout.heading_bottom(index)?;
        Some((y, bottom + self.prepared.flow?.size * 0.5))
    }

    fn chapter_range_for(&self, first_leaf: u32) -> std::ops::Range<u32> {
        let start = self.breaks.partition_point(|&leaf| leaf <= first_leaf);
        let a = if start == 0 {
            0
        } else {
            self.breaks[start - 1]
        };
        a..self
            .breaks
            .get(start)
            .copied()
            .unwrap_or_else(|| self.leaves())
    }
}

impl NeighborSlot {
    fn href(&self) -> &str {
        match self {
            NeighborSlot::Loading { href, .. } | NeighborSlot::Failed { href, .. } => href,
            NeighborSlot::Ready(ch) => &ch.key_href,
        }
    }

    fn generation(&self) -> u64 {
        match self {
            NeighborSlot::Loading { generation, .. } | NeighborSlot::Failed { generation, .. } => {
                *generation
            }
            NeighborSlot::Ready(ch) => ch.generation,
        }
    }
}

impl NeighborCache {
    pub(super) fn clear(&mut self) {
        self.prev = None;
        self.next = None;
        self.generation = self.generation.wrapping_add(1);
    }

    pub(super) fn clear_rasters(&mut self) {
        for slot in [&mut self.prev, &mut self.next].into_iter().flatten() {
            if let NeighborSlot::Ready(ch) = slot {
                ch.clean.clear();
            }
        }
    }
}

fn neighbor_pixels(
    pixels: Option<(u32, u32)>,
    current_leaf: (f32, f32),
    neighbor_leaf: (f32, f32),
) -> Option<(u32, u32)> {
    let (pw, ph) = pixels?;
    if current_leaf.0 <= 0.0 || current_leaf.1 <= 0.0 {
        return Some((pw, ph));
    }
    let sx = f64::from(pw) / f64::from(current_leaf.0);
    let sy = f64::from(ph) / f64::from(current_leaf.1);
    Some((
        (f64::from(neighbor_leaf.0) * sx).round().max(1.0) as u32,
        (f64::from(neighbor_leaf.1) * sy).round().max(1.0) as u32,
    ))
}

impl Session {
    fn neighbor_href(&self, delta: i32) -> Option<String> {
        let idx = self.neighbor(delta)?;
        self.spine.get(idx).cloned()
    }

    fn slot(&self, delta: i32) -> Option<&NeighborSlot> {
        if delta < 0 {
            self.neighbor.prev.as_ref()
        } else {
            self.neighbor.next.as_ref()
        }
    }

    fn slot_mut(&mut self, delta: i32) -> &mut Option<NeighborSlot> {
        if delta < 0 {
            &mut self.neighbor.prev
        } else {
            &mut self.neighbor.next
        }
    }

    fn ready_matches(&self, ch: &NeighborChapter, href: &str) -> bool {
        let bold = self.bold && self.bold_ready;
        ch.key_href == href
            && ch.generation == self.neighbor.generation
            && ch.bold == bold
            && ch.prepared.flow == self.flow_for(ch.prepared.english)
    }

    /// Trigger non-blocking background pre-warming when sitting on the first
    /// or last page of a chapter.
    pub(crate) fn warm_boundary_neighbors(&mut self) {
        if self.scrolling()
            || self.declared.is_some()
            || self.composing()
            || self.draft_size().is_some()
        {
            return;
        }
        self.poll_neighbors();
        let gen = self.neighbor.generation;
        let bold = self.bold && self.bold_ready;
        for delta in [-1, 1] {
            let Some(href) = self.neighbor_href(delta) else {
                continue;
            };
            let matches = match self.slot(delta) {
                Some(NeighborSlot::Ready(ch)) => self.ready_matches(ch, &href),
                Some(slot) => slot.href() == href && slot.generation() == gen,
                None => false,
            };
            if matches {
                continue;
            }
            let path = self.epub_path.clone();
            let sections = self.sections.clone();
            let setter = self.setter.clone();
            let flows = [false, true].map(|en| self.flow_for(en));
            let target_href = href.clone();
            let (tx, rx) = mpsc::channel();
            *self.slot_mut(delta) = Some(NeighborSlot::Loading {
                href,
                generation: gen,
                bold,
                rx,
            });
            std::thread::spawn(move || {
                let prepared =
                    open_chapter(&path, &target_href, &target_href).and_then(|mut loaded| {
                        loaded.href = target_href;
                        Prepared::compose(loaded, &setter, &sections, flows, bold)
                    });
                let _ = tx.send(prepared.ok());
            });
        }
    }

    pub(crate) fn poll_neighbors(&mut self) -> bool {
        let mut promoted = false;
        let gen = self.neighbor.generation;
        let current_bold = self.bold && self.bold_ready;
        let flows = [false, true].map(|en| self.flow_for(en));
        for slot in [&mut self.neighbor.prev, &mut self.neighbor.next] {
            let next_state = match slot.as_ref() {
                Some(NeighborSlot::Loading {
                    href,
                    generation,
                    bold,
                    rx,
                }) => {
                    if *generation != gen || *bold != current_bold {
                        Some(None)
                    } else {
                        match rx.try_recv() {
                            Ok(Some(prepared))
                                if prepared.flow == flows[prepared.english as usize] =>
                            {
                                promoted = true;
                                Some(Some(NeighborSlot::Ready(Box::new(
                                    NeighborChapter::from_prepared(
                                        href.clone(),
                                        gen,
                                        *bold,
                                        prepared,
                                    ),
                                ))))
                            }
                            Ok(Some(_)) => Some(None),
                            Ok(None) | Err(TryRecvError::Disconnected) => {
                                Some(Some(NeighborSlot::Failed {
                                    href: href.clone(),
                                    generation: gen,
                                }))
                            }
                            Err(TryRecvError::Empty) => None,
                        }
                    }
                }
                _ => None,
            };
            if let Some(state) = next_state {
                *slot = state;
            }
        }
        promoted
    }

    fn ensure_neighbor_ready(&mut self, delta: i32) -> bool {
        self.poll_neighbors();
        let Some(href) = self.neighbor_href(delta) else {
            return false;
        };
        let gen = self.neighbor.generation;
        let bold = self.bold && self.bold_ready;
        match self.slot(delta) {
            Some(NeighborSlot::Ready(ch)) if self.ready_matches(ch, &href) => return true,
            Some(NeighborSlot::Failed {
                href: failed_href,
                generation,
            }) if failed_href == &href && *generation == gen => return false,
            _ => {}
        }
        // If a matching background warm is already in flight, wait briefly so we
        // reuse its work instead of dropping it and duplicating compose on main.
        let waited = if let Some(NeighborSlot::Loading {
            href: loading_href,
            generation,
            bold: loading_bold,
            rx,
        }) = self.slot(delta)
        {
            if loading_href == &href && *generation == gen && *loading_bold == bold {
                match rx.recv_timeout(Duration::from_millis(60)) {
                    Ok(Some(p)) if p.flow == self.flow_for(p.english) => Some(Ok(p)),
                    Ok(None) | Err(RecvTimeoutError::Disconnected) => Some(Err(())),
                    _ => None,
                }
            } else {
                None
            }
        } else {
            None
        };
        if let Some(result) = waited {
            return match result {
                Ok(p) => {
                    *self.slot_mut(delta) = Some(NeighborSlot::Ready(Box::new(
                        NeighborChapter::from_prepared(href, gen, bold, p),
                    )));
                    true
                }
                Err(()) => {
                    *self.slot_mut(delta) = Some(NeighborSlot::Failed {
                        href,
                        generation: gen,
                    });
                    false
                }
            };
        }
        let prepared = open_chapter(&self.epub_path, &href, &href).and_then(|mut loaded| {
            loaded.href = href.clone();
            Prepared::compose(
                loaded,
                &self.setter,
                &self.sections,
                [false, true].map(|en| self.flow_for(en)),
                bold,
            )
        });
        match prepared {
            Ok(p) => {
                *self.slot_mut(delta) = Some(NeighborSlot::Ready(Box::new(
                    NeighborChapter::from_prepared(href, gen, bold, p),
                )));
                true
            }
            Err(_) => {
                *self.slot_mut(delta) = Some(NeighborSlot::Failed {
                    href,
                    generation: gen,
                });
                false
            }
        }
    }

    /// Return cached boundary page tiles and exact whole-book folio for painting
    /// the adjacent spine chapter during a cross-chapter layered sheet slide.
    pub(crate) fn neighbor_boundary_paint(&mut self, delta: i32) -> Option<NeighborPaint> {
        if !self.ensure_neighbor_ready(delta) {
            return None;
        }
        let setter = self.setter.clone();
        let current_leaf = self.leaf_size();
        let pixels = self.pixels;
        let draft = self.draft_size().is_some();
        let (
            href,
            view,
            first,
            shown,
            local,
            pages,
            leaf_w,
            leaf_h,
            page_w,
            page_h,
            columns,
            display,
            visible,
        ) = {
            let Some(NeighborSlot::Ready(ch)) = self.slot_mut(delta).as_ref() else {
                return None;
            };
            let view = ch.boundary_view(delta);
            let first = ch.first_in(view);
            let shown = ch.first_in(view + 1).saturating_sub(first).max(1);
            let r = ch.chapter_range_for(first);
            let local = first.saturating_sub(r.start) + 1;
            let pages = r.end.saturating_sub(r.start).max(1);
            let (leaf_w, leaf_h) = ch.leaf_size();
            let (page_w, page_h) = ch.page_size();
            let columns = ch.prepared.flow.map_or(1, |f| f.columns);
            let display = ch.prepared.layout.is_display_page();
            let visible = ch.visible_boundary(delta);
            (
                ch.prepared.loaded.href.clone(),
                view,
                first,
                shown,
                local,
                pages,
                leaf_w,
                leaf_h,
                page_w,
                page_h,
                columns,
                display,
                visible,
            )
        };
        let _ = view;
        let remaining = pages.saturating_sub(local + shown - 1);
        let left_label = match self.book_pages_for_href(&href, first) {
            Some((_, 0)) if draft => "正在重排…".into(),
            Some((_, 0)) => "全书分页中…".into(),
            Some((start, total)) if shown > 1 => format!("{start}–{} / {total}", start + shown - 1),
            Some((start, total)) => format!("{start} / {total} 页"),
            None => "全书页数不可用".into(),
        };
        let right_label = if remaining == 0 {
            "本章结束".into()
        } else {
            format!("本章还剩 {remaining} 页")
        };
        let nb_pixels = neighbor_pixels(pixels, current_leaf, (leaf_w, leaf_h));
        let mut out_tiles = Vec::with_capacity(visible.len());
        let Some(NeighborSlot::Ready(ch)) = self.slot_mut(delta).as_mut() else {
            return None;
        };
        for leaf in visible {
            if let Some(image) = ch.raster_cached(&setter, nb_pixels, leaf.index) {
                let opening = ch.opening(leaf.index);
                out_tiles.push(NeighborTile {
                    leaf,
                    image,
                    opening,
                });
            }
        }
        Some(NeighborPaint {
            leaf_w,
            leaf_h,
            page_w,
            page_h,
            columns,
            is_display_page: display,
            tiles: out_tiles,
            folio: (left_label, right_label),
        })
    }

    /// Commit a pre-warmed adjacent spine chapter in O(1) without re-composing,
    /// falling back to `open_neighbor(delta)` if not cached or incompatible.
    pub(crate) fn commit_prepared_neighbor(&mut self, delta: i32) -> Result<bool, String> {
        self.poll_neighbors();
        if self.scrolling() || self.declared.is_some() {
            return self.open_neighbor(delta);
        }
        let Some(href) = self.neighbor_href(delta) else {
            return Ok(false);
        };
        let prev_leaf = self.leaf_size();
        let matches = matches!(
            self.slot(delta),
            Some(NeighborSlot::Ready(ch)) if self.ready_matches(ch, &href)
        );
        let taken = if matches {
            match self.slot_mut(delta).take() {
                Some(NeighborSlot::Ready(ch)) => Some(ch),
                _ => None,
            }
        } else {
            None
        };
        let Some(ch) = taken else {
            return self.open_neighbor(delta);
        };
        let next_leaf = ch.leaf_size();
        self.cancel_preview();
        self.neighbor.clear();
        self.resize = Default::default();
        self.flow = ch.prepared.flow;
        self.layout = ch.prepared.layout;
        self.english = ch.prepared.english;
        self.xhtml = ch.prepared.loaded.xhtml;
        self.stylesheet = ch.prepared.loaded.stylesheet;
        self.href = ch.prepared.loaded.href;
        self.spreads = ch.spreads;
        self.breaks = ch.breaks;
        self.stream = Default::default();
        if (next_leaf.0 - prev_leaf.0).abs() > 0.5 || (next_leaf.1 - prev_leaf.1).abs() > 0.5 {
            self.clean.clear();
        } else {
            self.clean = ch.clean;
        }
        self.caret = None;
        self.range = None;
        self.generation = self.generation.saturating_add(1);
        let landing = if delta < 0 {
            self.page_count().saturating_sub(1)
        } else {
            0
        };
        self.page = landing;
        self.held = self.layout.sentence_on_page(self.first());
        Ok(true)
    }
}
