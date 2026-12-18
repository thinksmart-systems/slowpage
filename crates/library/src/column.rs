//! Bookmarks and in-book search for one open book.
//!
//! The margin column has three modes. The page frame is not one of them.
//! Bookmarks live in the same SQLite file as notes. A search walks units the
//! caller feeds one at a time. A keystroke does not scan the book.

mod find;
mod marks;
mod search;

pub use find::*;
pub use marks::*;
pub use search::{hits_in, Hit, IndexKind};

use crate::margin::CardKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Notes,
    Marks,
    Find,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Searching,
    Done,
    Incomplete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub href: String,
    pub page: u32,
    pub offset: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub id: i64,
    pub book: String,
    pub page: u32,
    pub href: String,
    pub offset: u32,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeatKind {
    New,
    Card { note_id: i64, kind: CardKind },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorSeat {
    pub book: String,
    pub page: u32,
    pub href: String,
    pub kind: SeatKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Find {
    pub draft: String,
    pub query: String,
    pub composing: bool,
    pub generation: u64,
    pub hits: Vec<Hit>,
    pub index: Option<usize>,
    pub phase: Phase,
    pub seen: u32,
    pub total: u32,
    pub text_units: u32,
    pub empty_units: u32,
    pub failed_units: u32,
    pub pending: bool,
    /// The reading place the automatic landing is still owed against.
    /// A scan does not retarget this after the reader moves.
    pub origin: Place,
    /// Navigation epoch caught when this search began to owe a landing.
    /// A newer epoch means the reader has started a move, even when the
    /// place report still shows the origin.
    pub nav: u64,
    pub navigated: bool,
    pub seat: Option<EditorSeat>,
    pub focus: u64,
}

impl Default for Find {
    fn default() -> Self {
        Self {
            draft: String::new(),
            query: String::new(),
            composing: false,
            generation: 0,
            hits: Vec::new(),
            index: None,
            phase: Phase::Idle,
            seen: 0,
            total: 0,
            text_units: 0,
            empty_units: 0,
            failed_units: 0,
            pending: false,
            origin: Place {
                href: String::new(),
                page: 0,
                offset: 0,
            },
            nav: 0,
            navigated: false,
            seat: None,
            focus: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub mode: Mode,
    pub mode_before: Mode,
    pub book: String,
    /// Spine hrefs in document order. Empty for a PDF, whose page number is
    /// already the document unit.
    pub order: Vec<String>,
    pub marks: Vec<Bookmark>,
    pub undo: Option<Bookmark>,
    pub undo_until: u64,
    pub find: Find,
}

impl Default for Column {
    fn default() -> Self {
        Self {
            mode: Mode::Notes,
            mode_before: Mode::Notes,
            book: String::new(),
            order: Vec::new(),
            marks: Vec::new(),
            undo: None,
            undo_until: 0,
            find: Find::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindLine {
    pub text: String,
    pub retry: bool,
}

#[cfg(test)]
mod tests_nav;
#[cfg(test)]
mod tests_session;
