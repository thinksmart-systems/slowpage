//! Size drags can outpace composition. Only one chapter job runs per session.
//! Always reconcile its result against the latest requested viewport.
use super::*;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct Resize {
    draft: Option<u8>,
    job: Option<(Geometry, Receiver<Result<ChapterLayout, String>>)>,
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
        self.resize.draft = size;
    }

    pub(crate) fn composing(&self) -> bool {
        self.resize.job.is_some()
    }

    pub(crate) fn reconcile(&mut self, g: Geometry) -> bool {
        if self.flow == Some(g) {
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
                        self.install_size(g, layout);
                        return true;
                    }
                    Err(err) => {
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

    fn install_size(&mut self, g: Geometry, layout: ChapterLayout) {
        self.flow = Some(g);
        self.layout = layout;
        self.rebuild_stream();
        self.clean.clear();
        self.show_sentence(self.held);
        self.generation += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Preferences;
    use std::time::Instant;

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
        assert!(!s.reconcile(g(25)));
        assert_eq!(s.held(), held);
        assert_eq!(s.chapter_pages().1, count);
        s.set_draft_size(None);
        let now = Instant::now();
        while !s.reconcile(g(28)) {
            assert!(s.composing() && now.elapsed().as_secs() < 120);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        assert_eq!(s.columns(), 1);
        assert!(s.chapter_pages().1 > count);
        assert_eq!(s.held(), held);
        assert_eq!(s.page(), s.page_of_sentence(held));
        assert!(!s.reconcile(g(18)));
        while s.composing() {
            assert!(!s.reconcile(g(28)));
            assert!(now.elapsed().as_secs() < 180);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        assert_eq!(s.reading_size(), Some(28));
        assert_eq!(s.held(), held);
    }
}
