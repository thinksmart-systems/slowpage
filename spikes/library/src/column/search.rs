#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexKind {
    Chars,
    Utf16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub page: u32,
    pub href: String,
    pub start: u32,
    pub end: u32,
    pub kind: IndexKind,
    pub snippet: String,
}

pub fn hits_in(text: &str, query: &str, page: u32, href: &str, kind: IndexKind) -> Vec<Hit> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let units = |s: &str| match kind {
        IndexKind::Chars => s.chars().count() as u32,
        IndexKind::Utf16 => s.encode_utf16().count() as u32,
    };
    let width = units(query);
    let mut hits = Vec::new();
    let mut from = 0;
    let mut offset = 0;
    for (byte, _) in text.match_indices(query) {
        let start = offset + units(&text[from..byte]);
        let end = start + width;
        from = byte + query.len();
        offset = end;
        hits.push(Hit {
            page,
            href: href.to_string(),
            start,
            end,
            kind,
            snippet: snippet(text, byte, from),
        });
    }
    hits
}

// Bound each side independently. Walking from the match also avoids rescanning
// the whole chapter for every occurrence of a common character.
fn snippet(text: &str, start: usize, end: usize) -> String {
    const CONTEXT: usize = 12;
    let left = text[..start]
        .char_indices()
        .rev()
        .nth(CONTEXT - 1)
        .map_or(0, |(i, _)| i);
    let right = text[end..]
        .char_indices()
        .nth(CONTEXT)
        .map_or(text.len(), |(i, _)| end + i);
    text[left..right].replace(['\n', '\r', '\t'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_keeps_context_local_and_offsets_in_the_requested_units() {
        let line = format!("{}😀信\n😀信{}", "甲".repeat(90), "乙".repeat(90));
        for (kind, first, second, width) in
            [(IndexKind::Chars, 90, 93, 2), (IndexKind::Utf16, 90, 94, 3)]
        {
            let hits = hits_in(&line, " 😀信 ", 4, "四.xhtml", kind);
            assert_eq!(hits.len(), 2);
            assert_eq!((hits[0].start, hits[0].end), (first, first + width));
            assert_eq!((hits[1].start, hits[1].end), (second, second + width));
            assert_eq!(
                hits[1].snippet,
                format!("{}😀信 😀信{}", "甲".repeat(9), "乙".repeat(12))
            );
        }
    }

    #[test]
    fn adjacent_matches_retain_the_whole_phrase_at_both_edges() {
        let hits = hits_in("春天春天", "春天", 1, "", IndexKind::Chars);
        assert_eq!(hits.len(), 2);
        assert_eq!((hits[1].start, hits[1].end), (2, 4));
        assert!(hits.iter().all(|hit| hit.snippet == "春天春天"));
    }
}
