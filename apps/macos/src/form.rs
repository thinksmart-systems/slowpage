//! `step` updates the form, `place` computes its geometry, and `mount` paints it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use nsh_core::prelude::*;

const SIDEBAR_W: f64 = crate::tokens::SIDEBAR_W;
const CHAT_W: f64 = crate::tokens::CHAT_W;
const INSET: f64 = crate::tokens::INSET;
const RADIUS: f64 = crate::tokens::CARD_RADIUS;

fn ink() -> Hsla {
    rgb(crate::tokens::INK).to_hsla()
}

fn quiet() -> Hsla {
    rgb(crate::tokens::QUIET).to_hsla()
}

fn icon_ink() -> Hsla {
    rgb(crate::tokens::ICON).to_hsla()
}

fn faint() -> Hsla {
    rgb(crate::tokens::FAINT).to_hsla()
}

fn wash(alpha: f32) -> Hsla {
    hsla(0.0, 0.0, 0.0, alpha)
}

macro_rules! line {
    ($text:expr, $size:expr, $weight:expr, $color:expr, $track:expr) => {
        text($text)
            .font_family(SharedString::from(crate::tokens::FONT_STACK))
            .text_size(px($size))
            .font_weight($weight)
            .text_color($color)
            .letter_spacing(px(crate::tokens::track($size, $track)))
    };
}

mod chrome;
mod editions;
mod find;
pub(crate) mod floating;
pub(crate) mod gallery;
pub(crate) mod home;
mod image_paste;
mod layout_dump;
mod library;
mod margin_cards;
pub(crate) mod marginalia;
mod masthead;
mod model;
pub(crate) mod next;
pub(crate) mod notebook;
pub(crate) mod quiet;
mod reading_view;
pub(crate) mod save_panel;
mod shelf_state;
pub(crate) mod talk;

#[cfg(test)]
mod tests;

pub use chrome::mount;
#[cfg(test)]
use chrome::panel_command;
use chrome::{
    chrome_events, glyph_box, immersive_button, margin_toggle, panel_toggle_button, row_mark,
    sidebar_pane, sidebar_toggle_button,
};
pub(crate) use chrome::{commit_chat, source_menu_box};
#[cfg(test)]
pub(crate) use chrome::{source_menu_frame, source_menu_pad, source_menu_radius};

use find::find_list;
use gallery::cover_tile;
use layout_dump::{chip_limit, layout_nodes, scope_chip_width, text_width, write_layout};
#[cfg(test)]
pub(crate) use library::SEARCH_PLACEHOLDER;
use library::{
    cover_art, coverless, fallback_color, painted_covers, painted_plate_color, plate_line_box,
    plate_type_size, search_field,
};

pub(crate) use image_paste::bind_image_paste;
pub(crate) use margin_cards::{
    absorb_margin, commit_ink, margin_column_open, press_margin_toggle, settle_margin,
};
use margin_cards::{
    card_editor_height, margin_action, margin_card, margin_card_field, margin_composer,
    margin_note_input, saved_note,
};
#[cfg(test)]
pub(crate) use margin_cards::{commit_card, commit_margin, note_from_status};

use masthead::hint;

pub use model::{
    apply_immersive, book_stays_for_escape, chrome_off, clear_find_escape, commit_sidebar,
    hold_find_escape, immersive_frame, immersive_on, launch, library_row_leaves_the_book,
    margin_claims_wheel, margin_shown, place, publish_margin, reading_content_rect, reading_frame,
    reading_sidebar_width, selected_title, show_reading, show_reading_margin, show_shelf, step,
    take_find_escape, visible_page_span, BookList, CardBox, CardFace, ChatLine, Command, CoverCard,
    Form, LibraryCounts, LibraryIn, Peer, PlaceIn, Placement, Presence, ReadingFrame, Rect,
    SelectId, SideRow, SourceIn, StageCommand, Window, FIELD_HEX, MARGIN_W, READING_SAFE_BOTTOM,
    READING_SAFE_TOP,
};
#[cfg(test)]
pub(crate) use model::{
    card_radius, margin_chrome, page_frame, publish_immersive, publish_reading_sidebar,
    reading_sidebar_on, remember_source, stage_card,
};
#[cfg(test)]
pub(crate) use model::{empty_library, expanded_shelf};
pub(crate) use model::{library_rect, margin_is_column};
use model::{place_now, reading_chrome_seats, reading_sidebar_column, SOURCES};

pub(crate) use notebook::{load_margin, load_spine};

pub use reading_view::{apply_find_status, reading_chrome, reading_margin};
pub(crate) use reading_view::{
    commit_column, press_find_step, reading_place, send_jump, send_landing,
};
use reading_view::{now_ms, press_column_mode, send_find};

#[cfg(test)]
pub(crate) use shelf_state::drawn_cover;
use shelf_state::{
    content_origin, cover_named, fit_text, fonts_clear, fonts_write, moving_covers, note_shelf_hit,
    note_shelf_offset, remember_covers, remember_font, remember_grid_origin, remember_shelf,
    shelf_seats, SHELF_SCROLL,
};
pub(crate) use shelf_state::{cover_slot, CoverFrom};
pub use shelf_state::{nudge_shelf, restore_shelf_scroll, shelf_hit_contains, shelf_scroll};

thread_local! {
    static FIND_STEP: RefCell<
        Option<(
            Signal<spike_library::column::Column>,
            Signal<spike_library::margin::LivePage>,
            ElementRef,
        )>,
    > = const { RefCell::new(None) };
}

/// Shift+Return, ⌘G, and Shift-⌘G step through find. They exist only while
/// find is open and the field is not composing. A closed find and an open
/// composition do not register them, so the key still reaches the field.
#[component]
fn FindNavigationKeys() -> impl IntoElement {
    if let Some((column, live, stage)) = FIND_STEP.with(|slot| slot.borrow().clone()) {
        let current = column.get();
        if spike_library::column::find_navigation_mounted(current.mode, current.find.composing) {
            let options = KeyOptions {
                when: nsh_core::keymap::When::Always,
                pass_through: false,
                ..KeyOptions::default()
            };
            on_key_with("shift+return", options, {
                let column = column.clone();
                let live = live.clone();
                let stage = stage.clone();
                move |_| press_find_step(&column, &live, &stage, false)
            });
            on_key_with("mod+g", options, {
                let column = column.clone();
                let live = live.clone();
                let stage = stage.clone();
                move |_| press_find_step(&column, &live, &stage, true)
            });
            on_key_with("shift+mod+g", options, {
                let column = column.clone();
                let live = live.clone();
                let stage = stage.clone();
                move |_| press_find_step(&column, &live, &stage, false)
            });
        }
    }
    view().absolute().w(px(0.0)).h(px(0.0))
}
