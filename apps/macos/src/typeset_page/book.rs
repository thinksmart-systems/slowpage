//! A leaf is a single laid-out page, even when two are visible. Spine items
//! may each contain any number of TOC headings. Count the reading spine once
//! per settled layout, keeping only cumulative leaf counts for other items.
use super::*;

#[cfg(not(target_os = "macos"))]
pub(super) fn linux_reader_faces() -> Option<FacePaths> {
    let (latin, italic, cjk, bold, bold_italic) = crate::platform_sys::linux_reader_faces()?;
    Some(FacePaths {
        latin: latin.0,
        latin_index: latin.1,
        italic: italic.0,
        italic_index: italic.1,
        cjk: cjk.0,
        cjk_index: cjk.1,
        bold,
        bold_italic,
    })
}
use crate::layout::Preferences;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::OnceLock;

pub(crate) fn shared_typesetter() -> Option<Arc<Typesetter>> {
    static SHARED: OnceLock<Option<Arc<Typesetter>>> = OnceLock::new();
    SHARED
        .get_or_init(|| {
            let faces = super::face_paths()?;
            Typesetter::open_at(
                &faces.latin,
                faces.latin_index,
                &faces.italic,
                faces.italic_index,
                &faces.cjk,
                faces.cjk_index,
            )
            .ok()
            .map(Arc::new)
        })
        .clone()
}

#[derive(Clone, Copy, PartialEq)]
struct Grid {
    flows: [Geometry; 2],
    bold: bool,
}

pub(super) struct Pagination {
    grid: Grid,
    ends: Vec<u32>,
    pending: Option<Receiver<u32>>,
}

pub(crate) enum PollBook {
    Idle,
    Waiting,
    Changed,
}

impl Session {
    fn index(&self) -> Option<&Pagination> {
        self.book.as_ref().filter(|b| {
            Some(b.grid.flows[self.english as usize]) == self.flow && b.grid.bold == self.bold
        })
    }

    pub(super) fn flow_for(&self, english: bool) -> Option<Geometry> {
        self.index()
            .map(|b| b.grid.flows[english as usize])
            .or(self.flow)
    }

    pub(crate) fn poll_book(&mut self, w: f32, h: f32, prefs: Preferences) -> PollBook {
        if self.scrolling() || self.declared.is_some() {
            self.book = None;
            return PollBook::Idle;
        }
        if self.spine.len() <= 1 || self.draft_size().is_some() || self.composing() {
            return PollBook::Idle;
        }
        let grid = Grid {
            flows: [false, true].map(|en| Geometry::fit(w, h, prefs, en, false)),
            bold: self.bold,
        };
        if Some(grid.flows[self.english as usize]) != self.flow {
            return PollBook::Idle;
        }
        if self.book.as_ref().is_none_or(|b| b.grid != grid) {
            let (tx, rx) = mpsc::channel();
            self.book = Some(Pagination {
                grid,
                ends: Vec::new(),
                pending: Some(rx),
            });
            let (path, spine, sections, setter) = (
                self.epub_path.clone(),
                self.spine.clone(),
                self.sections.clone(),
                self.setter.clone(),
            );
            let current = (self.href.clone(), self.leaves());
            std::thread::spawn(move || {
                // Dropping the old receiver on a resize, close or a book
                // change cancels its worker at the next send.
                std::thread::sleep(std::time::Duration::from_millis(180));
                if tx.send(0).is_err() {
                    return;
                }
                for href in spine {
                    let count = if href == current.0 {
                        current.1
                    } else {
                        let Ok(ch) = open_chapter(&path, &href, &href) else {
                            return;
                        };
                        let english = !slowpage_typeset::parse::cjk_book(&ch.xhtml);
                        let Ok(layout) = compose_chapter(
                            &sections,
                            &setter,
                            &ch.xhtml,
                            &ch.stylesheet,
                            &href,
                            Some(grid.flows[english as usize]),
                            grid.bold,
                        ) else {
                            return;
                        };
                        layout.report().page_count.max(1)
                    };
                    if tx.send(count).is_err() {
                        return;
                    }
                }
            });
        }
        let Some(book) = self.book.as_mut() else {
            return PollBook::Idle;
        };
        let Some(rx) = &book.pending else {
            return PollBook::Idle;
        };
        while book.ends.len() < self.spine.len() {
            match rx.try_recv() {
                Ok(0) => continue,
                Ok(n) => {
                    let Some(end) = book.ends.last().copied().unwrap_or(0).checked_add(n) else {
                        break;
                    };
                    book.ends.push(end);
                }
                Err(TryRecvError::Empty) => return PollBook::Waiting,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        // An unreadable item must not turn a partial count into a book total.
        book.pending = None;
        self.neighbor.clear();
        PollBook::Changed
    }

    fn ready(&self) -> Option<&Pagination> {
        self.index().filter(|b| b.ends.len() == self.spine.len())
    }

    // None means no reliable book total is available. A zero total
    // means pagination is pending and the controls must not accept a jump.
    pub(crate) fn book_pages(&self) -> Option<(u32, u32)> {
        self.book_pages_for(self.first())
    }

    pub(super) fn book_pages_for(&self, first_leaf: u32) -> Option<(u32, u32)> {
        self.book_pages_for_href(&self.href, first_leaf)
    }

    pub(super) fn book_pages_for_href(&self, href: &str, first_leaf: u32) -> Option<(u32, u32)> {
        if self.scrolling() {
            return None;
        }
        let i = self.spine.iter().position(|item| item == href)?;
        if self.spine.len() == 1 {
            return Some((first_leaf + 1, self.leaves()));
        }
        if let Some(b) = self.ready() {
            let prior = if i == 0 { 0 } else { b.ends[i - 1] };
            return Some((prior + first_leaf + 1, *b.ends.last()?));
        }
        if self.index().is_some_and(|b| b.pending.is_none()) {
            return None;
        }
        Some((0, 0))
    }

    pub(super) fn leaf_address(&self, n: u32) -> Option<(&str, u32)> {
        let (_, total) = self.book_pages()?;
        if !(1..=total).contains(&n) {
            return None;
        }
        let Some(b) = self.ready() else {
            return Some((&self.href, n - 1));
        };
        let i = b.ends.partition_point(|&end| end < n);
        let prior = if i == 0 { 0 } else { b.ends[i - 1] };
        Some((&self.spine[i], n - 1 - prior))
    }

    pub(crate) fn jump_leaf(&mut self, n: u32) {
        let Some((href, local)) = self.leaf_address(n) else {
            self.cancel_preview();
            return;
        };
        if href != self.href {
            let href = href.to_owned();
            if self.open_href(&href, 0).is_err() {
                self.cancel_preview();
                return;
            }
        }
        self.show_page(self.view_for_leaf(local));
        self.hold(self.layout.sentence_on_page(local));
    }

    pub(crate) fn jump_local_page(&mut self, n: u32) -> bool {
        let total = self.leaves();
        if total == 0 || n == 0 {
            return false;
        }
        let local = n.min(total) - 1;
        self.show_page(self.view_for_leaf(local));
        self.hold(self.layout.sentence_on_page(local));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_os = "macos"))]
    pub(super) fn linux_reader_faces() -> Option<FacePaths> {
        let (latin, italic, cjk, bold, bold_italic) = crate::platform_sys::linux_reader_faces()?;
        Some(FacePaths {
            latin: latin.0,
            latin_index: latin.1,
            italic: italic.0,
            italic_index: italic.1,
            cjk: cjk.0,
            cjk_index: cjk.1,
            bold,
            bold_italic,
        })
    }
    fn settle(book: &mut Session, p: Preferences) {
        let g = book.geometry(1280., 730., p);
        book.configure(g);
        let start = std::time::Instant::now();
        while matches!(book.poll_book(1280., 730., p), PollBook::Waiting) {
            assert!(start.elapsed().as_secs() < 90);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(book.book_pages().is_some_and(|(_, n)| n > 0));
    }

    #[test]
    #[ignore = "requires the real EPUB fixture and fonts"]
    fn dragging_previews_the_release_glyphs_without_moving_the_saved_anchor() {
        let mut s = Session::open(&spike_report::zhaohua_path(), "").unwrap();
        settle(&mut s, Preferences::default());
        let (_, total) = s.book_pages().unwrap();
        let origin = (s.href.clone(), s.page(), s.held());
        let positions = |ink: &[Ink]| {
            ink.iter()
                .map(|i| (i.g.glyph_id, i.g.x, i.g.baseline_y))
                .collect::<Vec<_>>()
        };
        let initial = positions(&s.visible_ink());
        // Reverse into the current file while the other is composing.
        assert_ne!(s.leaf_address(total).unwrap().0, s.href);
        s.preview_position(total.into());
        assert!(s.poll_preview());
        assert!(s.preview_requested());
        s.preview_position(1.);
        assert!(!s.poll_preview());
        assert_eq!(positions(s.preview_ink().unwrap().1), initial);
        s.preview_position(total.into());
        let start = std::time::Instant::now();
        while s.poll_preview() {
            assert!(start.elapsed().as_secs() < 90);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let preview = positions(s.preview_ink().unwrap().1);
        assert_ne!(preview, initial);
        assert_eq!((s.href.clone(), s.page(), s.held()), origin);
        s.jump_leaf(total);
        assert!(!s.preview_requested());
        assert!(s.preview_ink().is_none());
        assert_eq!(positions(&s.visible_ink()), preview);

        // The cover/front matter fits on one screen. Exercise a long chapter.
        let chapter = s
            .sections
            .iter()
            .find(|r| r.title == "范愛農")
            .unwrap()
            .clone();
        s.open_href(&chapter.href, chapter.offset.unwrap_or_default())
            .unwrap();
        s.show_sentence(s.anchor_sentence(&chapter.fragment).unwrap());
        let p = Preferences {
            mode: crate::layout::Mode::Scroll,
            ..Preferences::default()
        };
        s.configure(s.geometry(1280., 730., p));
        let before = s.progress();
        s.preview_position(0.5);
        assert!(!s.poll_preview());
        let preview = positions(s.preview_ink().unwrap().1);
        assert_eq!(s.progress(), before);
        assert_ne!(preview, positions(&s.visible_ink()));
        s.seek(0.5);
        assert!(s.preview_ink().is_none());
        assert_eq!(positions(&s.visible_ink()), preview);
    }

    #[test]
    #[ignore = "requires both real EPUB fixtures and fonts"]
    fn book_numbers_count_leaves_across_files_and_chapters() {
        let pride = std::env::var("SPIKE_PRIDE")
            .unwrap_or_else(|_| format!("{}/pride-se.epub", spike_report::fixtures_dir()));
        for path in [spike_report::zhaohua_path(), pride] {
            let mut s = Session::open(&path, "").unwrap();
            let p = Preferences::default();
            settle(&mut s, p);
            let (first, total) = s.book_pages().unwrap();
            let first_chapter = s.chapter_pages().1;
            eprintln!(
                "spine {} chapter {} book {}",
                s.spine.len(),
                first_chapter,
                total
            );
            assert!(!s.footer().0.contains("本章"));
            assert!(s.footer().0.contains(&total.to_string()));
            assert_eq!(first, 1);
            assert!(total > first_chapter);
            assert_eq!(s.progress(), 0.);
            let href = s.href.clone();
            let last = s.spine.last().unwrap().clone();
            s.jump_leaf(total);
            assert_eq!(s.href, last);
            assert_eq!(s.progress(), 1.);
            assert_eq!(s.visible(s.page()).last().unwrap().index + 1, s.leaves());
            assert_eq!(s.book_pages().unwrap().1, total);
            s.seek(0.);
            assert_eq!(s.href, href);
            assert_eq!(s.book_pages().unwrap(), (1, total));
            s.seek(0.5);
            let at = s.book_pages().unwrap().0;
            assert!(at.abs_diff(total / 2) <= 2);
            assert_eq!(s.book_pages().unwrap().1, total);
            s.jump_leaf(total + 1);
            assert_eq!(s.book_pages().unwrap().0, at);
            if s.spine.len() > 10 {
                assert!(s.href.contains("chapter-"));
                let changed = Preferences {
                    size: Some(23),
                    ..p
                };
                s.configure(s.geometry(1280., 730., changed));
                assert_eq!(s.book_pages(), Some((0, 0)));
                let held = s.held();
                s.jump_leaf(1);
                assert_eq!(s.held(), held);
                assert_eq!(s.footer().0, "全书分页中…");
                assert!(matches!(
                    s.poll_book(1280., 730., changed),
                    PollBook::Waiting
                ));
                settle(
                    &mut s,
                    Preferences {
                        size: Some(26),
                        ..p
                    },
                );
                assert!(s.book_pages().unwrap().1 > total);
            }
        }
    }
}
