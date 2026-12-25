use super::State;

impl State {
    pub(super) fn typeset_chapter(&mut self, index: usize, offset: u32) {
        self.typeset_land = None;
        self.drop_typeset_gesture();
        let fragment = std::mem::take(&mut self.typeset_fragment);
        let href = self
            .typeset
            .as_ref()
            .and_then(|session| session.spine().get(index).cloned());
        let Some(href) = href else {
            return;
        };
        let opened = self
            .typeset
            .as_mut()
            .and_then(|session| session.open_href(&href, offset).ok());
        if opened.is_none() {
            eprintln!("typeset chapter did not open: {href}");
            let (page, sentence, shown) = {
                let Some(session) = self.typeset.as_ref() else {
                    return;
                };
                (
                    session.page().saturating_add(1),
                    session.held(),
                    session.href().to_string(),
                )
            };
            let shared = self.typeset_shared(sentence);
            self.write_typeset_place(page, shared, &shown);
            return;
        }
        if offset == 0 && !fragment.is_empty() {
            if let Some(session) = self.typeset.as_mut() {
                if let Some(sentence) = session.anchor_sentence(&fragment) {
                    session.show_sentence(sentence);
                }
            }
        }
        self.land_chapter();
    }

    pub(super) fn turn_chapter_edge(&mut self, delta: i32) -> bool {
        let Some(session) = self.typeset.as_mut() else {
            return false;
        };
        match session.commit_prepared_neighbor(delta) {
            Ok(false) => return false,
            Err(error) => {
                eprintln!("Cannot turn to the adjacent chapter: {error}");
                return false;
            }
            Ok(true) => {}
        }
        self.typeset_fragment.clear();
        self.typeset_land = None;
        self.drop_typeset_gesture();
        self.land_chapter();
        self.publish();
        true
    }

    fn land_chapter(&mut self) {
        let (page, sentence, shown) = {
            let Some(session) = self.typeset.as_ref() else {
                return;
            };
            (
                session.page().saturating_add(1),
                session.held(),
                session.href().to_string(),
            )
        };
        self.clear_selection();
        self.sync_typeset_counts();
        let shared = self.typeset_shared(sentence);
        self.write_typeset_place(page, shared, &shown);
        self.paint_typeset_hits();
    }
}

#[cfg(test)]
mod tests {
    use crate::typeset_page::Session;

    #[test]
    #[ignore = "requires the external Standard Ebooks Pride and Prejudice and typesetter fonts"]
    fn pride_across_the_old_sample_limit_in_both_directions() {
        let path = std::env::var("SPIKE_PRIDE")
            .unwrap_or_else(|_| format!("{}/pride-se.epub", spike_report::fixtures_dir()));
        let index = spike_epub::reading_index(std::path::Path::new(&path)).expect("index");
        assert!(index
            .spine
            .iter()
            .any(|href| href.ends_with("chapter-61.xhtml")));
        let mut book = Session::open(&path, &index.spine[3]).expect("chapter four");
        assert!(book.href().ends_with("chapter-4.xhtml"));
        assert_eq!(book.neighbor(1), None);
        book.show_page(book.page_count() - 1);
        assert!(book.open_neighbor(1).expect("next"));
        assert_eq!(book.page(), 0);
        assert!(book.href().ends_with("chapter-5.xhtml"));
        assert!(book.open_neighbor(-1).expect("back"));
        assert!(book.href().ends_with("chapter-4.xhtml"));
        assert_eq!(book.page() + 1, book.page_count());
        let anchor = book.shared_offset(book.held());
        let mut reopened = Session::open(&path, book.href()).expect("reopen");
        reopened.show_sentence(reopened.local_offset(anchor));
        assert_eq!(book.page(), reopened.page());
        assert_eq!(book.href(), reopened.href());
        assert!(reopened.reflow(510.0, 720.0));
        assert_eq!(reopened.shared_offset(reopened.held()), anchor);
    }
}
