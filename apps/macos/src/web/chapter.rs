use super::*;

/// Handle one scroll-wheel sample while an EPUB page is showing.
/// True means the event was the page gesture and must not also reach the view.
pub fn take_epub_wheel(phase: u64, momentum: u64, dx: f64, dy: f64) -> bool {
    let Some(web) = SWIPE_SHOWN.with(|shown| shown.borrow().clone()) else {
        return false;
    };
    let (page, pages) = web
        .inbox
        .borrow()
        .pages
        .map(|(page, pages)| (page as u32, pages as u32))
        .unwrap_or((0, 0));
    let effect = SESSION.with(|session| {
        crate::visit::offer_while_reading(
            &mut session.borrow_mut().reader.swipe,
            crate::visit::WheelTick {
                finger: crate::visit::finger_bits(phase),
                momentum: momentum != 0,
                dx,
                dy,
            },
            page,
            pages,
            crate::ease::current(),
        )
    });
    if !matches!(effect, crate::visit::WheelMove::Pass) {
        spike_library::column::arm_nav(spike_library::column::NavIntent::Trackpad);
    }
    match effect {
        crate::visit::WheelMove::Pass => false,
        crate::visit::WheelMove::Swallow | crate::visit::WheelMove::Hold => true,
        crate::visit::WheelMove::Follow(offset) => {
            web.follow(offset);
            true
        }
        crate::visit::WheelMove::Commit(delta) => {
            let token =
                SESSION.with(|session| session.borrow().reader.swipe.commit_token().unwrap_or(0));
            web.release_swipe(delta, token);
            true
        }
        crate::visit::WheelMove::Ease(delta) => {
            web.release_swipe(delta, 0);
            true
        }
        crate::visit::WheelMove::Cancel => {
            web.release_swipe(0, 0);
            true
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Arrival {
    First,
    Last,
    Seeking,
}

fn destination(value: &serde_json::Value, index: usize, len: usize) -> Option<(usize, Arrival)> {
    if value["kind"] != "turn" || value["chase"] == true {
        return None;
    }
    let page = value["page"].as_u64()?;
    let pages = value["pages"].as_u64()?;
    match value["edge"].as_str()? {
        "next" if page > 0 && page == pages && index + 1 < len => Some((index + 1, Arrival::First)),
        "prev" if page == 1 && pages > 0 && index > 0 => Some((index - 1, Arrival::Last)),
        _ => None,
    }
}

// Only called after the document, epoch and accepted-place checks in WebHandler.
// A replaced document drops the pending landing in show_chapter.
pub(super) fn turn(slot: &Rc<RefCell<Slot>>, value: &serde_json::Value) -> bool {
    let (to, arrival, inbox) = {
        let held = slot.borrow();
        (
            destination(value, held.shown_index, held.spine.len()),
            held.arrival,
            held.inbox.clone(),
        )
    };
    if let Some((index, landing)) = to {
        let back = reader_back();
        let book_title = inbox.borrow().title.clone();
        let chapter = WebChapter {
            slot: slot.clone(),
            inbox: inbox.clone(),
            declared: None,
            book_title,
        };
        if let Some(href) = chapter.show_chapter(index) {
            open_reader(1, 0, &href, false);
            set_reader_back(back);
            slot.borrow_mut().arrival = Some(landing);
            return true;
        }
    }
    let Some(landing) = arrival else {
        return false;
    };
    if value["kind"] == "turn" && value["arrived"] != true {
        slot.borrow_mut().arrival = None;
        return false;
    }
    if landing == Arrival::Seeking && value["arrived"] != true {
        return false;
    }
    if value["layout"].is_object()
        && (value["layout"]["ready"] != true
            || (landing == Arrival::Last && value["layout"]["tail"] != "done"))
    {
        return false;
    }
    let Some(page) = value["page"].as_u64().filter(|n| *n > 0) else {
        return false;
    };
    let (web, href) = {
        let mut held = slot.borrow_mut();
        held.arrival = (landing == Arrival::Last).then_some(Arrival::Seeking);
        (held.shown_web.clone(), held.shown_href.clone())
    };
    if landing == Arrival::Last {
        eval(&web, "window.spikeSeekLast(true)", inbox, href, false);
    } else {
        let offset = value["sentence"].as_u64().unwrap_or(0) as u32;
        SESSION.with(|session| {
            let session = session.borrow();
            if !session.book.is_empty() {
                if let Err(error) = crate::settings::record_progress(
                    &crate::settings::path(),
                    &session.book,
                    page as u32,
                    None,
                    offset,
                    &href,
                ) {
                    eprintln!("Could not save EPUB chapter: {error}");
                }
            }
        });
        remember_place(&href, page as u32, offset);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_user_turn_at_a_real_boundary_crosses() {
        let mut edge = serde_json::json!({"page":2,"pages":2,"kind":"turn","edge":"next"});
        assert_eq!(destination(&edge, 3, 5), Some((4, Arrival::First)));
        assert_eq!(destination(&edge, 4, 5), None);
        edge["chase"] = true.into();
        assert_eq!(destination(&edge, 3, 5), None);
        edge["chase"] = false.into();
        edge["edge"] = "prev".into();
        assert_eq!(destination(&edge, 3, 5), None);
        edge["page"] = 1.into();
        assert_eq!(destination(&edge, 3, 5), Some((2, Arrival::Last)));
        assert_eq!(destination(&edge, 0, 5), None);
    }
}
