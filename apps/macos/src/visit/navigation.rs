use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingPlace {
    pub href: String,
    pub page: u32,
    pub offset: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterMark {
    pub title: String,
    pub href: String,
    pub offset: u32,
    pub page: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChapterMove {
    Stay,
    Reveal { offset: u32 },
    Chapter { index: usize, offset: u32 },
    Page { page: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterStep {
    pub go: ChapterMove,
    pub back: Option<ReadingPlace>,
}

pub fn contents_marks(title: &str, spine: &[String]) -> Vec<ChapterMark> {
    spine
        .iter()
        .map(|href| ChapterMark {
            title: chapter_title(title, spine.len(), href),
            href: href.clone(),
            offset: 0,
            page: 0,
        })
        .collect()
}

/// The PDF outline as contents rows. An empty title is not a row. A row
/// with no page in this file keeps `page` 0, and choosing it stays.
pub fn outline_marks(rows: &[spike_pdf::OutlineMark]) -> Vec<ChapterMark> {
    rows.iter()
        .filter_map(|row| {
            let title = row.title.trim();
            if title.is_empty() {
                return None;
            }
            let depth = row.depth.min(8) as usize;
            let mut labeled = "  ".repeat(depth);
            labeled.push_str(title);
            Some(ChapterMark {
                title: labeled,
                href: String::new(),
                offset: 0,
                page: row.page,
            })
        })
        .collect()
}

/// The contents rows for a PDF, through the unified navigation tree: the native
/// outline with the reader's non-destructive renames and reparents applied, in
/// strict preorder. Any store fault falls back to the plain outline.
pub fn unified_outline_marks(
    book_path: &str,
    store_path: &std::path::Path,
    rows: &[spike_pdf::OutlineMark],
) -> Vec<ChapterMark> {
    use spike_library::navigation::{NavEntryInput, NavigationStore};
    let plain = || outline_marks(rows);
    let inputs: Vec<NavEntryInput> = rows
        .iter()
        .filter(|row| !row.title.trim().is_empty())
        .enumerate()
        .map(|(order, row)| {
            NavEntryInput::outline(
                row.title.trim(),
                row.page,
                order as u32,
                row.depth.min(7) as u8 + 1,
            )
        })
        .collect();
    let Ok(store) = NavigationStore::open(store_path) else {
        return plain();
    };
    let Ok(tree) = store.build_for_book(book_path, &inputs, &[], &[]) else {
        return plain();
    };
    tree.flatten_preorder()
        .into_iter()
        .map(|node| {
            let mut title = "  ".repeat(usize::from(node.level.saturating_sub(1)).min(8));
            title.push_str(&node.title);
            ChapterMark {
                title,
                href: String::new(),
                offset: 0,
                page: node.page,
            }
        })
        .collect()
}

fn chapter_title(title: &str, count: usize, href: &str) -> String {
    if count == 1 && !title.is_empty() {
        return title.to_string();
    }
    href.rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(href)
        .to_string()
}

fn move_toward(here: &ReadingPlace, mark: &ChapterMark, spine: &[String]) -> ChapterMove {
    if mark.href.is_empty() {
        if mark.page >= 1 && mark.page != here.page {
            ChapterMove::Page { page: mark.page }
        } else {
            ChapterMove::Stay
        }
    } else if mark.href == here.href {
        if mark.offset == here.offset {
            ChapterMove::Stay
        } else {
            ChapterMove::Reveal {
                offset: mark.offset,
            }
        }
    } else if let Some(index) = spine.iter().position(|href| href == &mark.href) {
        ChapterMove::Chapter {
            index,
            offset: mark.offset,
        }
    } else {
        ChapterMove::Stay
    }
}

pub fn chapter_jump(
    here: &ReadingPlace,
    marks: &[ChapterMark],
    index: usize,
    spine: &[String],
    back: Option<ReadingPlace>,
) -> ChapterStep {
    let Some(mark) = marks.get(index) else {
        return ChapterStep {
            go: ChapterMove::Stay,
            back,
        };
    };
    let go = move_toward(here, mark, spine);
    if matches!(go, ChapterMove::Stay) {
        return ChapterStep { go, back };
    }
    ChapterStep {
        go,
        back: Some(here.clone()),
    }
}

/// A bookmark or search jump. The return slot is filled once, then kept.
pub fn place_jump(
    here: &ReadingPlace,
    dest: &ReadingPlace,
    spine: &[String],
    back: Option<ReadingPlace>,
) -> ChapterStep {
    let mark = ChapterMark {
        title: String::new(),
        href: dest.href.clone(),
        offset: dest.offset,
        page: dest.page,
    };
    let go = move_toward(here, &mark, spine);
    if matches!(go, ChapterMove::Stay) {
        return ChapterStep { go, back };
    }
    let back = if back.is_none() {
        Some(here.clone())
    } else {
        back
    };
    ChapterStep { go, back }
}

pub fn chapter_return(
    here: &ReadingPlace,
    back: Option<ReadingPlace>,
    spine: &[String],
) -> ChapterStep {
    let Some(place) = back else {
        return ChapterStep {
            go: ChapterMove::Stay,
            back: None,
        };
    };
    let mark = ChapterMark {
        title: String::new(),
        href: place.href.clone(),
        offset: place.offset,
        page: place.page,
    };
    let go = move_toward(here, &mark, spine);
    let already = place.href == here.href && place.offset == here.offset
        || place.href.is_empty() && place.page == here.page;
    let keep_missing = matches!(go, ChapterMove::Stay) && !already;
    let back = if keep_missing { Some(place) } else { None };
    ChapterStep { go, back }
}

/// The stored sentence is the place. A jump that already has an offset for
/// the href on screen is that sentence. A view can change before the
/// sentence does. That view is not a sentence, and it is not the return.
fn shown_place(
    shown_href: &str,
    shown_page: u32,
    saved_href: &str,
    saved_page: u32,
    saved_offset: u32,
    jump_href: &str,
    jump_offset: Option<u32>,
    awaiting: Option<u32>,
) -> ReadingPlace {
    if jump_href == shown_href {
        if let Some(offset) = jump_offset {
            return ReadingPlace {
                href: shown_href.to_string(),
                page: 1,
                offset,
            };
        }
    }
    if !saved_href.is_empty() {
        let offset = if saved_href == shown_href {
            awaiting.unwrap_or(saved_offset)
        } else {
            saved_offset
        };
        return ReadingPlace {
            href: saved_href.to_string(),
            page: saved_page.max(1),
            offset,
        };
    }
    ReadingPlace {
        href: shown_href.to_string(),
        page: shown_page.max(1),
        offset: 0,
    }
}

pub struct NavIn<'a> {
    pub shown_href: &'a str,
    pub shown_page: u32,
    pub saved_href: &'a str,
    pub saved_page: u32,
    pub saved_offset: u32,
    pub jump_href: &'a str,
    pub jump_offset: Option<u32>,
    pub awaiting: Option<u32>,
    pub pending: u32,
    pub back: Option<ReadingPlace>,
    pub marks: &'a [ChapterMark],
    pub spine: &'a [String],
    pub pick: isize,
}

pub struct NavOut {
    pub go: ChapterMove,
    pub back: Option<ReadingPlace>,
    pub pending: u32,
    pub jump_href: String,
    pub jump_offset: Option<u32>,
    pub awaiting: Option<u32>,
    pub saved_href: String,
    pub saved_page: u32,
    pub saved_offset: u32,
    pub record: bool,
}

/// `pickChapter` runs this before reveal or `show_chapter`. A move replaces
/// the open resume. The saved row becomes the place that move requested.
pub fn navigate(nav: NavIn<'_>) -> NavOut {
    let here = shown_place(
        nav.shown_href,
        nav.shown_page,
        nav.saved_href,
        nav.saved_page,
        nav.saved_offset,
        nav.jump_href,
        nav.jump_offset,
        nav.awaiting,
    );
    let back = nav.back.clone();
    let mut step = if nav.pick < 0 {
        chapter_return(&here, back.clone(), nav.spine)
    } else {
        chapter_jump(&here, nav.marks, nav.pick as usize, nav.spine, back.clone())
    };
    // Reveal and Stay compare the stored sentence. They can run only when
    // that sentence is the document on screen. Otherwise the choice loads
    // the chapter it named.
    let chosen = if nav.pick < 0 {
        back.as_ref()
            .map(|place| (place.href.clone(), place.offset))
    } else {
        nav.marks.get(nav.pick as usize).and_then(|mark| {
            if mark.href.is_empty() {
                None
            } else {
                Some((mark.href.clone(), mark.offset))
            }
        })
    };
    if let Some((href, offset)) = chosen {
        if !nav.shown_href.is_empty()
            && spine_key(nav.shown_href) != spine_key(&href)
            && matches!(step.go, ChapterMove::Stay | ChapterMove::Reveal { .. })
        {
            if let Some(index) = spine_pos(nav.spine, &href) {
                step.go = ChapterMove::Chapter { index, offset };
            }
        }
    }
    let pending = if matches!(step.go, ChapterMove::Stay) {
        nav.pending
    } else {
        0
    };
    let saved_href = nav.saved_href.to_string();
    let mut saved_page = nav.saved_page;
    let mut saved_offset = nav.saved_offset;
    let mut jump_href = nav.jump_href.to_string();
    let mut jump_offset = nav.jump_offset;
    let mut awaiting = nav.awaiting;
    let mut record = false;
    match &step.go {
        ChapterMove::Stay => {}
        ChapterMove::Reveal { offset } => {
            let offset = *offset;
            jump_href.clear();
            jump_offset = None;
            awaiting = Some(offset);
            if saved_href != nav.shown_href || saved_offset != offset {
                saved_page = if saved_href == nav.shown_href {
                    saved_page.max(1)
                } else {
                    1
                };
                saved_offset = offset;
                record = true;
            }
        }
        ChapterMove::Chapter { index, offset } => {
            let offset = *offset;
            if let Some(href) = nav.spine.get(*index) {
                jump_href = href.clone();
                jump_offset = Some(offset);
                awaiting = None;
                if saved_href != *href || saved_offset != offset {
                    saved_page = 1;
                    saved_offset = offset;
                    record = true;
                }
            }
        }
        ChapterMove::Page { .. } => {}
    }
    let saved_href = match &step.go {
        ChapterMove::Chapter { index, .. } => nav.spine.get(*index).cloned().unwrap_or(saved_href),
        ChapterMove::Reveal { .. } => nav.shown_href.to_string(),
        _ => saved_href,
    };
    NavOut {
        go: step.go,
        back: step.back,
        pending,
        jump_href,
        jump_offset,
        awaiting,
        saved_href,
        saved_page,
        saved_offset,
        record,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenedPlace {
    pub index: usize,
    pub page: u32,
    pub offset: u32,
}

pub fn opened_place(spine: &[String], href: &str, page: u32, offset: u32) -> OpenedPlace {
    let page = page.max(1);
    if href.is_empty() {
        return OpenedPlace {
            index: 0,
            page,
            offset,
        };
    }
    if let Some(index) = spine.iter().position(|item| item == href) {
        return OpenedPlace {
            index,
            page,
            offset,
        };
    }
    OpenedPlace {
        index: 0,
        page: 1,
        offset: 0,
    }
}

pub fn spine_index(spine: &[String], href: &str) -> usize {
    opened_place(spine, href, 1, 0).index
}

pub fn changed_chapter(stored_href: &str, href: &str) -> bool {
    !href.is_empty() && href != stored_href
}

/// Expose the top PDF jump-back origin as a `ReadingPlace` for UI pills and menus.
pub fn pdf_back_place(stack: &spike_pdf::JumpBackStack) -> Option<ReadingPlace> {
    let origin = stack.peek()?;
    Some(ReadingPlace {
        href: String::new(),
        page: origin.page,
        offset: 0,
    })
}

/// Pop the PDF jump-back stack and produce the corresponding `ChapterMove`.
pub fn pdf_return_step(here_page: u32, stack: &mut spike_pdf::JumpBackStack) -> ChapterMove {
    while let Some(origin) = stack.pop() {
        if origin.page >= 1 && origin.page != here_page {
            return ChapterMove::Page { page: origin.page };
        }
    }
    ChapterMove::Stay
}

#[cfg(test)]
mod unified_outline_tests {
    use super::*;

    #[test]
    fn unified_outline_applies_persisted_rename_without_changing_order() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("nav.sqlite");
        let rows = vec![
            spike_pdf::OutlineMark {
                title: "One".into(),
                page: 1,
                depth: 0,
            },
            spike_pdf::OutlineMark {
                title: "One A".into(),
                page: 2,
                depth: 1,
            },
            spike_pdf::OutlineMark {
                title: "Two".into(),
                page: 5,
                depth: 0,
            },
        ];
        let plain = unified_outline_marks("/b.pdf", &db, &rows);
        assert_eq!(
            plain
                .iter()
                .map(|m| (m.title.as_str(), m.page))
                .collect::<Vec<_>>(),
            vec![("One", 1), ("  One A", 2), ("Two", 5)]
        );
        let key = spike_library::navigation::StableNavKey::from_title(5, "Two", 0);
        spike_library::navigation::NavigationStore::open(&db)
            .unwrap()
            .rename("/b.pdf", &key, "Part Two")
            .unwrap();
        let renamed = unified_outline_marks("/b.pdf", &db, &rows);
        assert_eq!(renamed[2].title, "Part Two");
        assert_eq!(renamed[2].page, 5);
    }
}
