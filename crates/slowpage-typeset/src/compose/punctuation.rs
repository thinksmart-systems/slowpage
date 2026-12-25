use crate::face::CJK_BOLD_FACE;
use crate::types::PlacedGlyph;

const OPEN: &str = "「『（〈《【〔〖〘〚“‘";
const CLOSE: &str = "」』）〉》】〕〗〙〛”’。、，．！？；：｡､";
const CLOSE_BRACKET: &str = "」』）〉》】〕〗〙〛";

pub(super) fn is_cjk_font(font: u16) -> bool {
    font == 2 || font == u16::from(CJK_BOLD_FACE)
}

pub(super) fn is_ambiguous_quote(ch: char) -> bool {
    matches!(ch, '\u{2018}' | '\u{2019}' | '\u{201C}' | '\u{201D}')
}

pub(super) fn is_ambiguous_punct(ch: char) -> bool {
    matches!(ch, '\u{2014}' | '\u{2026}' | '\u{00B7}')
}

pub(super) fn cjk_char(ch: char, cjk_book: bool) -> bool {
    if is_ambiguous_quote(ch) || is_ambiguous_punct(ch) {
        return false;
    }
    if is_open(ch) || is_close(ch) {
        return cjk_book;
    }
    matches!(ch,
        '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}'
    )
}

pub(super) fn is_open(ch: char) -> bool {
    OPEN.contains(ch)
}

pub(super) fn is_close(ch: char) -> bool {
    CLOSE.contains(ch)
}

pub(super) fn is_close_bracket(ch: char) -> bool {
    CLOSE_BRACKET.contains(ch)
}

impl PlacedGlyph {
    /// Opening brackets occupy the right half of a full-width glyph. The leading
    /// half-em is already handled by the line breaker, including at a line start.
    /// Keep selection and caret geometry in the visible half-em cell.
    pub fn ink_x(&self) -> f32 {
        if is_cjk_font(self.font.0) && is_open(self.ch) && !is_ambiguous_quote(self.ch) {
            self.x - self.size * 0.5 * self.x_scale
        } else {
            self.x
        }
    }
}

// The trailing half-em of a CJK closing mark is spacing, even when
// justification or hanging punctuation moves the next insertion point.
pub(super) fn selection_advance(glyph: &PlacedGlyph) -> f32 {
    if is_cjk_font(glyph.font.0) && is_close(glyph.ch) && !is_ambiguous_quote(glyph.ch) {
        glyph.advance.min(glyph.size * 0.5 * glyph.x_scale)
    } else {
        glyph.advance
    }
}

use super::Rec;

pub(super) fn tie_ambiguous_quotes(recs: &mut [Rec]) {
    for i in 0..recs.len() {
        if recs[i].space
            || recs[i].forced
            || (!is_ambiguous_quote(recs[i].ch) && !is_ambiguous_punct(recs[i].ch))
        {
            continue;
        }
        if neighbor_is_cjk(recs, i, false) || neighbor_is_cjk(recs, i, true) {
            recs[i].cjk = true;
            if recs[i].font != CJK_BOLD_FACE {
                recs[i].font = 2;
            }
        }
    }
}

fn neighbor_is_cjk(recs: &[Rec], index: usize, forward: bool) -> bool {
    let mut cursor = index;
    loop {
        if forward {
            cursor += 1;
            if cursor >= recs.len() {
                return false;
            }
        } else if cursor == 0 {
            return false;
        } else {
            cursor -= 1;
        }
        if recs[cursor].space
            || recs[cursor].forced
            || is_ambiguous_quote(recs[cursor].ch)
            || is_ambiguous_punct(recs[cursor].ch)
        {
            continue;
        }
        return recs[cursor].cjk;
    }
}
