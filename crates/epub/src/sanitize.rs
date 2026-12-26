//! HTML sanitization helpers shared across rendering, Find indexing, and
//! grounded block extraction so all three observe the exact same DOM offsets.

/// Strips untrusted `<script ...>...</script>` elements from EPUB chapter HTML
/// before Slowpage injects its own nonce-authorized runtime scripts or computes
/// body UTF-16 search/citation offsets.
pub fn strip_untrusted_scripts(html: &str) -> String {
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && bytes
                .get(i..i + 7)
                .is_some_and(|head| head.eq_ignore_ascii_case(b"<script"))
            && bytes
                .get(i + 7)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        {
            // Advance past the opening `<script ...>` tag (respecting quotes).
            let mut j = i + 7;
            let mut quote: Option<u8> = None;
            let mut self_closing = false;
            while j < bytes.len() {
                let b = bytes[j];
                if let Some(q) = quote {
                    if b == q {
                        quote = None;
                    }
                } else if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'>' {
                    self_closing = j > i + 7 && bytes[j - 1] == b'/';
                    j += 1;
                    break;
                }
                j += 1;
            }
            if self_closing {
                i = j;
                continue;
            }
            // Skip until matching `</script ...>` or EOF.
            let mut k = j;
            let mut found_close = false;
            while k + 8 <= bytes.len() {
                if bytes[k] == b'<'
                    && bytes[k..k + 9.min(bytes.len() - k)]
                        .get(..9)
                        .is_some_and(|head| head.eq_ignore_ascii_case(b"</script>"))
                {
                    i = k + 9;
                    found_close = true;
                    break;
                }
                if bytes[k] == b'<'
                    && bytes
                        .get(k..k + 8)
                        .is_some_and(|head| head.eq_ignore_ascii_case(b"</script"))
                    && bytes
                        .get(k + 8)
                        .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
                {
                    let mut end = k + 8;
                    while end < bytes.len() && bytes[end] != b'>' {
                        end += 1;
                    }
                    i = (end + 1).min(bytes.len());
                    found_close = true;
                    break;
                }
                k += 1;
            }
            if !found_close {
                i = bytes.len();
            }
            continue;
        }
        let Some(ch) = html[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::strip_untrusted_scripts;
    use crate::dom_text;

    #[test]
    fn stripped_body_script_keeps_dom_text_offset_aligned_at_zero() {
        let html = "<body><script>abcd</script><p>Target</p></body>";
        let sanitized = strip_untrusted_scripts(html);
        assert_eq!(sanitized, "<body><p>Target</p></body>");
        assert_eq!(dom_text(&sanitized), "Target");
    }
}
