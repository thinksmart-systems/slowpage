use super::*;
use crate::visit::{ChapterMark, ReadingPlace};
use spike_epub::Section;

pub(super) struct Row {
    pub title: String,
    pub depth: usize,
    pub enabled: bool,
    pub current: bool,
}

impl Row {
    pub fn plain(title: &str, enabled: bool) -> Self {
        Self {
            title: title.into(),
            depth: 0,
            enabled,
            current: false,
        }
    }
}

// Resolve only a visited document, once. A TOC with hundreds of chapters
// should not cause hundreds of compositions when the menu opens.
fn resolve(path: &str, rows: &mut [Section], href: &str) {
    let mut pending = rows
        .iter_mut()
        .filter(|r| r.href == href && r.offset.is_none())
        .peekable();
    if href.is_empty() || pending.peek().is_none() {
        return;
    }
    let Ok(doc) = superreader_typeset::load_chapter(path, href) else {
        return;
    };
    let text = superreader_typeset::chapter_text(&doc.xhtml);
    for row in pending {
        if let Some(at) = text.anchor(&row.fragment) {
            row.offset = Some(text.to_web(at));
        } else {
            row.href.clear();
        }
    }
}

fn current(rows: &[Section], here: &ReadingPlace, spine: &[String]) -> Option<usize> {
    let pos = spine.iter().position(|h| h == &here.href)?;
    rows.iter()
        .enumerate()
        .filter_map(|(i, row)| {
            let file = spine.iter().position(|h| h == &row.href)?;
            let offset = row.offset.unwrap_or_default();
            (file < pos || (file == pos && offset <= here.offset)).then_some((file, offset, i))
        })
        .max()
        .map(|(_, _, i)| i)
}

impl State {
    pub(super) fn contents_rows(&mut self) -> Vec<Row> {
        let here = self.visit_place();
        if let Some(pdf) = &self.pdf {
            let current = pdf
                .outline
                .iter()
                .enumerate()
                .filter(|(_, m)| m.page > 0 && m.page <= here.page)
                .max_by_key(|(_, m)| m.page)
                .map(|(i, _)| i);
            return pdf
                .outline
                .iter()
                .enumerate()
                .map(|(i, m)| Row {
                    title: m.title.trim_start().into(),
                    depth: (m.title.len() - m.title.trim_start().len()) / 2,
                    enabled: m.page > 0 && m.page as usize <= pdf.doc.page_count(),
                    current: current == Some(i),
                })
                .collect();
        }
        let spine = if let Some(session) = &self.typeset {
            session.spine().to_vec()
        } else if let Some(web) = &self.web {
            web.spine()
        } else {
            return vec![];
        };
        let rows = self.contents.get_or_insert_with(|| {
            self.typeset
                .as_ref()
                .map(|s| s.sections.clone())
                .unwrap_or_else(|| {
                    spike_epub::contents(std::path::Path::new(&self.book_path), &spine)
                })
        });
        resolve(&self.book_path, rows, &here.href);
        let active = current(rows, &here, &spine);
        rows.iter()
            .enumerate()
            .map(|(i, r)| Row {
                title: r.title.clone(),
                depth: r.depth,
                enabled: !r.href.is_empty(),
                current: Some(i) == active,
            })
            .collect()
    }

    pub(super) fn selected_section(&mut self, tag: isize) -> Option<Vec<ChapterMark>> {
        if tag < 0 {
            return Some(Vec::new());
        }
        let rows = self.contents.as_mut()?;
        let index = tag as usize;
        let href = rows.get(index)?.href.clone();
        if href.is_empty() {
            return None;
        }
        resolve(&self.book_path, rows, &href);
        let row = &rows[index];
        Some(vec![ChapterMark {
            title: row.title.clone(),
            href,
            offset: row.offset?,
            page: 0,
        }])
    }
}

#[test]
fn publisher_anchors_reach_distinct_places_and_return() {
    let path = format!("{}/64317.epub", spike_report::fixtures_dir());
    let path_ref = std::path::Path::new(&path);
    if !path_ref.is_file() {
        return;
    }
    let index = spike_epub::reading_index(path_ref).unwrap();
    let mut rows = spike_epub::contents(path_ref, &index.spine);
    for href in &index.spine {
        resolve(&path, &mut rows, href);
    }
    for row in &rows {
        println!("{} {} {:?}", row.title, row.href, row.offset);
    }
    let first = rows.iter().find(|r| r.title == "I").unwrap();
    let second = rows.iter().find(|r| r.title == "II").unwrap();
    let here = ReadingPlace {
        href: first.href.clone(),
        page: 1,
        offset: first.offset.unwrap(),
    };
    assert_eq!(first.href, second.href);
    assert!(second.offset.unwrap() > here.offset);
    assert_eq!(
        rows[current(&rows, &here, &index.spine).unwrap()].title,
        "I"
    );
    let mark = ChapterMark {
        title: second.title.clone(),
        href: second.href.clone(),
        offset: second.offset.unwrap(),
        page: 0,
    };
    let step = crate::visit::chapter_jump(&here, &[mark], 0, &index.spine, None);
    assert_eq!(
        step.go,
        crate::visit::ChapterMove::Reveal {
            offset: second.offset.unwrap()
        }
    );
    assert_eq!(step.back, Some(here));
}
