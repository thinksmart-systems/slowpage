//! Linux/Omarchy reading place, jump-back origin, and excerpt session state.
use std::sync::{Mutex, OnceLock};

use crate::visit::ReadingPlace;

struct SessionState {
    place: ReadingPlace,
    back: Option<ReadingPlace>,
    excerpt: String,
    book: String,
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            place: ReadingPlace {
                href: String::new(),
                page: 0,
                offset: 0,
            },
            back: None,
            excerpt: String::new(),
            book: String::new(),
        }
    }
}

fn state() -> std::sync::MutexGuard<'static, SessionState> {
    static STATE: OnceLock<Mutex<SessionState>> = OnceLock::new();
    STATE
        .get_or_init(|| Mutex::new(SessionState::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub fn mark_process_start() {}

pub fn set_book(path: &str) {
    state().book = path.to_string();
}

pub fn remember_place(href: &str, page: u32, offset: u32) {
    let mut s = state();
    s.place = ReadingPlace {
        href: href.to_string(),
        page,
        offset,
    };
}

pub fn reader_place() -> ReadingPlace {
    state().place.clone()
}

pub fn reader_back() -> Option<ReadingPlace> {
    state().back.clone()
}

pub fn set_reader_back(back: Option<ReadingPlace>) {
    state().back = back;
}

pub fn reader_has_back() -> bool {
    state().back.is_some()
}

pub fn record_pdf_goto(from_page: u32, dest_page: u32) {
    let here = ReadingPlace {
        href: String::new(),
        page: from_page,
        offset: 0,
    };
    let dest = ReadingPlace {
        href: String::new(),
        page: dest_page,
        offset: 0,
    };
    let step = crate::visit::place_jump(&here, &dest, &[], reader_back());
    set_reader_back(step.back);
}

pub fn reading_excerpt() -> String {
    state().excerpt.clone()
}

pub fn set_reading_excerpt(excerpt: &str) {
    state().excerpt = excerpt.to_string();
}
