use super::*;

pub(super) struct Rec {
    pub(super) ch: char,
    pub(super) node: u32,
    pub(super) offset: u32,
    pub(super) size: f32,
    pub(super) italic: bool,
    pub(super) weight: u16,
    pub(super) small_caps: bool,
    pub(super) cjk: bool,
    pub(super) space: bool,
    pub(super) forced: bool,
    pub(super) font: u8,
    pub(super) gid: u32,
    pub(super) advance: f32,
    pub(super) x_offset: f32,
    pub(super) dy: f32,
}

pub(super) fn shape_block(
    faces: &Faces,
    block: &Block,
    cjk_book: bool,
    bold_word_starts: bool,
) -> Vec<Rec> {
    let mut recs = Vec::new();
    let mut pending_space = false;
    for chunk in &block.chunks {
        match chunk {
            Chunk::Break => {
                pending_space = false;
                recs.push(marker(&block.paint, true));
            }
            Chunk::Text(piece) => {
                let mut chars = piece.text.chars().enumerate();
                while let Some((offset, ch)) = chars.next() {
                    // Plain-text conversions keep two em spaces after a newline
                    // for paragraphs. Do not split ordinary hard-wrapped lines.
                    if cjk_book
                        && ch == '\n'
                        && !recs.is_empty()
                        && chars.clone().take(2).map(|(_, c)| c).eq(['　', '　'])
                    {
                        pending_space = false;
                        if recs.last().is_some_and(|r: &Rec| r.ch == '\u{e4c2}') {
                            recs.pop();
                        }
                        let mut boundary = marker(&piece.paint, true);
                        boundary.ch = '\u{2029}';
                        recs.push(boundary);
                        chars.nth(1);
                        continue;
                    }
                    let offset = offset as u32;
                    if ch == '\u{00A0}' {
                        flush_space(&mut recs, &mut pending_space, false);
                        let mut rec = marker(&piece.paint, false);
                        rec.node = piece.node;
                        rec.offset = offset;
                        rec.ch = ch;
                        rec.space = true;
                        recs.push(rec);
                    } else if ch.is_whitespace() {
                        pending_space = !recs.is_empty();
                    } else {
                        let cjk = cjk_char(ch, cjk_book);
                        flush_space(&mut recs, &mut pending_space, cjk);
                        let dy = if piece.paint.sup {
                            -(block.paint.size * 0.34)
                        } else {
                            0.0
                        };
                        recs.push(Rec {
                            ch,
                            node: piece.node,
                            offset,
                            size: piece.paint.size,
                            italic: piece.paint.italic,
                            weight: piece.paint.weight,
                            small_caps: piece.paint.small_caps,
                            cjk,
                            space: false,
                            forced: false,
                            font: if cjk {
                                2
                            } else if piece.paint.italic {
                                1
                            } else {
                                0
                            },
                            gid: 0,
                            advance: piece.paint.size * 0.5,
                            x_offset: 0.0,
                            dy,
                        });
                    }
                }
            }
        }
    }
    while recs.last().is_some_and(|rec| rec.space) {
        recs.pop();
    }
    punctuation::tie_ambiguous_quotes(&mut recs);
    if bold_word_starts {
        mark_bold_prefixes(&mut recs);
    }
    assign_glyphs(faces, &mut recs, cjk_book);
    recs
}

fn mark_bold_prefixes(recs: &mut [Rec]) {
    let text: String = recs.iter().map(|rec| rec.ch).collect();
    let mut at = Vec::with_capacity(recs.len());
    let mut byte = 0usize;
    for rec in recs.iter() {
        at.push(byte);
        byte += rec.ch.len_utf8();
    }
    for span in spike_bold_word_starts::words(&text) {
        let run = span.run();
        let count = spike_bold_word_starts::bold_prefix_len(run);
        let Some(start) = at.iter().position(|offset| *offset == span.at()) else {
            continue;
        };
        if recs[start].cjk {
            continue;
        }
        let mut marked = 0usize;
        let mut index = start;
        while index < recs.len() && marked < count {
            if recs[index].cjk {
                break;
            }
            // A publisher-bold letter stays on its own face and still uses up
            // one place in bold_prefix_len. The count does not start over.
            if recs[index].weight < 650 {
                recs[index].font = if recs[index].italic {
                    BOLD_ITALIC_FACE
                } else {
                    BOLD_FACE
                };
            }
            marked += 1;
            index += 1;
        }
    }
}

fn marker(paint: &Paint, forced: bool) -> Rec {
    Rec {
        ch: if forced { '\n' } else { ' ' },
        node: 0,
        offset: 0,
        size: paint.size,
        italic: false,
        weight: 400,
        small_caps: false,
        cjk: false,
        space: !forced,
        forced,
        font: 0,
        gid: 0,
        advance: paint.size * 0.25,
        x_offset: 0.0,
        dy: 0.0,
    }
}

fn flush_space(recs: &mut Vec<Rec>, pending: &mut bool, next_cjk: bool) {
    if !*pending {
        return;
    }
    *pending = false;
    let prev_cjk = recs
        .iter()
        .rev()
        .find(|rec| !rec.space && !rec.forced)
        .map(|rec| rec.cjk);
    let keep = match prev_cjk {
        Some(false) if !next_cjk => true,
        Some(true) if next_cjk => false,
        Some(_) => true,
        None => false,
    };
    if keep {
        let size = recs.last().map(|rec| rec.size).unwrap_or(22.0);
        recs.push(Rec {
            ch: ' ',
            node: recs.last().map(|rec| rec.node).unwrap_or(0),
            offset: 0,
            size,
            italic: false,
            weight: 400,
            small_caps: false,
            cjk: false,
            space: true,
            forced: false,
            font: 0,
            gid: 0,
            advance: size * 0.25,
            x_offset: 0.0,
            dy: 0.0,
        });
    }
}

fn assign_glyphs(faces: &Faces, recs: &mut [Rec], cjk_book: bool) {
    let mut i = 0;
    while i < recs.len() {
        if recs[i].space || recs[i].forced {
            i += 1;
            continue;
        }
        let font = recs[i].font;
        let size = recs[i].size;
        let italic = recs[i].italic;
        let weight = recs[i].weight;
        let small_caps = recs[i].small_caps;
        let start = i;
        i += 1;
        while i < recs.len()
            && !recs[i].space
            && !recs[i].forced
            && recs[i].font == font
            && (recs[i].size - size).abs() < 0.1
            && recs[i].italic == italic
            && recs[i].weight == weight
            && recs[i].small_caps == small_caps
        {
            i += 1;
        }
        let text: String = recs[start..i].iter().map(|rec| rec.ch).collect();
        let prefix = font == BOLD_FACE || font == BOLD_ITALIC_FACE;
        let shaped = faces.shape(
            &text,
            &ShapeOpts {
                italic: italic || font == BOLD_ITALIC_FACE,
                cjk: font == 2,
                bold: prefix,
                size,
                weight,
                small_caps,
                oldstyle: !cjk_book && font != 2 && !prefix,
            },
        );
        // A ligature is one glyph whose cluster is the first source character.
        // The other characters in that cluster keep no advance of their own.
        for rec in &mut recs[start..i] {
            rec.gid = 0;
            rec.advance = 0.0;
            rec.x_offset = 0.0;
        }
        for glyph in shaped {
            if glyph.char_index >= i - start {
                continue;
            }
            let rec = &mut recs[start + glyph.char_index];
            if rec.gid == 0 {
                rec.gid = glyph.gid;
                rec.advance = glyph.advance;
                rec.x_offset = glyph.x_offset;
            } else {
                rec.advance += glyph.advance;
            }
        }
    }
}

pub(super) fn split_forced(recs: &[Rec]) -> Vec<(&[Rec], bool, bool)> {
    let mut indent = true;
    let mut out = Vec::new();
    let mut start = 0;
    for (i, rec) in recs.iter().enumerate() {
        if rec.forced {
            let paragraph = rec.ch == '\u{2029}';
            out.push((&recs[start..i], indent, paragraph));
            indent = paragraph;
            start = i + 1;
        }
    }
    out.push((&recs[start..], indent, false));
    out
}
