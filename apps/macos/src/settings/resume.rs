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
                    && row.page == super::store::StoredPage::from_raw(p.page)
                    && row.href == p.href
                    && row.offset == p.offset
            })
        })
        .filter(|p| !is_contents(&p.text))
        .take(3)
        .collect()
}

pub(crate) fn save(
    path: &Path,
    book: &str,
    place: &ReadingPlace,
    text: String,
) -> Result<(), String> {
    if book.is_empty() || place.page == 0 {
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
    if row.page != super::store::StoredPage::from_raw(place.page)
        || row.offset != place.offset
        || row.href != place.href
    {
        return Ok(());
    }
    if text.trim().is_empty() || is_contents(&text) {
        // Supersede a previously saved TOC at this exact position, without
        // clearing the reading history or moving the reader to a new book.
        let before = store.passages.len();
        store.passages.retain(|p| p.path != book);
        return if before != store.passages.len() {
            write_settings(path, &store)
        } else {
            Ok(())
        };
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

// Older saves, WebKit and PDF can have only flattened text. Require
// repeated section labels without prose, not just the word "contents".
fn is_contents(text: &str) -> bool {
    let text = text.trim();
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if matches!(compact.as_str(), "目录" | "目錄")
        || text.eq_ignore_ascii_case("contents")
        || text.eq_ignore_ascii_case("table of contents")
    {
        return true;
    }
    let heading = compact.starts_with("目录") || compact.starts_with("目錄");
    let cjk = compact
        .split('第')
        .skip(1)
        .filter(|part| {
            let rest = part.trim_start_matches(|c: char| {
                c.is_ascii_digit() || "零〇一二三四五六七八九十百千两兩".contains(c)
            });
            rest.len() < part.len() && rest.starts_with(['章', '篇', '部', '卷', '节', '節', '回'])
        })
        .count();
    let lower = text.to_ascii_lowercase();
    let english = lower.starts_with("table of contents") || lower.starts_with("contents ");
    let mut words = lower.split_whitespace().peekable();
    let mut labels = 0;
    let mut numbered_periods = 0;
    while let Some(word) = words.next() {
        if matches!(word, "chapter" | "part" | "section")
            && words.peek().is_some_and(|s| {
                let n = s.trim_end_matches(['.', ':']);
                !n.is_empty()
                    && n.chars()
                        .all(|c| c.is_ascii_digit() || "ivxlcdm".contains(c))
            })
        {
            labels += 1;
            if words.peek().is_some_and(|n| n.ends_with('.')) {
                numbered_periods += 1;
            }
        }
    }
    let leaders = text.matches("...").count() >= 2 || text.matches("……").count() >= 2;
    let prose = text.contains(['。', '！', '？', '!', '?'])
        || text.matches(". ").count() > numbered_periods && !leaders;
    (!prose && (cjk >= 3 || labels >= 3 || (heading || english) && (cjk + labels > 0 || leaders)))
        || (leaders
            && text
                .split_whitespace()
                .filter(|s| s.parse::<u32>().is_ok())
                .count()
                >= 2)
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
    fn flattened_contents_are_not_passages() {
        for toc in [
            "译 序 序 言 第一篇 阅读的层次 第一章 阅读的活力与艺术 第二章 阅读的层次 第三章 阅读的第一个层次",
            "目 录",
            "目 錄 第 1 章 初見",
            "Chapter 1. London Chapter 2. Paris Chapter 3. Rome",
            "Contents Chapter I London Chapter II Paris",
            "Introduction .... 3 Methods .... 14",
        ] {
            assert!(is_contents(toc), "{toc}");
        }
        for body in [
            "第一章 夜雨",
            "在第一章、第二章和第三章里，我们讨论过这个问题。",
            "Contents of the letter were lost.",
            "Chapter 2 A fresh start",
        ] {
            assert!(!is_contents(body), "{body}");
        }
    }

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
    fn legacy_contents_and_new_empty_excerpts_keep_history_and_other_books() {
        let file = std::env::temp_dir().join(format!("resume-toc-{}.json", std::process::id()));
        std::fs::write(&file, "{}").unwrap();
        let here = ReadingPlace {
            page: 2,
            offset: 8,
            href: "part.xhtml".into(),
        };
        for book in ["body", "toc"] {
            super::super::record_progress(&file, book, 2, None, 8, &here.href).unwrap();
            save(&file, book, &here, "A saved sentence.".into()).unwrap();
        }
        let mut legacy = read_settings(&file);
        legacy.passages[0].text = "第一篇 阅读 第一章 目录 第二章 精读".into();
        write_settings(&file, &legacy).unwrap();
        assert_eq!(load(&file), legacy.passages[1..]);
        save(&file, "toc", &here, String::new()).unwrap();
        assert_eq!(read_settings(&file).passages, legacy.passages[1..]);
        assert_eq!(super::super::load_history(&file)[0].offset, 8);
        std::fs::remove_file(&file).unwrap();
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
