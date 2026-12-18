//! Keep unsaved text per book. Layout coordinates, IME state and save
//! fingerprints belong to the previous visit and must never be restored.
use super::{MarginInk, NoteField};

pub(super) fn switch_book(ink: &mut MarginInk, book: &str) {
    let body = std::mem::take(&mut ink.new_note).body;
    let parked = ink.parked.take().map(|note| note.body);
    if !ink.place_book.is_empty() && (!body.is_empty() || parked.is_some()) {
        ink.other_books
            .insert(ink.place_book.clone(), (body, parked));
    }
    if let Some((body, parked)) = ink.other_books.remove(book) {
        ink.new_note.body = body;
        ink.parked = parked.map(|body| NoteField {
            body,
            ..NoteField::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::margin::{restore_new, retarget, type_new};

    #[test]
    fn unsent_text_follows_its_book_but_selection_and_composition_expire() {
        let first = retarget(&MarginInk::default(), "A", "one", 1);
        let mut a = type_new(&first, "draft A");
        a.new_note.composing = true;
        a.parked = Some(NoteField {
            body: "parked A".into(),
            ..NoteField::default()
        });
        let b = retarget(&a, "B", "one", 1);
        assert_eq!(restore_new(&b).new_note, NoteField::default());
        let b = type_new(&b, "draft B");
        let a = retarget(&b, "A", "two", 2);
        assert_eq!(a.new_note.body, "draft A");
        assert!(!a.new_note.composing);
        assert_eq!(a.parked.as_ref().unwrap().body, "parked A");
        let b = retarget(&a, "B", "one", 2);
        assert_eq!(b.new_note.body, "draft B");
        let a = retarget(&type_new(&b, ""), "A", "one", 1);
        assert!(retarget(&a, "B", "one", 2).new_note.body.is_empty());
    }
}
