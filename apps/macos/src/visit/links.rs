use super::*;

/// A same-book href. `href` is the spine item. `fragment` has no `#`.
/// `same` means that item is the document on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkDest {
    pub href: String,
    pub fragment: String,
    pub same: bool,
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'%' {
            out.push(bytes[index]);
            index += 1;
            continue;
        }
        if index + 2 >= bytes.len() {
            return None;
        }
        let hi = hex_digit(bytes[index + 1])?;
        let lo = hex_digit(bytes[index + 2])?;
        let byte = (hi << 4) | lo;
        if byte == 0 {
            return None;
        }
        out.push(byte);
        index += 3;
    }
    String::from_utf8(out).ok()
}

fn link_scheme(raw: &str) -> bool {
    if raw.starts_with("//") {
        return true;
    }
    let Some((scheme, _)) = raw.split_once(':') else {
        return false;
    };
    let scheme = scheme.trim();
    !scheme.is_empty()
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '.' || c == '-')
}

pub(crate) fn spine_key(href: &str) -> String {
    let owned = percent_decode(href).unwrap_or_else(|| href.to_string());
    let href = owned.as_str();
    href.split(['#', '?'])
        .next()
        .unwrap_or(href)
        .trim_start_matches('/')
        .to_string()
}

fn clean_link_path(path: &str) -> Option<String> {
    let mut out = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if out.pop().is_none() {
                return None;
            }
            continue;
        }
        if part.contains(':') {
            return None;
        }
        out.push(part);
    }
    if out.is_empty() {
        return None;
    }
    Some(format!("/{}", out.join("/")))
}

fn join_link(shown: &str, rel: &str) -> Option<String> {
    let rel = rel.trim();
    if rel.is_empty() {
        return None;
    }
    let combined = if rel.starts_with('/') {
        rel.to_string()
    } else {
        let base = shown.split(['#', '?']).next().unwrap_or(shown);
        let dir = match base.rfind('/') {
            Some(index) => &base[..=index],
            None => "/",
        };
        format!("{dir}{rel}")
    };
    clean_link_path(&combined)
}

/// Resolve one clicked href against the open spine. A fragment-only href stays
/// on `shown`. `#` is not a spine item. An external scheme, a path that leaves
/// the book, or an unknown spine item is `None`.
pub fn resolve_link(raw: &str, shown: &str, spine: &[String]) -> Option<LinkDest> {
    let decoded = percent_decode(raw.trim())?;
    let raw = decoded.as_str();
    if raw.is_empty() || link_scheme(raw) || raw.contains('\\') || raw.contains('?') {
        return None;
    }
    let (path, fragment) = match raw.split_once('#') {
        Some((path, fragment)) => (path.trim(), fragment.trim()),
        None => (raw, ""),
    };
    if fragment.contains('#') || fragment.contains('/') {
        return None;
    }
    let href = if path.is_empty() {
        if fragment.is_empty() {
            return None;
        }
        shown.to_string()
    } else {
        let joined = join_link(shown, path)?;
        let matched = spine
            .iter()
            .find(|item| spine_key(item) == spine_key(&joined))?;
        matched.clone()
    };
    if !spine.iter().any(|item| spine_key(item) == spine_key(&href)) {
        return None;
    }
    let same = spine_key(&href) == spine_key(shown);
    Some(LinkDest {
        href,
        fragment: fragment.to_string(),
        same,
    })
}

pub(super) fn spine_pos(spine: &[String], href: &str) -> Option<usize> {
    spine
        .iter()
        .position(|item| spine_key(item) == spine_key(href))
}

fn link_mark(href: &str, offset: u32) -> ChapterMark {
    ChapterMark {
        title: String::new(),
        href: href.to_string(),
        offset,
        page: 0,
    }
}

fn link_message(value: &serde_json::Value) -> (&str, u64, bool, Option<u32>) {
    (
        value["raw"].as_str().unwrap_or(""),
        value["load"].as_u64().unwrap_or(u64::MAX),
        value["measured"].as_bool() == Some(true),
        value["offset"].as_u64().map(|offset| offset as u32),
    )
}

fn link_ready(dest: &LinkDest, measured: bool, offset: Option<u32>) -> bool {
    dest.fragment.is_empty() || !dest.same || (measured && offset.is_some())
}

pub(super) fn foreign_document(reader: &Reader, href: &str) -> bool {
    if href.is_empty() || reader.place.href.is_empty() {
        return false;
    }
    let shown = spine_key(href);
    shown != spine_key(&reader.place.href) && shown != spine_key(&reader.jump_href)
}

fn link_matches_pending(reader: &Reader, raw: &str, shown: &str, spine: &[String]) -> bool {
    let Some(pending) = reader.fragment.as_deref() else {
        return false;
    };
    let Some(dest) = resolve_link(raw, shown, spine) else {
        return false;
    };
    dest.fragment == pending && spine_key(&dest.href) == spine_key(&reader.jump_href)
}

/// One `kind: "link"` message. The page measured `offset` with the same
/// character walk as a caret. A cross-chapter fragment carries no offset
/// until the target document measures it. The return place stays on the
/// reader. The file receives the destination sentence only.
/// While that measurement is still waiting, a page message is not a turn
/// and does not write. A click retires it only when the click can move.
/// `auto` is that measurement. A document that is neither the stored
/// sentence nor the jump does not write.
pub fn handle_link_message(
    reader: &mut Reader,
    value: &serde_json::Value,
    shown: &str,
    spine: &[String],
    store: &mut dyn PlaceFile,
) -> Apply {
    let (raw, load, measured, offset) = link_message(value);
    if load != reader.restore_load {
        return apply_idle(false);
    }
    let auto = value["auto"].as_bool() == Some(true);
    if reader.fragment.is_some() {
        if link_matches_pending(reader, raw, shown, spine) {
            return finish_link(reader, raw, measured, offset, shown, spine, store);
        }
        let ready =
            resolve_link(raw, shown, spine).is_some_and(|dest| link_ready(&dest, measured, offset));
        if auto || !ready {
            return apply_idle(false);
        }
        reader.fragment = None;
        reader.jump_href.clear();
        reader.jump_offset = None;
    } else if auto {
        return apply_idle(false);
    }
    let Some(dest) = resolve_link(raw, shown, spine) else {
        return apply_idle(false);
    };
    if !link_ready(&dest, measured, offset) {
        return apply_idle(false);
    }
    let _ = reader.swipe.cancel_release();
    if !dest.fragment.is_empty() && !dest.same {
        reader.fragment = Some(dest.fragment);
        reader.jump_href = dest.href.clone();
        reader.jump_offset = None;
        let Some(index) = spine_pos(spine, &dest.href) else {
            reader.fragment = None;
            reader.jump_href.clear();
            return apply_idle(false);
        };
        return Apply {
            accepted: true,
            paint: false,
            wrote: false,
            reveal: None,
            go: Some(ChapterMove::Chapter { index, offset: 0 }),
        };
    }
    let offset = if dest.fragment.is_empty() {
        0
    } else {
        offset.unwrap_or(0)
    };
    let href = if dest.same {
        shown.to_string()
    } else {
        dest.href
    };
    let mark = link_mark(&href, offset);
    let mut applied = handle_chapter(reader, 0, &[mark], spine, shown, store);
    if matches!(applied.go, Some(ChapterMove::Stay)) {
        return applied;
    }
    reader.fragment = None;
    reveal_shown(reader, &mut applied, &href, shown);
    applied
}

fn reveal_shown(reader: &mut Reader, applied: &mut Apply, target: &str, shown: &str) {
    let Some(ChapterMove::Chapter { offset, .. }) = applied.go else {
        return;
    };
    if spine_key(target) != spine_key(shown) {
        return;
    }
    reader.jump_offset = None;
    reader.awaiting = Some(offset);
    applied.reveal = Some(offset);
    applied.go = Some(ChapterMove::Reveal { offset });
}

fn finish_link(
    reader: &mut Reader,
    raw: &str,
    measured: bool,
    offset: Option<u32>,
    shown: &str,
    spine: &[String],
    store: &mut dyn PlaceFile,
) -> Apply {
    let pending = reader.fragment.clone().unwrap_or_default();
    let Some(dest) = resolve_link(raw, shown, spine) else {
        return apply_idle(false);
    };
    if dest.fragment != pending || spine_key(&dest.href) != spine_key(&reader.jump_href) {
        return apply_idle(false);
    }
    reader.fragment = None;
    if !measured {
        let origin = reader.place.href.clone();
        let origin_offset = reader.place.offset;
        reader.jump_href = origin.clone();
        reader.jump_offset = Some(origin_offset);
        let Some(index) = spine_pos(spine, &origin) else {
            reader.jump_href.clear();
            reader.jump_offset = None;
            return apply_idle(false);
        };
        return Apply {
            accepted: true,
            paint: false,
            wrote: false,
            reveal: None,
            go: Some(ChapterMove::Chapter {
                index,
                offset: origin_offset,
            }),
        };
    }
    let Some(offset) = offset else {
        reader.fragment = Some(pending);
        return apply_idle(false);
    };
    let target = dest.href.clone();
    let mark = link_mark(&target, offset);
    let origin = reader.place.href.clone();
    let mut applied = handle_chapter(reader, 0, &[mark], spine, &origin, store);
    if !applied.accepted {
        return applied;
    }
    reveal_shown(reader, &mut applied, &target, shown);
    reader.fragment = None;
    applied
}

pub use spike_pdf::{JumpBackStack, JumpOrigin};

/// Record an internal PDF link jump on the headless jump-back stack.
///
/// Suppressed when `dest_page` is already on the same visible page.
pub fn pdf_record_link_jump(
    stack: &mut JumpBackStack,
    from_page: u32,
    scroll_y: Option<f64>,
    dest_page: u32,
    visible_pages: &[u32],
) -> bool {
    stack.record_jump(
        JumpOrigin {
            page: from_page,
            scroll_y,
        },
        dest_page,
        visible_pages,
    )
}

/// Auto-dismiss top back-stack entries when the user scrolls or turns back to
/// their origin page.
pub fn pdf_sync_back_stack(
    stack: &mut JumpBackStack,
    current_page: u32,
    visible_pages: &[u32],
) -> bool {
    stack.on_page_changed(current_page, visible_pages)
}
