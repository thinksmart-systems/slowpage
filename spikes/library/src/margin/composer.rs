//! Margin note composer, in-card editor/reply state machine, and IME composition handling.

use std::path::Path;

use super::{drafts, Fingerprint, NewNote, Notes, Passage, Visible};

/// The reader who typed the note. There is no account on this save.
pub const LOCAL_AUTHOR: &str = "读者";

pub const NOTICE_BLANK: &str = "先写一句笔记";
pub const NOTICE_SELECT: &str = "先选中原文";
pub const NOTICE_STALE: &str = "选区已经换了";
pub const NOTICE_KEPT: &str = "未能保存，草稿仍在此，未丢失";
pub const NOTICE_HELD: &str = "输入框里还有字，新建草稿仍在";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteField {
    pub body: String,
    pub composing: bool,
    pub passage: Option<Passage>,
    pub fingerprint: Option<Fingerprint>,
    pub notice: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReturnKind {
    Key,
    Blur,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsaved {
    Composing,
    Blank,
    Unselected,
    Stale,
    Duplicate,
}

impl Unsaved {
    pub fn notice(self) -> Option<&'static str> {
        match self {
            Unsaved::Composing | Unsaved::Duplicate => None,
            Unsaved::Blank => Some(NOTICE_BLANK),
            Unsaved::Unselected => Some(NOTICE_SELECT),
            Unsaved::Stale => Some(NOTICE_STALE),
        }
    }
}

pub enum Submit {
    Saved { id: i64, fingerprint: Fingerprint },
    Kept { hold: Unsaved },
    Failed { notice: String },
}

/// A keystroke replaces the draft. The last save no longer applies to it.
pub fn note_typed(field: &NoteField, text: &str) -> NoteField {
    if field.body == text {
        return field.clone();
    }
    NoteField {
        body: text.to_string(),
        fingerprint: None,
        notice: String::new(),
        ..field.clone()
    }
}

pub fn prepare_save(
    draft: &str,
    passage: Option<&Passage>,
    visible: &Visible,
    last: Option<&Fingerprint>,
    composing: bool,
) -> Result<NewNote, Unsaved> {
    if composing {
        return Err(Unsaved::Composing);
    }
    let Some(passage) = passage else {
        return Err(Unsaved::Unselected);
    };
    if visible.moving
        || passage.book != visible.book.book
        || passage.gen != visible.book.gen
        || passage.page != visible.page
        || passage.spine != visible.spine
    {
        return Err(Unsaved::Stale);
    }
    let body = draft.trim();
    if body.is_empty() {
        return Err(Unsaved::Blank);
    }
    let fingerprint = Fingerprint {
        book: passage.book.clone(),
        page: passage.page,
        start: passage.start,
        end: passage.end,
        body: body.to_string(),
    };
    // A second Return with no new keystrokes matches this and does not write.
    // Typing the same words clears it in `note_typed` and saves again.
    if last.is_some_and(|saved| saved == &fingerprint) {
        return Err(Unsaved::Duplicate);
    }
    Ok(NewNote {
        book: passage.book.clone(),
        page: passage.page,
        spine: passage.spine.clone(),
        start: passage.start,
        end: passage.end,
        passage: passage.text.clone(),
        body: body.to_string(),
        author: LOCAL_AUTHOR.into(),
        quads: passage.quads.clone(),
        text_right: passage.text_right,
    })
}

pub fn submit_note(
    path: &Path,
    draft: &str,
    passage: Option<&Passage>,
    visible: &Visible,
    last: Option<&Fingerprint>,
    composing: bool,
) -> Submit {
    let note = match prepare_save(draft, passage, visible, last, composing) {
        Ok(note) => note,
        Err(hold) => return Submit::Kept { hold },
    };
    match Notes::open(path).and_then(|notes| notes.insert(&note)) {
        Ok(id) => {
            super::record_undo(
                note.book.clone(),
                super::UndoEntry::InsertedNote {
                    id,
                    expected_body: note.body.clone(),
                },
            );
            Submit::Saved {
                id,
                fingerprint: Fingerprint {
                    book: note.book,
                    page: note.page,
                    start: note.start,
                    end: note.end,
                    body: note.body,
                },
            }
        }
        Err(notice) => Submit::Failed { notice },
    }
}

pub fn on_return(
    kind: ReturnKind,
    field: &NoteField,
    submitted: &str,
    visible: &Visible,
    path: &Path,
) -> NoteField {
    if kind == ReturnKind::Blur {
        return field.clone();
    }
    let mut next = field.clone();
    match submit_note(
        path,
        submitted,
        field.passage.as_ref(),
        visible,
        field.fingerprint.as_ref(),
        field.composing,
    ) {
        Submit::Saved { fingerprint, .. } => {
            next.body.clear();
            next.notice.clear();
            next.fingerprint = Some(fingerprint);
        }
        Submit::Kept {
            hold: Unsaved::Duplicate | Unsaved::Composing,
        } => {}
        Submit::Kept { hold } => {
            next.body = submitted.to_string();
            if let Some(text) = hold.notice() {
                next.notice = text.to_string();
            }
        }
        Submit::Failed { notice } => {
            next.body = submitted.to_string();
            next.notice = notice;
        }
    }
    next
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Edit,
    Reply,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardKey {
    pub book: String,
    pub note_id: i64,
    pub kind: CardKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardDraft {
    pub key: CardKey,
    pub body: String,
    pub composing: bool,
    pub notice: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Face {
    #[default]
    New,
    Card(CardKey),
}

/// One margin writer. `New` is the bottom field. `Card` is the only other
/// input, and the bottom field is not live while it is open. `parked` is the
/// new-note draft stashed on entry. It is not loaded again until `restore_new`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarginInk {
    pub other_books: std::collections::BTreeMap<String, (String, Option<String>)>,
    pub face: Face,
    pub new_note: NoteField,
    pub parked: Option<NoteField>,
    pub drafts: Vec<CardDraft>,
    pub focus_new: u64,
    pub place_book: String,
    pub place_spine: String,
    pub place_page: u32,
}

impl MarginInk {
    pub fn notice_line(&self) -> String {
        match &self.face {
            Face::Card(key) => self
                .drafts
                .iter()
                .find(|draft| &draft.key == key)
                .map(|draft| draft.notice.clone())
                .unwrap_or_default(),
            Face::New => self.new_note.notice.clone(),
        }
    }

    pub fn draft(&self, key: &CardKey) -> Option<&CardDraft> {
        self.drafts.iter().find(|draft| &draft.key == key)
    }
}

fn draft_at(drafts: &[CardDraft], key: &CardKey) -> Option<usize> {
    drafts.iter().position(|draft| &draft.key == key)
}

fn clear_new_body(field: &mut NoteField) {
    field.body.clear();
    field.composing = false;
    field.notice.clear();
    field.fingerprint = None;
}

/// Open a card editor. An existing draft for this note and kind continues.
/// The live new-note text is stashed once. A stash already held stays.
/// A second live draft stays in the field, and the card editor still opens.
pub fn begin_card(ink: &MarginInk, key: CardKey, seed: &str) -> MarginInk {
    if matches!(&ink.face, Face::Card(current) if current == &key) {
        return ink.clone();
    }
    let mut next = ink.clone();
    if let Face::Card(previous) = next.face.clone() {
        end_composition(&mut next.drafts, &previous);
    }
    if matches!(next.face, Face::New) && !next.new_note.body.trim().is_empty() {
        let held = next
            .parked
            .as_ref()
            .is_some_and(|parked| !parked.body.trim().is_empty());
        if held {
            next.new_note.composing = false;
        } else {
            let mut parked = next.new_note.clone();
            parked.composing = false;
            next.parked = Some(parked);
            clear_new_body(&mut next.new_note);
        }
    } else if matches!(next.face, Face::New) {
        clear_new_body(&mut next.new_note);
    }
    if draft_at(&next.drafts, &key).is_none() {
        next.drafts.push(CardDraft {
            key: key.clone(),
            body: seed.to_string(),
            composing: false,
            notice: String::new(),
        });
    }
    next.face = Face::Card(key);
    next
}

/// Leave the card editor without dropping its draft. A later open of that note continues.
pub fn park_card(ink: &MarginInk) -> MarginInk {
    if !matches!(ink.face, Face::Card(_)) {
        return ink.clone();
    }
    let mut next = ink.clone();
    if let Face::Card(key) = next.face.clone() {
        end_composition(&mut next.drafts, &key);
    }
    next.face = Face::New;
    next
}

fn end_composition(drafts: &mut [CardDraft], key: &CardKey) {
    if let Some(index) = draft_at(drafts, key) {
        drafts[index].composing = false;
    }
}

/// Esc and 取消 drop this card draft and write nothing.
pub fn cancel_card(ink: &MarginInk, key: &CardKey) -> MarginInk {
    if !matches!(&ink.face, Face::Card(current) if current == key) {
        return ink.clone();
    }
    let mut next = ink.clone();
    next.drafts.retain(|draft| &draft.key != key);
    next.face = Face::New;
    next
}

/// Put the stashed new-note draft back and ask the field to take focus.
/// Text already in the field stays. The notice says why the stash did not replace it.
pub fn restore_new(ink: &MarginInk) -> MarginInk {
    if !matches!(ink.face, Face::New) {
        return ink.clone();
    }
    if !ink.new_note.body.trim().is_empty() {
        let waiting = ink
            .parked
            .as_ref()
            .is_some_and(|parked| !parked.body.trim().is_empty());
        if waiting && ink.new_note.notice != NOTICE_HELD {
            let mut next = ink.clone();
            next.new_note.notice = NOTICE_HELD.to_string();
            return next;
        }
        return ink.clone();
    }
    let Some(parked) = ink.parked.clone() else {
        return ink.clone();
    };
    let mut next = ink.clone();
    next.new_note = parked;
    next.parked = None;
    next.focus_new = next.focus_new.saturating_add(1);
    next
}

/// A page, chapter, or book change leaves the card editor without writing.
/// The draft stays under its original note and book.
pub fn retarget(ink: &MarginInk, book: &str, spine: &str, page: u32) -> MarginInk {
    if ink.place_book == book && ink.place_spine == spine && ink.place_page == page {
        return ink.clone();
    }
    let mut next = ink.clone();
    let had_place = !ink.place_book.is_empty() || ink.place_page != 0;
    if had_place && matches!(next.face, Face::Card(_)) {
        if let Face::Card(key) = next.face.clone() {
            end_composition(&mut next.drafts, &key);
        }
        next.face = Face::New;
    }
    if had_place && ink.place_book != book {
        drafts::switch_book(&mut next, book);
    }
    next.place_book = book.to_string();
    next.place_spine = spine.to_string();
    next.place_page = page;
    next
}

pub fn type_new(ink: &MarginInk, text: &str) -> MarginInk {
    if !matches!(ink.face, Face::New) {
        return ink.clone();
    }
    let mut next = ink.clone();
    next.new_note = note_typed(&ink.new_note, text);
    next
}

/// The margin inputs left the tree. An open composition ends. The text stays.
pub fn release_composition(ink: &MarginInk) -> MarginInk {
    let mut next = ink.clone();
    let mut changed = false;
    if next.new_note.composing {
        next.new_note.composing = false;
        changed = true;
    }
    if let Some(parked) = next.parked.as_mut() {
        if parked.composing {
            parked.composing = false;
            changed = true;
        }
    }
    for draft in &mut next.drafts {
        if draft.composing {
            draft.composing = false;
            changed = true;
        }
    }
    if changed {
        next
    } else {
        ink.clone()
    }
}

pub fn compose_new(ink: &MarginInk, composing: bool) -> MarginInk {
    if !composing {
        let mut next = ink.clone();
        let mut changed = false;
        if next.new_note.composing {
            next.new_note.composing = false;
            changed = true;
        }
        if let Some(parked) = next.parked.as_mut() {
            if parked.composing {
                parked.composing = false;
                changed = true;
            }
        }
        return if changed { next } else { ink.clone() };
    }
    if !matches!(ink.face, Face::New) || ink.new_note.composing {
        return ink.clone();
    }
    let mut next = ink.clone();
    next.new_note.composing = true;
    next
}

pub fn type_card(ink: &MarginInk, key: &CardKey, text: &str) -> MarginInk {
    if !matches!(&ink.face, Face::Card(current) if current == key) {
        return ink.clone();
    }
    let Some(index) = draft_at(&ink.drafts, key) else {
        return ink.clone();
    };
    if ink.drafts[index].body == text {
        return ink.clone();
    }
    let mut next = ink.clone();
    next.drafts[index].body = text.to_string();
    next.drafts[index].notice.clear();
    next
}

pub fn compose_card(ink: &MarginInk, key: &CardKey, composing: bool) -> MarginInk {
    let Some(index) = draft_at(&ink.drafts, key) else {
        return ink.clone();
    };
    if !composing {
        if !ink.drafts[index].composing {
            return ink.clone();
        }
        let mut next = ink.clone();
        next.drafts[index].composing = false;
        return next;
    }
    if !matches!(&ink.face, Face::Card(current) if current == key) {
        return ink.clone();
    }
    if ink.drafts[index].composing {
        return ink.clone();
    }
    let mut next = ink.clone();
    next.drafts[index].composing = true;
    next
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardWrite {
    Saved,
    Kept,
    Failed,
    Ignored,
}

/// Save the card that is open. A submit for any other card, or after the
/// editor has closed, does not write.
pub fn submit_card(
    ink: &MarginInk,
    key: &CardKey,
    submitted: &str,
    path: &Path,
) -> (MarginInk, CardWrite) {
    if !matches!(&ink.face, Face::Card(current) if current == key) {
        return (ink.clone(), CardWrite::Ignored);
    }
    let Some(index) = draft_at(&ink.drafts, key) else {
        return (ink.clone(), CardWrite::Ignored);
    };
    if ink.drafts[index].composing {
        return (ink.clone(), CardWrite::Kept);
    }
    let body = submitted.trim();
    if body.is_empty() {
        let mut next = ink.clone();
        next.drafts[index].body = submitted.to_string();
        next.drafts[index].notice = NOTICE_BLANK.to_string();
        return (next, CardWrite::Kept);
    }
    let write = match key.kind {
        CardKind::Edit => Notes::open(path).and_then(|notes| {
            let before = notes
                .get_note(&key.book, key.note_id)?
                .map(|n| n.body)
                .unwrap_or_default();
            notes.update_body(&key.book, key.note_id, body)?;
            super::record_undo(
                key.book.clone(),
                super::UndoEntry::UpdatedBody {
                    id: key.note_id,
                    before,
                    expected_after: body.to_string(),
                },
            );
            Ok(())
        }),
        CardKind::Reply => Notes::open(path).and_then(|notes| {
            let reply_id = notes.reply_in(&key.book, key.note_id, body)?;
            super::record_undo(
                key.book.clone(),
                super::UndoEntry::InsertedReply {
                    reply_id,
                    note_id: key.note_id,
                    expected_body: body.to_string(),
                },
            );
            Ok(())
        }),
    };
    match write {
        Ok(()) => {
            let mut next = ink.clone();
            next.drafts.retain(|draft| &draft.key != key);
            next.face = Face::New;
            (next, CardWrite::Saved)
        }
        Err(_) => {
            let mut next = ink.clone();
            next.drafts[index].body = submitted.to_string();
            next.drafts[index].notice = NOTICE_KEPT.to_string();
            (next, CardWrite::Failed)
        }
    }
}

/// The bottom field writes only while it is the live input. A stashed draft
/// is not a submit, and an empty event does not wipe a draft just restored.
pub fn submit_new(ink: &MarginInk, submitted: &str, visible: &Visible, path: &Path) -> MarginInk {
    if !matches!(ink.face, Face::New) {
        return ink.clone();
    }
    if submitted.trim().is_empty() && !ink.new_note.body.trim().is_empty() {
        return ink.clone();
    }
    if ink.new_note.body.trim().is_empty() {
        if let Some(parked) = &ink.parked {
            if !parked.body.trim().is_empty() && submitted.trim() == parked.body.trim() {
                return ink.clone();
            }
        }
    }
    let mut next = ink.clone();
    next.new_note = on_return(ReturnKind::Key, &ink.new_note, submitted, visible, path);
    next
}
