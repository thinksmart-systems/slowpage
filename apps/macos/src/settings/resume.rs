//! Resume excerpts belong to a saved place. Never use a note, a search hit
//! or another chapter as a substitute for the printed text.
use super::{read_settings, write_settings};
use crate::visit::ReadingPlace;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Passage {
    pub path: String,
    pub page: u32,
    pub offset: u32,
    pub href: String,
    pub text: String,
}

pub(crate) fn load(path: &Path) -> Vec<Passage> {
    let store = read_settings(path);
    let history = store.history.unwrap_or_default();
    store
        .passages
        .into_iter()
        .filter(|p| {
            history.iter().any(|row| {
                row.path == p.path
                    && row.page == p.page
                    && row.href == p.href
                    && row.offset == p.offset
            })
        })
        .take(3)
        .collect()
}

pub(crate) fn save(
    path: &Path,
    book: &str,
    place: &ReadingPlace,
    text: String,
) -> Result<(), String> {
    if text.is_empty() || book.is_empty() || place.page == 0 {
        return Ok(());
    }
    let mut store = read_settings(path);
    let Some(row) = store
        .history
        .as_ref()
        .and_then(|rows| rows.iter().find(|row| row.path == book))
    else {
        return Ok(());
    };
    if row.page != place.page || row.offset != place.offset || row.href != place.href {
        return Ok(());
    }
    let passage = Passage {
        path: book.into(),
        page: place.page,
        href: place.href.clone(),
        offset: place.offset,
        text,
    };
    if store.passages.first() == Some(&passage) {
        return Ok(());
    }
    store.passages.retain(|p| p.path != book);
    store.passages.insert(0, passage);
    store.passages.truncate(3);
    write_settings(path, &store)
}

// WebKit anchors count UTF-16 code units. The native typesetter counts
// Unicode scalars. Keep the start of the saved line, with no broken surrogate.
pub(crate) fn passage(text: &str, offset: u32, utf16: bool) -> String {
    let mut remaining = offset;
    let Some((at, _)) = text.char_indices().find(|(_, ch)| {
        let n = if utf16 { ch.len_utf16() as u32 } else { 1 };
        if remaining < n {
            return true;
        }
        remaining -= n;
        false
    }) else {
        return String::new();
    };
    let mut out = String::new();
    let mut units = 0;
    let mut space = false;
    let mut end = 0;
    let mut chars = text[at..].chars().peekable();
    while let Some(ch) = chars.next() {
        if ch.is_whitespace() || ch.is_control() {
            // A hard wrap in an EPUB or a PDF need not be a paragraph end.
            if ch == '\n' && units >= 88 && end > 0 {
                out.truncate(end);
                break;
            }
            space = !out.is_empty();
            continue;
        }
        if space && !"。，、：；？！）》」』”’".contains(ch) {
            out.push(' ');
        }
        space = false;
        out.push(ch);
        units += if ch.is_ascii() { 1 } else { 2 };
        let stop = "。！？!?".contains(ch)
            || (ch == '.'
                && chars
                    .peek()
                    .is_none_or(|next| !next.is_ascii_alphanumeric()));
        if stop && units >= 58 {
            while let Some(closer) = chars.next_if(|c| "”’」』）》\"')".contains(*c)) {
                out.push(closer);
            }
            end = out.len();
            if units >= 134 {
                break;
            }
        }
        if units >= 238 {
            if end > 0 {
                out.truncate(end);
            } else {
                if ch.is_ascii_alphanumeric() {
                    if let Some(i) = out.rfind(' ') {
                        if i > 110 {
                            out.truncate(i);
                        }
                    }
                }
                out.push('…');
            }
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_engines_resume_after_the_same_astral_character() {
        let text = "一😀\n 此处  接着读。";
        assert_eq!(passage(text, 2, false), "此处 接着读。");
        assert_eq!(passage(text, 3, true), "此处 接着读。");
        assert_eq!(passage(text, 200, true), "");
        assert!(passage(&"句子。".repeat(100), 0, true).ends_with('。'));
    }
    #[test]
    fn wrapped_text_ends_with_the_whole_sentence_including_its_closing_quote() {
        let sentence = format!("“{}。”", "春雨".repeat(18));
        let wrapped = format!(
            "{}下一句还没有说完，\n后半句。",
            sentence.replace('。', " 。")
        );
        assert_eq!(passage(&wrapped, 0, false), sentence);
        assert_eq!(passage(&wrapped, 0, true), sentence);
        let long = format!("{}3.14米。", "长".repeat(70));
        assert_eq!(passage(&long, 0, false), long);
    }
    #[test]
    fn no_excerpt_at_a_different_place_or_after_clear() {
        let file = std::env::temp_dir().join(format!("resume-place-{}.json", std::process::id()));
        std::fs::write(&file, "{}").expect("seed");
        let here = ReadingPlace {
            page: 4,
            offset: 12,
            href: "a.xhtml".into(),
        };
        for book in ["a", "b", "c", "d"] {
            super::super::record_progress(&file, book, 4, None, 12, "a.xhtml").expect("progress");
            save(&file, book, &here, "saved line".into()).expect("store");
        }
        assert_eq!(load(&file).len(), 3);
        super::super::record_progress(&file, "d", 4, None, 12, "b.xhtml").expect("chapter");
        save(&file, "d", &here, "late".into()).expect("old");
        assert_eq!(load(&file).len(), 2);
        super::super::clear_history(&file).expect("clear");
        assert!(read_settings(&file).passages.is_empty());
    }
}

pub(crate) fn finish(path: &Path, book: &str, done: bool) -> Result<(), String> {
    let mut store = read_settings(path);
    let Some(row) = store
        .history
        .as_mut()
        .and_then(|rows| rows.iter_mut().find(|row| row.path == book))
    else {
        return Err("No reading history for this book".into());
    };
    row.finished = done;
    write_settings(path, &store)
}
#[test]
fn explicit_finish_survives_turns_and_can_be_undone() {
    let path = std::env::temp_dir().join(format!("finish-{}.json", std::process::id()));
    std::fs::write(&path, "{}").expect("seed");
    super::record_progress(&path, "a", 1, Some(1), 5, "one").expect("save");
    assert!(!super::load_history(&path)[0].finished);
    finish(&path, "a", true).expect("finish");
    super::record_progress(&path, "a", 2, Some(4), 20, "two").expect("save");
    assert!(super::load_history(&path)[0].finished);
    finish(&path, "a", false).expect("undo");
    assert!(!super::load_history(&path)[0].finished);
    assert_eq!(super::load_history(&path)[0].offset, 20);
}

#[cfg(test)]
mod journeys;
