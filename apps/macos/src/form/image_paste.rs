//! `Cmd+V` of a clipboard image into the margin note being written.

use super::*;
use objc2_app_kit::NSPasteboard;
use objc2_foundation::NSString;
use spike_library::margin::{AssetStore, Face, MarginInk};

/// Image bytes from the general pasteboard, only when no text is on it. Text
/// paste stays with the focused input.
fn clipboard_image() -> Option<Vec<u8>> {
    let board = NSPasteboard::generalPasteboard();
    let kind = |id: &str| NSString::from_str(id);
    if board.dataForType(&kind("public.utf8-plain-text")).is_some() {
        return None;
    }
    ["public.png", "public.jpeg"]
        .into_iter()
        .find_map(|id| board.dataForType(&kind(id)))
        .map(|data| data.to_vec())
}

/// The active field's body with a Markdown image link added on its own line.
pub(crate) fn with_image_link(ink: &MarginInk, link: &str) -> MarginInk {
    let join = |body: &str| {
        if body.is_empty() || body.ends_with('\n') {
            format!("{body}{link}")
        } else {
            format!("{body}\n{link}")
        }
    };
    match &ink.face {
        Face::New => spike_library::margin::type_new(ink, &join(&ink.new_note.body)),
        Face::Card(key) => match ink.draft(key) {
            Some(draft) => spike_library::margin::type_card(ink, key, &join(&draft.body)),
            None => ink.clone(),
        },
    }
}

/// Bind `mod+v`: an image-only clipboard is stored in the asset store and its
/// link lands in the field being edited. Anything else pastes as usual.
pub(crate) fn bind_image_paste(note: Signal<MarginInk>) {
    let options = KeyOptions {
        when: nsh_core::keymap::When::Always,
        pass_through: true,
        ..KeyOptions::default()
    };
    on_key_with("mod+v", options, move |_| {
        if !save_panel::interactive_dialog_allowed() {
            return;
        }
        let current = note.get_untracked();
        let Some(bytes) = clipboard_image() else {
            return;
        };
        let store = AssetStore::new(&crate::settings::support_dir());
        match store.store_image(&bytes) {
            Ok(asset) => {
                let next = with_image_link(&current, &asset.markdown_link());
                if next != current {
                    note.set(next);
                }
            }
            Err(error) => tracing::warn!(%error, "could not store pasted image"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_goes_on_its_own_line_of_the_new_note() {
        let mut ink = MarginInk::default();
        ink.face = Face::New;
        ink.new_note.body = "see figure".into();
        let next = with_image_link(&ink, "![](assets/ab.png)");
        assert_eq!(next.new_note.body, "see figure\n![](assets/ab.png)");
    }
}
