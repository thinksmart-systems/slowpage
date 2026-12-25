//! HTML/XHTML entity decoding for chapter text streams.
//!
//! Covers XML core entities, standard typographic punctuation, dashes,
//! spaces, quotes, and common Latin-1 entities, plus decimal and
//! case-insensitive hexadecimal numeric character references. Unknown
//! or malformed references are preserved literally rather than dropped.

pub(super) fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after_amp = &rest[pos + 1..];
        let Some(end) = find_entity_end(after_amp) else {
            out.push('&');
            rest = after_amp;
            continue;
        };
        let name = &after_amp[..end];
        if let Some(ch) = lookup_entity(name) {
            out.push(ch);
            rest = &after_amp[end + 1..];
        } else {
            out.push('&');
            out.push_str(name);
            out.push(';');
            rest = &after_amp[end + 1..];
        }
    }
    out.push_str(rest);
    out
}

fn find_entity_end(after_amp: &str) -> Option<usize> {
    for (idx, ch) in after_amp.char_indices() {
        if idx >= 32 {
            break;
        }
        if ch == ';' {
            return (idx > 0).then_some(idx);
        }
        if ch.is_whitespace() || ch == '&' || ch == '<' {
            return None;
        }
    }
    None
}

fn lookup_entity(name: &str) -> Option<char> {
    if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
        let code = u32::from_str_radix(hex, 16).ok()?;
        return (code != 0).then(|| char::from_u32(code)).flatten();
    }
    if let Some(dec) = name.strip_prefix('#') {
        let code = dec.parse::<u32>().ok()?;
        return (code != 0).then(|| char::from_u32(code)).flatten();
    }
    match name {
        // XML core
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        // Spaces & invisible breaks
        "nbsp" => Some('\u{00A0}'),
        "ensp" => Some('\u{2002}'),
        "emsp" => Some('\u{2003}'),
        "thinsp" => Some('\u{2009}'),
        "hairsp" => Some('\u{200A}'),
        "numsp" => Some('\u{2007}'),
        "puncsp" => Some('\u{2008}'),
        "zwnj" => Some('\u{200C}'),
        "zwj" => Some('\u{200D}'),
        "shy" => Some('\u{00AD}'),
        // Typographic dashes, quotes & punctuation
        "mdash" => Some('\u{2014}'),
        "ndash" => Some('\u{2013}'),
        "hellip" => Some('\u{2026}'),
        "ldquo" => Some('\u{201C}'),
        "rdquo" => Some('\u{201D}'),
        "lsquo" => Some('\u{2018}'),
        "rsquo" => Some('\u{2019}'),
        "sbquo" => Some('\u{201A}'),
        "bdquo" => Some('\u{201E}'),
        "laquo" => Some('\u{00AB}'),
        "raquo" => Some('\u{00BB}'),
        "lsaquo" => Some('\u{2039}'),
        "rsaquo" => Some('\u{203A}'),
        "middot" => Some('\u{00B7}'),
        "bull" => Some('\u{2022}'),
        "dagger" => Some('\u{2020}'),
        "Dagger" => Some('\u{2021}'),
        "sect" => Some('\u{00A7}'),
        "para" => Some('\u{00B6}'),
        "copy" => Some('\u{00A9}'),
        "reg" => Some('\u{00AE}'),
        "trade" => Some('\u{2122}'),
        "iexcl" => Some('\u{00A1}'),
        "iquest" => Some('\u{00BF}'),
        "prime" => Some('\u{2032}'),
        "Prime" => Some('\u{2033}'),
        "permil" => Some('\u{2030}'),
        // Currency, math & symbols
        "cent" => Some('\u{00A2}'),
        "pound" => Some('\u{00A3}'),
        "yen" => Some('\u{00A5}'),
        "euro" => Some('\u{20AC}'),
        "deg" => Some('\u{00B0}'),
        "plusmn" => Some('\u{00B1}'),
        "times" => Some('\u{00D7}'),
        "divide" => Some('\u{00F7}'),
        "minus" => Some('\u{2212}'),
        "frac14" => Some('\u{00BC}'),
        "frac12" => Some('\u{00BD}'),
        "frac34" => Some('\u{00BE}'),
        "sup1" => Some('\u{00B9}'),
        "sup2" => Some('\u{00B2}'),
        "sup3" => Some('\u{00B3}'),
        "le" => Some('\u{2264}'),
        "ge" => Some('\u{2265}'),
        "ne" => Some('\u{2260}'),
        "asymp" => Some('\u{2248}'),
        "infin" => Some('\u{221E}'),
        "larr" => Some('\u{2190}'),
        "uarr" => Some('\u{2191}'),
        "rarr" => Some('\u{2192}'),
        "darr" => Some('\u{2193}'),
        "harr" => Some('\u{2194}'),
        // Common Latin-1 & European letters found in English/French/German books
        "Agrave" => Some('\u{00C0}'),
        "Aacute" => Some('\u{00C1}'),
        "Acirc" => Some('\u{00C2}'),
        "Atilde" => Some('\u{00C3}'),
        "Auml" => Some('\u{00C4}'),
        "Aring" => Some('\u{00C5}'),
        "AElig" => Some('\u{00C6}'),
        "Ccedil" => Some('\u{00C7}'),
        "Egrave" => Some('\u{00C8}'),
        "Eacute" => Some('\u{00C9}'),
        "Ecirc" => Some('\u{00CA}'),
        "Euml" => Some('\u{00CB}'),
        "Igrave" => Some('\u{00CC}'),
        "Iacute" => Some('\u{00CD}'),
        "Icirc" => Some('\u{00CE}'),
        "Iuml" => Some('\u{00CF}'),
        "Ntilde" => Some('\u{00D1}'),
        "Ograve" => Some('\u{00D2}'),
        "Oacute" => Some('\u{00D3}'),
        "Ocirc" => Some('\u{00D4}'),
        "Otilde" => Some('\u{00D5}'),
        "Ouml" => Some('\u{00D6}'),
        "Oslash" => Some('\u{00D8}'),
        "Ugrave" => Some('\u{00D9}'),
        "Uacute" => Some('\u{00DA}'),
        "Ucirc" => Some('\u{00DB}'),
        "Uuml" => Some('\u{00DC}'),
        "OElig" => Some('\u{0152}'),
        "oelig" => Some('\u{0153}'),
        "szlig" => Some('\u{00DF}'),
        "agrave" => Some('\u{00E0}'),
        "aacute" => Some('\u{00E1}'),
        "acirc" => Some('\u{00E2}'),
        "atilde" => Some('\u{00E3}'),
        "auml" => Some('\u{00E4}'),
        "aring" => Some('\u{00E5}'),
        "aelig" => Some('\u{00E6}'),
        "ccedil" => Some('\u{00E7}'),
        "egrave" => Some('\u{00E8}'),
        "eacute" => Some('\u{00E9}'),
        "ecirc" => Some('\u{00EA}'),
        "euml" => Some('\u{00EB}'),
        "igrave" => Some('\u{00EC}'),
        "iacute" => Some('\u{00ED}'),
        "icirc" => Some('\u{00EE}'),
        "iuml" => Some('\u{00EF}'),
        "ntilde" => Some('\u{00F1}'),
        "ograve" => Some('\u{00F2}'),
        "oacute" => Some('\u{00F3}'),
        "ocirc" => Some('\u{00F4}'),
        "otilde" => Some('\u{00F5}'),
        "ouml" => Some('\u{00F6}'),
        "oslash" => Some('\u{00F8}'),
        "ugrave" => Some('\u{00F9}'),
        "uacute" => Some('\u{00FA}'),
        "ucirc" => Some('\u{00FB}'),
        "uuml" => Some('\u{00FC}'),
        "yacute" => Some('\u{00FD}'),
        "yuml" => Some('\u{00FF}'),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_typographic_entities_and_uppercase_hex_without_dropping_unknowns() {
        assert_eq!(
            decode_entities(
                "Wait&mdash;really&ndash;yes&hellip; &ldquo;hi&rdquo; &lsquo;ok&rsquo;"
            ),
            "Wait—really–yes… “hi” ‘ok’"
        );
        assert_eq!(decode_entities("&#X2014;&#x2026;&#8212;"), "—…—");
        assert_eq!(decode_entities("caf&eacute; na&iuml;ve"), "café naïve");
        assert_eq!(
            decode_entities("Salt & Pepper; next"),
            "Salt & Pepper; next"
        );
        assert_eq!(
            decode_entities("keep &unknown; here"),
            "keep &unknown; here"
        );
    }
}
