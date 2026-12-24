use super::*;
use crate::settings::resume;
impl State {
    pub(super) fn revisit(&mut self, book: &str, id: i64) {
        if book.is_empty() || self.book_path != book {
            return;
        }
        let path = crate::settings::support_dir().join("annotations.sqlite");
        let Ok(Some(note)) =
            spike_library::margin::Notes::open(&path).and_then(|store| store.reference(book, id))
        else {
            return;
        };
        if note.spine.is_empty() != self.pdf.is_some() {
            return;
        }
        self.jump_place(&note.spine, note.page, note.start, note.end);
    }

    pub(super) fn reading_excerpt(&mut self) -> String {
        if self.book_path.is_empty()
            || !matches!(
                self.mode,
                Mode::Pdfium | Mode::Hayro | Mode::WebKit | Mode::Typeset
            )
        {
            return String::new();
        }
        let mut place = self.visit_place();
        if place.href.is_empty() {
            if let Some((_, off)) = self
                .pdf_caret
                .filter(|(idx, _)| *idx + 1 == place.page as usize)
            {
                place.offset = off;
            }
        }
        if let Some(session) = self.typeset.as_ref().filter(|_| self.mode == Mode::Typeset) {
            // Leading markup can put the first printed character after body offset 0.
            // Use the exact history key when both offsets resolve to the same text.
            if place.page == self.pdf_saved_page
                && session.local_offset(place.offset) == session.local_offset(self.pdf_saved_offset)
            {
                place.offset = self.pdf_saved_offset;
            }
        }
        if let Some((key, prior, text)) = &self.cached_excerpt {
            if *key == self.book_path && place == *prior {
                return text.clone();
            }
        }
        let (short, excerpt) =
            if let Some(session) = self.typeset.as_ref().filter(|_| self.mode == Mode::Typeset) {
                let offset = session.local_offset(place.offset);
                (
                    excerpt_window(
                        session.plain(),
                        session
                            .plain()
                            .chars()
                            .take(offset as usize)
                            .map(|c| c.len_utf16() as u32)
                            .sum(),
                    ),
                    session.resume_excerpt(offset),
                )
            } else if place.href.is_empty() {
                if self.pdf.is_none() {
                    return String::new();
                }
                let text = self.pdf_plain(place.page.saturating_sub(1) as usize);
                (
                    excerpt_window(&text, place.offset),
                    resume::passage(&text, place.offset, true),
                )
            } else {
                let key = format!("{}|{}", self.book_path, place.href);
                if self.excerpt_key != key {
                    self.excerpt_text = self.chapter_text(&place.href);
                    self.excerpt_key = key;
                }
                (
                    excerpt_window(&self.excerpt_text, place.offset),
                    resume::passage(&self.excerpt_text, place.offset, true),
                )
            };
        if let Err(error) = resume::save(&crate::settings::path(), &self.book_path, &place, excerpt)
        {
            tracing::warn!(%error,"Could not save reading excerpt");
        }
        self.cached_excerpt = Some((self.book_path.clone(), place, short.clone()));
        short
    }
    fn pdf_plain(&mut self, index: usize) -> String {
        if let Some(pdf) = self.pdf.as_ref() {
            if let Some(text) = pdf.text.get(&index) {
                return text.plain.clone();
            }
        }
        let Some(pdf) = self.pdf.as_mut() else {
            return String::new();
        };
        let text = pdf.doc.text(index);
        let plain = text.plain.clone();
        pdf.text.insert(index, text);
        plain
    }

    fn chapter_text(&self, href: &str) -> String {
        let Ok(packed) = spike_epub::pack(&self.book_path) else {
            return String::new();
        };
        let want = spike_epub::normalize_href(href);
        let Some(key) = packed
            .spine
            .iter()
            .find(|item| spike_epub::normalize_href(item) == want)
        else {
            return String::new();
        };
        let Some(bytes) = packed.files.get(key) else {
            return String::new();
        };
        let raw = String::from_utf8_lossy(bytes);
        search_chapter(&raw)
    }
}
