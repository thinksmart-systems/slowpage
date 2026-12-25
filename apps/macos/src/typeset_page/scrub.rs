//! The slider has its own paint target. Dragging never changes the session's
//! location, chapter, selection or history. Only release navigates.
use super::*;
use slowpage_typeset::LoadedChapter;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct Scrub {
    target: Option<f64>,
    pending: Option<(f64, Receiver<Option<Prepared>>)>,
    ready: Option<Prepared>,
    last: Option<(Geometry, Vec<Ink>)>,
}

pub(super) struct Prepared {
    pub loaded: LoadedChapter,
    pub layout: ChapterLayout,
    pub english: bool,
    pub flow: Option<Geometry>,
}

impl Prepared {
    pub(super) fn compose(
        loaded: LoadedChapter,
        setter: &Typesetter,
        sections: &[spike_epub::Section],
        flows: [Option<Geometry>; 2],
        bold: bool,
    ) -> Result<Self, String> {
        let english = !slowpage_typeset::parse::cjk_book(&loaded.xhtml);
        let flow = flows[english as usize];
        let layout = compose_chapter(
            sections,
            setter,
            &loaded.xhtml,
            &loaded.stylesheet,
            &loaded.href,
            flow,
            bold,
        )?;
        Ok(Self {
            loaded,
            layout,
            english,
            flow,
        })
    }

    fn ink(&self, leaf: u32) -> Option<(Geometry, Vec<Ink>)> {
        let g = self.flow?;
        let range = if g.columns == 2 {
            viewport::spreads(&self.layout).find(|r| r.contains(&leaf))?
        } else {
            leaf..leaf + 1
        };
        let tiles = viewport::tiles(range, g.width, g.height, g.gap);
        Some((g, Session::tile_ink(&self.layout, tiles, g.span() / 2.)))
    }
}

impl Session {
    pub(super) fn prepare_href(&mut self, href: &str) -> Result<Prepared, String> {
        // A chapter can finish between the last preview tick and mouse-up.
        self.collect_preview();
        let scrub = std::mem::take(&mut self.scrub);
        if let Some(ready) = scrub.ready.filter(|p| p.loaded.href == href) {
            return Ok(ready);
        }
        let mut loaded = open_chapter(&self.epub_path, href, href)?;
        loaded.href = spine_href(&self.spine, &loaded.href);
        Prepared::compose(
            loaded,
            &self.setter,
            &self.sections,
            [false, true].map(|en| self.flow_for(en)),
            self.bold && self.bold_ready,
        )
    }

    pub(crate) fn cancel_preview(&mut self) {
        self.scrub = Scrub::default();
    }

    pub(crate) fn preview_position(&mut self, value: f64) {
        if !value.is_finite() || self.declared.is_some() || self.composing() {
            return;
        }
        self.resize.motion = None;
        self.scrub.target = Some(value);
    }

    pub(crate) fn preview_requested(&self) -> bool {
        self.scrub.target.is_some()
    }

    fn collect_preview(&mut self) {
        if let Some((started, rx)) = &self.scrub.pending {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                result => {
                    if let Ok(Some(ready)) = result {
                        self.scrub.ready = Some(ready);
                    } else if self.scrub.target == Some(*started) {
                        self.scrub.target = None;
                    }
                    self.scrub.pending = None;
                }
            }
        }
    }

    // One worker may run, and only the most recent target is retained
    // while it is busy. Never queue a drag's path.
    pub(crate) fn poll_preview(&mut self) -> bool {
        self.collect_preview();
        let Some(value) = self.scrub.target else {
            return false;
        };
        let tiles = if self.scrolling() {
            self.visible_at(self.page, self.scroll_target(value as f32))
        } else {
            let Some((href, leaf)) = self.leaf_address(value as u32) else {
                self.cancel_preview();
                return false;
            };
            if href == self.href {
                self.visible(self.view_for_leaf(leaf))
            } else if let Some(ready) = self.scrub.ready.as_ref().filter(|p| p.loaded.href == href)
            {
                self.scrub.last = ready.ink(leaf);
                self.scrub.target = None;
                return false;
            } else {
                if self.scrub.pending.is_none() {
                    self.load_preview(value, href.to_owned());
                }
                return true;
            }
        };
        self.scrub.last = self
            .flow
            .map(|g| (g, Self::tile_ink(&self.layout, tiles, g.span() / 2.)));
        self.scrub.target = None;
        false
    }

    fn load_preview(&mut self, value: f64, href: String) {
        let path = self.epub_path.clone();
        let sections = self.sections.clone();
        let setter = self.setter.clone();
        let flows = [false, true].map(|en| self.flow_for(en));
        let bold = self.bold && self.bold_ready;
        let (tx, rx) = mpsc::channel();
        self.scrub.pending = Some((value, rx));
        std::thread::spawn(move || {
            let prepared = open_chapter(&path, &href, &href).and_then(|mut loaded| {
                loaded.href = href;
                Prepared::compose(loaded, &setter, &sections, flows, bold)
            });
            let _ = tx.send(prepared.ok());
        });
    }

    pub(crate) fn preview_ink(&self) -> Option<(Geometry, &[Ink])> {
        self.scrub
            .last
            .as_ref()
            .map(|(g, ink)| (*g, ink.as_slice()))
    }
}
