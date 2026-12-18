//! Compact JSON serialization and FIPS 180-4 SHA-256 verification for [`super::PageLayout`].

use super::{BlockKind, LayoutBlock, LayoutError, PageLayout};

pub(super) fn encode_page_layout(layout: &PageLayout) -> String {
    let mut out = String::new();
    out.push_str("{\"page\":");
    out.push_str(&layout.page.to_string());
    out.push_str(",\"fallback_reason\":");
    match &layout.fallback_reason {
        Some(reason) => push_json_string(&mut out, reason),
        None => out.push_str("null"),
    }
    out.push_str(",\"blocks\":[");
    for (idx, block) in layout.blocks.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str("{\"block_id\":");
        push_json_string(&mut out, &block.block_id);
        out.push_str(",\"kind\":");
        push_json_string(&mut out, block.kind.as_str());
        out.push_str(",\"reading_order\":");
        out.push_str(&block.reading_order.to_string());
        out.push_str(",\"norm_rect\":[");
        for (i, v) in block.norm_rect.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("{v:.6}"));
        }
        out.push_str("],\"text\":");
        push_json_string(&mut out, &block.text);
        out.push('}');
    }
    out.push_str("]}");
    out
}

pub(super) fn decode_page_layout(input: &str) -> Result<PageLayout, LayoutError> {
    let mut parser = JsonParser::new(input);
    parser.parse_page_layout()
}

fn push_json_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\n' | b'\r' | b'\t') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn expect_byte(&mut self, expected: u8) -> Result<(), LayoutError> {
        self.skip_ws();
        match self.bytes.get(self.pos) {
            Some(&b) if b == expected => {
                self.pos += 1;
                Ok(())
            }
            _ => Err(LayoutError::InvalidJson(format!(
                "expected '{}' at byte {}",
                expected as char, self.pos
            ))),
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_string(&mut self) -> Result<String, LayoutError> {
        self.expect_byte(b'"')?;
        let mut out = String::new();
        while let Some(&b) = self.bytes.get(self.pos) {
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let Some(&esc) = self.bytes.get(self.pos) else {
                        return Err(LayoutError::InvalidJson("unterminated escape".into()));
                    };
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = self.bytes.get(self.pos..self.pos + 4).ok_or_else(|| {
                                LayoutError::InvalidJson("short unicode escape".into())
                            })?;
                            let hex_str = std::str::from_utf8(hex)
                                .map_err(|_| LayoutError::InvalidJson("invalid utf8".into()))?;
                            let code = u32::from_str_radix(hex_str, 16)
                                .map_err(|_| LayoutError::InvalidJson("bad hex".into()))?;
                            let ch = char::from_u32(code).ok_or_else(|| {
                                LayoutError::InvalidJson("invalid unicode scalar".into())
                            })?;
                            self.pos += 4;
                            out.push(ch);
                        }
                        _ => {
                            return Err(LayoutError::InvalidJson(format!(
                                "unsupported escape '\\{}'",
                                esc as char
                            )))
                        }
                    }
                }
                _ => {
                    let start = self.pos - 1;
                    let ch_len = utf8_char_len(b)?;
                    let slice = self
                        .bytes
                        .get(start..start + ch_len)
                        .ok_or_else(|| LayoutError::InvalidJson("truncated utf8".into()))?;
                    let text = std::str::from_utf8(slice)
                        .map_err(|_| LayoutError::InvalidJson("invalid utf8".into()))?;
                    out.push_str(text);
                    self.pos = start + ch_len;
                }
            }
        }
        Err(LayoutError::InvalidJson("unterminated string".into()))
    }

    fn parse_number_token(&mut self) -> Result<&'a str, LayoutError> {
        self.skip_ws();
        let start = self.pos;
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E') {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(LayoutError::InvalidJson(format!(
                "expected number at byte {}",
                self.pos
            )));
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| LayoutError::InvalidJson("invalid number".into()))
    }

    fn parse_u32(&mut self) -> Result<u32, LayoutError> {
        self.parse_number_token()?
            .parse::<u32>()
            .map_err(|_| LayoutError::InvalidJson("invalid u32".into()))
    }

    fn parse_f32(&mut self) -> Result<f32, LayoutError> {
        self.parse_number_token()?
            .parse::<f32>()
            .map_err(|_| LayoutError::InvalidJson("invalid f32".into()))
    }

    fn parse_null(&mut self) -> Result<(), LayoutError> {
        self.skip_ws();
        if self.bytes.get(self.pos..self.pos + 4) == Some(b"null") {
            self.pos += 4;
            Ok(())
        } else {
            Err(LayoutError::InvalidJson("expected null".into()))
        }
    }

    fn parse_norm_rect(&mut self) -> Result<[f32; 4], LayoutError> {
        self.expect_byte(b'[')?;
        let mut rect = [0.0_f32; 4];
        for (i, slot) in rect.iter_mut().enumerate() {
            if i > 0 {
                self.expect_byte(b',')?;
            }
            *slot = self.parse_f32()?;
        }
        self.expect_byte(b']')?;
        Ok(rect)
    }

    fn parse_block(&mut self) -> Result<LayoutBlock, LayoutError> {
        self.expect_byte(b'{')?;
        let mut block_id = None;
        let mut kind = None;
        let mut reading_order = None;
        let mut norm_rect = None;
        let mut text = None;

        if self.peek() != Some(b'}') {
            loop {
                let key = self.parse_string()?;
                self.expect_byte(b':')?;
                match key.as_str() {
                    "block_id" => block_id = Some(self.parse_string()?),
                    "kind" => {
                        let raw = self.parse_string()?;
                        kind = BlockKind::from_label(&raw);
                        if kind.is_none() {
                            return Err(LayoutError::InvalidJson(format!(
                                "unknown block kind '{raw}'"
                            )));
                        }
                    }
                    "reading_order" => reading_order = Some(self.parse_u32()?),
                    "norm_rect" => norm_rect = Some(self.parse_norm_rect()?),
                    "text" => text = Some(self.parse_string()?),
                    other => {
                        return Err(LayoutError::InvalidJson(format!(
                            "unexpected block field '{other}'"
                        )))
                    }
                }
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b'}') => break,
                    _ => return Err(LayoutError::InvalidJson("expected ',' or '}'".into())),
                }
            }
        }
        self.expect_byte(b'}')?;
        Ok(LayoutBlock {
            block_id: block_id
                .ok_or_else(|| LayoutError::InvalidJson("missing block_id".into()))?,
            kind: kind.ok_or_else(|| LayoutError::InvalidJson("missing kind".into()))?,
            reading_order: reading_order
                .ok_or_else(|| LayoutError::InvalidJson("missing reading_order".into()))?,
            norm_rect: norm_rect
                .ok_or_else(|| LayoutError::InvalidJson("missing norm_rect".into()))?,
            text: text.ok_or_else(|| LayoutError::InvalidJson("missing text".into()))?,
        })
    }

    fn parse_page_layout(&mut self) -> Result<PageLayout, LayoutError> {
        self.expect_byte(b'{')?;
        let mut page = None;
        let mut fallback_reason = None;
        let mut blocks = None;

        if self.peek() != Some(b'}') {
            loop {
                let key = self.parse_string()?;
                self.expect_byte(b':')?;
                match key.as_str() {
                    "page" => page = Some(self.parse_u32()?),
                    "fallback_reason" => {
                        if self.peek() == Some(b'n') {
                            self.parse_null()?;
                            fallback_reason = None;
                        } else {
                            fallback_reason = Some(self.parse_string()?);
                        }
                    }
                    "blocks" => {
                        self.expect_byte(b'[')?;
                        let mut list = Vec::new();
                        if self.peek() != Some(b']') {
                            loop {
                                list.push(self.parse_block()?);
                                match self.peek() {
                                    Some(b',') => self.pos += 1,
                                    Some(b']') => break,
                                    _ => {
                                        return Err(LayoutError::InvalidJson(
                                            "expected ',' or ']'".into(),
                                        ))
                                    }
                                }
                            }
                        }
                        self.expect_byte(b']')?;
                        blocks = Some(list);
                    }
                    other => {
                        return Err(LayoutError::InvalidJson(format!(
                            "unexpected layout field '{other}'"
                        )))
                    }
                }
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b'}') => break,
                    _ => return Err(LayoutError::InvalidJson("expected ',' or '}'".into())),
                }
            }
        }
        self.expect_byte(b'}')?;
        Ok(PageLayout {
            page: page.ok_or_else(|| LayoutError::InvalidJson("missing page".into()))?,
            blocks: blocks.ok_or_else(|| LayoutError::InvalidJson("missing blocks".into()))?,
            fallback_reason,
        })
    }
}

fn utf8_char_len(first: u8) -> Result<usize, LayoutError> {
    if first < 0x80 {
        Ok(1)
    } else if first & 0xE0 == 0xC0 {
        Ok(2)
    } else if first & 0xF0 == 0xE0 {
        Ok(3)
    } else if first & 0xF8 == 0xF0 {
        Ok(4)
    } else {
        Err(LayoutError::InvalidJson("invalid utf8 lead byte".into()))
    }
}

/// Pure-Rust FIPS 180-4 SHA-256 hex digest (zero external dependencies, safe Rust).
#[rustfmt::skip]
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5,
        0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
        0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3,
        0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
        0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc,
        0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
        0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
        0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
        0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13,
        0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
        0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3,
        0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
        0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5,
        0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
        0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208,
        0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
    ];

    let mut state: [u32; 8] = [
        0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a,
        0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let offset = i * 4;
            *word = u32::from_be_bytes([
                chunk[offset],
                chunk[offset + 1],
                chunk[offset + 2],
                chunk[offset + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    let mut hex = String::with_capacity(64);
    for word in state {
        hex.push_str(&format!("{word:08x}"));
    }
    hex
}
