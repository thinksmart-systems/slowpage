use crate::types::PlacedGlyph;

const OPEN: &str = "「『（〈《【〔〖〘〚“‘";
const CLOSE: &str = "」』）〉》】〕〗〙〛”’。、，．！？；：｡､";

pub(super) fn is_ambiguous_quote(ch: char) -> bool {
    matches!(ch, '\u{2018}' | '\u{2019}' | '\u{201C}' | '\u{201D}')
}

pub(super) fn cjk_char(ch: char, cjk_book: bool) -> bool {
    if is_ambiguous_quote(ch) {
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

impl PlacedGlyph {
    /// Opening brackets occupy the right half of a full-width glyph. The leading
    /// half-em is already handled by the line breaker, including at a line start.
    /// Keep selection and caret geometry in the visible half-em cell.
    pub fn ink_x(&self) -> f32 {
        if self.font.0 == 2 && is_open(self.ch) && !is_ambiguous_quote(self.ch) {
            self.x - self.size * 0.5 * self.x_scale
        } else {
            self.x
        }
    }
}

// The trailing half-em of a CJK closing mark is spacing, even when
// justification or hanging punctuation moves the next insertion point.
pub(super) fn selection_advance(glyph: &PlacedGlyph) -> f32 {
    if glyph.font.0 == 2 && is_close(glyph.ch) && !is_ambiguous_quote(glyph.ch) {
        glyph.advance.min(glyph.size * 0.5 * glyph.x_scale)
    } else {
        glyph.advance
    }
}
