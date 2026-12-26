//! CSS subset parser, specificity cascade, and declaration application.

use super::{Align, Paint};

pub(super) struct Rule {
    pub(super) selectors: Vec<Selector>,
    pub(super) decls: Vec<(String, String)>,
}

pub(super) struct Selector {
    pub(super) parts: Vec<Simple>,
    pub(super) specificity: (u16, u16, u16),
}

pub(super) struct Simple {
    pub(super) comb: Comb,
    pub(super) tag: Option<String>,
    pub(super) classes: Vec<String>,
    pub(super) id: Option<String>,
    pub(super) first_child: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Comb {
    Start,
    Descendant,
    Child,
    Adjacent,
}

pub(super) struct Anc {
    pub(super) tag: String,
    pub(super) class: String,
    pub(super) id: String,
    pub(super) prev: String,
}

pub(super) fn parse_css(css: &str) -> Vec<Rule> {
    let mut rules = Vec::new();
    let bytes = css.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if i < bytes.len() && bytes[i] == b'@' {
            while i < bytes.len() && bytes[i] != b';' && bytes[i] != b'{' {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'{' {
                let mut depth = 1;
                i += 1;
                while i < bytes.len() && depth > 0 {
                    if bytes[i] == b'{' {
                        depth += 1;
                    } else if bytes[i] == b'}' {
                        depth -= 1;
                    }
                    i += 1;
                }
            } else if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i] != b'{' {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let selector_text = css[start..i].trim();
        i += 1;
        let body_start = i;
        while i < bytes.len() && bytes[i] != b'}' {
            i += 1;
        }
        let body = if i <= css.len() {
            &css[body_start..i]
        } else {
            ""
        };
        if i < bytes.len() {
            i += 1;
        }
        let decls = parse_decls(body);
        if decls.is_empty() {
            continue;
        }
        let mut selectors = Vec::new();
        for part in split_selectors(selector_text) {
            if let Some(sel) = parse_selector(part.trim()) {
                selectors.push(sel);
            }
        }
        if !selectors.is_empty() {
            rules.push(Rule { selectors, decls });
        }
    }
    rules
}

fn split_selectors(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut depth = 0;
    for (i, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = (depth - 1).max(0),
            ',' if depth == 0 => {
                out.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

fn parse_selector(text: &str) -> Option<Selector> {
    if text.is_empty() || text.contains('[') || text.contains('~') {
        return None;
    }
    let mut parts = Vec::new();
    let mut rest = text.trim();
    let mut comb = Comb::Start;
    let mut spec_id = 0u16;
    let mut spec_class = 0u16;
    let mut spec_tag = 0u16;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if !parts.is_empty() {
            if let Some(stripped) = rest.strip_prefix('>') {
                comb = Comb::Child;
                rest = stripped.trim_start();
            } else if let Some(stripped) = rest.strip_prefix('+') {
                comb = Comb::Adjacent;
                rest = stripped.trim_start();
            } else {
                comb = Comb::Descendant;
            }
        }
        let end = rest.find([' ', '>', '+']).unwrap_or(rest.len());
        let token = &rest[..end];
        if token.is_empty() {
            return None;
        }
        let (base_token, first_child) = if let Some((base, pseudo)) = token.split_once(':') {
            if pseudo.eq_ignore_ascii_case("first-child") {
                spec_class = spec_class.saturating_add(1);
                (base, true)
            } else {
                // Unknown pseudo-class or pseudo-element: skip selector safely.
                return None;
            }
        } else {
            (token, false)
        };
        let mut tag = None;
        let mut classes = Vec::new();
        let mut id = None;
        let mut buf = String::new();
        let mut mode = 't';
        for ch in base_token.chars().chain(std::iter::once('\0')) {
            if ch == '.' || ch == '#' || ch == '\0' {
                if !buf.is_empty() {
                    match mode {
                        't' if buf != "*" => {
                            tag = Some(buf.to_ascii_lowercase());
                            spec_tag = spec_tag.saturating_add(1);
                        }
                        'c' => {
                            classes.push(buf.clone());
                            spec_class = spec_class.saturating_add(1);
                        }
                        'i' => {
                            id = Some(buf.clone());
                            spec_id = spec_id.saturating_add(1);
                        }
                        _ => {}
                    }
                    buf.clear();
                }
                mode = match ch {
                    '.' => 'c',
                    '#' => 'i',
                    _ => mode,
                };
            } else {
                buf.push(ch);
            }
        }
        parts.push(Simple {
            comb,
            tag,
            classes,
            id,
            first_child,
        });
        rest = &rest[end..];
        comb = Comb::Descendant;
    }
    if parts.is_empty() {
        None
    } else {
        Some(Selector {
            parts,
            specificity: (spec_id, spec_class, spec_tag),
        })
    }
}

pub(super) fn parse_decls(body: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for piece in body.split(';') {
        let Some((name, value)) = piece.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim().trim_matches('"').to_string();
        if name.is_empty() || value.is_empty() {
            continue;
        }
        if name.starts_with('-') || name == "adobe-hyphenate" {
            continue;
        }
        out.push((name, value));
    }
    out
}

type Specificity = (u16, u16, u16);

struct MatchedRule<'a> {
    spec: Specificity,
    order: usize,
    decls: &'a [(String, String)],
}

pub(super) fn matching_decls(rules: &[Rule], chain: &[Anc]) -> Vec<(String, String)> {
    let mut matched: Vec<MatchedRule<'_>> = Vec::new();
    for (order, rule) in rules.iter().enumerate() {
        let mut best_spec: Option<Specificity> = None;
        for sel in &rule.selectors {
            if selector_matches(sel, chain) {
                best_spec = Some(match best_spec {
                    Some(prev) => prev.max(sel.specificity),
                    None => sel.specificity,
                });
            }
        }
        if let Some(spec) = best_spec {
            matched.push(MatchedRule {
                spec,
                order,
                decls: &rule.decls,
            });
        }
    }
    matched.sort_by_key(|rule| (rule.spec, rule.order));
    let mut out = Vec::new();
    for rule in matched {
        out.extend(rule.decls.iter().cloned());
    }
    out
}

fn selector_matches(sel: &Selector, chain: &[Anc]) -> bool {
    if chain.is_empty() || sel.parts.is_empty() {
        return false;
    }
    let mut index = chain.len() - 1;
    let mut part_i = sel.parts.len() - 1;
    if !simple_matches(&sel.parts[part_i], &chain[index]) {
        return false;
    }
    while part_i > 0 {
        let relation = sel.parts[part_i].comb;
        part_i -= 1;
        let part = &sel.parts[part_i];
        match relation {
            Comb::Child => {
                if index == 0 || !simple_matches(part, &chain[index - 1]) {
                    return false;
                }
                index -= 1;
            }
            Comb::Adjacent => {
                if part.tag.as_deref() != Some(chain[index].prev.as_str()) {
                    return false;
                }
            }
            Comb::Descendant => {
                let mut found = false;
                while index > 0 {
                    index -= 1;
                    if simple_matches(part, &chain[index]) {
                        found = true;
                        break;
                    }
                }
                if !found {
                    return false;
                }
            }
            Comb::Start => return false,
        }
    }
    true
}

fn simple_matches(part: &Simple, anc: &Anc) -> bool {
    if part.first_child && !anc.prev.is_empty() {
        return false;
    }
    if let Some(tag) = &part.tag {
        if tag != &anc.tag {
            return false;
        }
    }
    if let Some(id) = &part.id {
        if id != &anc.id {
            return false;
        }
    }
    for class in &part.classes {
        if !anc.class.split_whitespace().any(|item| item == class) {
            return false;
        }
    }
    true
}

pub(super) fn apply_decl(paint: &mut Paint, name: &str, value: &str, parent_size: f32) {
    let value = value.split('!').next().unwrap_or(value).trim();
    match name {
        "font-size" => {
            if let Some(size) = length_px(value, parent_size, parent_size) {
                if size >= 1.0 && paint.size > 0.0 {
                    paint.leading = paint.leading / paint.size * size;
                    if !paint.indent_set {
                        paint.indent = paint.indent / paint.size * size;
                    }
                    paint.size = size;
                    paint.size_set = true;
                }
            }
        }
        "line-height" => {
            if value == "normal" {
                return;
            }
            if let Ok(num) = value.parse::<f32>() {
                if num.is_finite() && num > 0.0 {
                    paint.leading = paint.size * num;
                    paint.leading_set = true;
                }
            } else if let Some(px) = length_px(value, paint.size, paint.size) {
                if px > 0.0 {
                    paint.leading = px;
                    paint.leading_set = true;
                }
            }
        }
        "text-indent" => {
            if let Some(px) = length_px(value, paint.size, paint.size) {
                paint.indent = px.max(0.0);
                paint.indent_set = true;
            }
        }
        "text-align" => {
            paint.align = match value {
                "left" | "start" => Align::Left,
                "center" => Align::Center,
                "right" | "end" => Align::Right,
                "justify" => Align::Justify,
                _ => paint.align,
            };
            paint.align_set = true;
        }
        "font-style" => paint.italic = value == "italic" || value == "oblique",
        "font-weight" => {
            paint.weight = if value == "bold" || value.parse::<u16>().unwrap_or(0) >= 600 {
                700
            } else {
                400
            };
        }
        "font-variant" | "font-variant-caps" => {
            paint.small_caps = value.contains("small-caps");
        }
        "hyphens" => {
            paint.hyphens = value != "none" && value != "manual";
            paint.hyphens_set = true;
        }
        "hanging-punctuation" => {
            paint.hanging = value != "none" && !value.is_empty();
            paint.hanging_set = true;
        }
        "margin-top" => {
            if let Some(px) = length_px(value, paint.size, paint.size) {
                paint.margin_top = px.max(0.0);
            }
        }
        "margin-bottom" => {
            if let Some(px) = length_px(value, paint.size, paint.size) {
                paint.margin_bottom = px.max(0.0);
            }
        }
        "margin-left" => {
            if let Some(px) = length_px(value, paint.size, paint.size) {
                paint.margin_left = px.max(0.0);
            }
        }
        "margin-right" => {
            if let Some(px) = length_px(value, paint.size, paint.size) {
                paint.margin_right = px.max(0.0);
            }
        }
        "margin" => {
            let parts: Vec<&str> = value.split_whitespace().collect();
            let px_at = |i: usize| {
                parts
                    .get(i)
                    .and_then(|s| length_px(s, paint.size, paint.size))
                    .map(|v| v.max(0.0))
            };
            match parts.len() {
                1 => {
                    if let Some(all) = px_at(0) {
                        paint.margin_top = all;
                        paint.margin_right = all;
                        paint.margin_bottom = all;
                        paint.margin_left = all;
                    }
                }
                2 => {
                    if let Some(tb) = px_at(0) {
                        paint.margin_top = tb;
                        paint.margin_bottom = tb;
                    }
                    if let Some(lr) = px_at(1) {
                        paint.margin_left = lr;
                        paint.margin_right = lr;
                    }
                }
                3 => {
                    if let Some(t) = px_at(0) {
                        paint.margin_top = t;
                    }
                    if let Some(lr) = px_at(1) {
                        paint.margin_left = lr;
                        paint.margin_right = lr;
                    }
                    if let Some(b) = px_at(2) {
                        paint.margin_bottom = b;
                    }
                }
                4.. => {
                    if let Some(t) = px_at(0) {
                        paint.margin_top = t;
                    }
                    if let Some(r) = px_at(1) {
                        paint.margin_right = r;
                    }
                    if let Some(b) = px_at(2) {
                        paint.margin_bottom = b;
                    }
                    if let Some(l) = px_at(3) {
                        paint.margin_left = l;
                    }
                }
                _ => {}
            }
        }
        "display" => {}
        _ => {}
    }
}

pub(super) fn length_px(value: &str, em: f32, parent: f32) -> Option<f32> {
    let value = value.trim();
    if value == "0" {
        return Some(0.0);
    }
    let finite = |v: f32| v.is_finite().then_some(v);
    if let Some(num) = value.strip_suffix("px") {
        return num.trim().parse::<f32>().ok().and_then(finite);
    }
    if let Some(num) = value.strip_suffix("rem") {
        return num
            .trim()
            .parse::<f32>()
            .ok()
            .and_then(|n| finite(n * parent));
    }
    if let Some(num) = value.strip_suffix("em") {
        return num.trim().parse::<f32>().ok().and_then(|n| finite(n * em));
    }
    if let Some(num) = value.strip_suffix('%') {
        return num
            .trim()
            .parse::<f32>()
            .ok()
            .and_then(|n| finite(n / 100.0 * parent));
    }
    None
}

pub(super) fn harvest_style(xhtml: &str, out: &mut String) {
    let lower = xhtml.to_ascii_lowercase();
    let mut from = 0;
    while let Some(rel) = lower[from..].find("<style") {
        let start = from + rel;
        let Some(open) = xhtml[start..].find('>') else {
            break;
        };
        let body = start + open + 1;
        let Some(close) = lower[body..].find("</style>") else {
            break;
        };
        out.push_str(&xhtml[body..body + close]);
        out.push('\n');
        from = body + close + 8;
    }
}
