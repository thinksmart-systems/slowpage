use super::*;

pub(super) struct Session {
    pub(super) reader: crate::visit::Reader,
    pub(super) book: String,
}

thread_local! {
    pub(super) static SWIPE_SHOWN: RefCell<Option<WebChapter>> = const { RefCell::new(None) };
    pub(super) static SESSION: RefCell<Session> = RefCell::new(Session {
        reader: crate::visit::Reader::default(),
        book: String::new(),
    });
}

/// The open book. EPUB writes use this path; a PDF page does not.
pub fn set_book(book: &str) {
    SESSION.with(|session| session.borrow_mut().book = book.to_string());
}

pub fn reader_has_back() -> bool {
    SESSION.with(|session| session.borrow().reader.back.is_some())
}

pub fn reader_place() -> crate::visit::ReadingPlace {
    SESSION.with(|session| session.borrow().reader.place.clone())
}

/// The typeset view has no page script. Contents and jumps still read this place.
pub fn remember_place(href: &str, page: u32, offset: u32) {
    SESSION.with(|session| {
        let place = &mut session.borrow_mut().reader.place;
        place.href = href.to_string();
        place.page = page.max(1);
        place.offset = offset;
    });
}

thread_local! {
    static READING_EXCERPT: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn set_reading_excerpt(text: &str) {
    READING_EXCERPT.with(|excerpt| {
        let mut slot = excerpt.borrow_mut();
        if *slot != text {
            *slot = text.to_string();
        }
    });
}

pub fn reading_excerpt() -> String {
    READING_EXCERPT.with(|excerpt| excerpt.borrow().clone())
}

pub fn reader_back() -> Option<crate::visit::ReadingPlace> {
    SESSION.with(|session| session.borrow().reader.back.clone())
}

pub fn set_reader_back(back: Option<crate::visit::ReadingPlace>) {
    SESSION.with(|session| session.borrow_mut().reader.back = back);
}

/// A same-file PDF GoTo uses the contents return. A bookmark or a search
/// jump that already filled the slot stays. The same page does not record one.
pub fn record_pdf_goto(here: u32, dest: u32) {
    let here_place = crate::visit::ReadingPlace {
        href: String::new(),
        page: here,
        offset: 0,
    };
    let dest_place = crate::visit::ReadingPlace {
        href: String::new(),
        page: dest,
        offset: 0,
    };
    let step = crate::visit::place_jump(&here_place, &dest_place, &[], reader_back());
    set_reader_back(step.back);
}

pub fn arm_jump(href: &str, offset: u32) {
    SESSION.with(|session| {
        let reader = &mut session.borrow_mut().reader;
        reader.jump_href = href.to_string();
        reader.jump_offset = Some(offset);
    });
}

thread_local! {
    pub(super) static FIND_BOOT: RefCell<String> = RefCell::new("[]".to_string());
}

pub fn set_find_boot(ranges_json: &str) {
    let ranges = if ranges_json.trim().is_empty() {
        "[]".to_string()
    } else {
        ranges_json.to_string()
    };
    FIND_BOOT.with(|slot| *slot.borrow_mut() = ranges);
}

/// One parse, one apply, one settings write. The inbox is not consulted.
pub fn handle_script(value: &serde_json::Value, href: &str) -> crate::visit::Apply {
    SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let book = session.book.clone();
        let path = crate::settings::path();
        let mut store = crate::settings::SettingsBook {
            file: &path,
            book: &book,
        };
        crate::visit::handle_page(&mut session.reader, value, href, &mut store)
    })
}

pub fn turn_chapter(
    pick: isize,
    marks: &[crate::visit::ChapterMark],
    spine: &[String],
    href: &str,
) -> crate::visit::Apply {
    SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let book = session.book.clone();
        let path = crate::settings::path();
        let mut store = crate::settings::SettingsBook {
            file: &path,
            book: &book,
        };
        crate::visit::handle_chapter(&mut session.reader, pick, marks, spine, href, &mut store)
    })
}

pub fn open_reader(page: u32, offset: u32, href: &str, caret: bool) {
    SESSION.with(|session| {
        crate::visit::open_place(&mut session.borrow_mut().reader, page, offset, href, caret);
    });
}

pub fn reader_walk() -> Option<u32> {
    SESSION.with(|session| session.borrow().reader.walk)
}

/// The spike launcher's `SPIKE_AT`. The saved row stays the opened page.
pub fn prime_walk(page: u32) {
    SESSION.with(|session| {
        session.borrow_mut().reader.walk = crate::visit::resume_walk(page, 0);
    });
}

/// A restore eval the page refused. One shot, so the next poll can run.
pub fn take_turn_declined(inbox: &RefCell<Inbox>) -> bool {
    let mut inbox = inbox.borrow_mut();
    let declined = inbox.turn_declined;
    inbox.turn_declined = false;
    declined
}

/// One poll of the reader's walk. Reaching the column clears it.
/// A caret read in flight does not chase and does not clear the walk.
pub fn poll_reader_walk(shown: u32, pages: u32, turning: bool) -> bool {
    SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let polled = crate::visit::poll_anchored(&mut session.reader, shown, pages, turning);
        polled.command.is_some()
    })
}

pub fn note_figure(id: Option<String>) {
    SESSION.with(|session| {
        crate::visit::remember_figure(&mut session.borrow_mut().reader, id);
    });
}

pub fn reader_figure() -> Option<String> {
    SESSION.with(|session| session.borrow().reader.figure.clone())
}

pub fn layout_frame(tick: crate::visit::FrameTick) -> crate::visit::DrawPlan {
    SESSION.with(|session| crate::visit::layout_frame(&mut session.borrow_mut().reader, tick))
}

pub fn take_reader_reveal() -> Option<u32> {
    SESSION.with(|session| crate::visit::take_reveal(&mut session.borrow_mut().reader))
}

/// The EPUB chapter the scroll monitor may move. A different chapter or no
/// chapter drops a gesture that was still on the previous page.
pub fn show_swipe_target(next: Option<WebChapter>) {
    let changed = SWIPE_SHOWN.with(|shown| match (shown.borrow().as_ref(), next.as_ref()) {
        (None, None) => false,
        (Some(old), Some(new)) => !Rc::ptr_eq(&old.slot, &new.slot) || old.href() != new.href(),
        _ => true,
    });
    if changed {
        cancel_swipe();
    }
    SWIPE_SHOWN.with(|shown| *shown.borrow_mut() = next);
}

/// Clear a live follow so a later finger-up cannot turn. Returns whether a
/// finger was actually down. A finger-up glide stays up: a key queues behind it.
pub fn abandon_swipe() -> bool {
    let live = SESSION.with(|session| session.borrow_mut().reader.swipe.abandon());
    if live {
        if let Some(web) = SWIPE_SHOWN.with(|shown| shown.borrow().clone()) {
            web.drop_swipe();
        }
    }
    live
}

/// Drop a follow or the finger-up glide. A chapter, reveal, return, resize,
/// reopen, or another book uses this. The glide must not seek or post later.
pub fn cancel_swipe() -> bool {
    let drop =
        SESSION.with(|session| crate::visit::retire_restore(&mut session.borrow_mut().reader));
    if let Some(web) = SWIPE_SHOWN.with(|shown| shown.borrow().clone()) {
        web.drop_swipe();
    }
    drop
}

pub fn cancel_placed_page() {
    SESSION.with(|session| {
        let _ = crate::visit::cancel_placed_page(&mut session.borrow_mut().reader);
    });
    if let Some(web) = SWIPE_SHOWN.with(|shown| shown.borrow().clone()) {
        web.drop_swipe();
    }
}

pub(super) fn reset_restore_epoch(doc: u64) {
    SESSION.with(|session| {
        crate::visit::claim_loaded_document(&mut session.borrow_mut().reader, doc);
    });
}
