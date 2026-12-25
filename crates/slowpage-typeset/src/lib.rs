//! Headless chapter typesetter for the owned EPUB engine.
//!
//! The shell paints those runs for an EPUB. `SPIKE_TYPESET=1` is the same
//! request. `SPIKE_TYPESET=0` stays on WKWebView. A chapter the crate cannot
//! open stays on WKWebView.
//! icu_segmenter is Unicode-3.0. rbook is Apache-2.0. harfrust is MIT.
//! skrifa is MIT OR Apache-2.0. tiny-skia is BSD-3-Clause.

#![deny(unsafe_code, clippy::unwrap_used)]

mod book;
mod compose;
mod face;
mod gate;
mod hyphen;
mod interact;
pub mod kp;
pub mod parse;
mod types;

pub use book::{load_chapter, LoadedChapter};
pub use compose::{ChapterLayout, ExcerptInput, ExcerptRaster, Typesetter};
pub use face::{list_faces, BOLD_FACE, BOLD_ITALIC_FACE, CJK_BOLD_FACE};
pub use gate::{
    nearest_rank_p95, phase1, Phase1Failure, Phase1Input, MAX_FONT_EXPAND, WORD_GAP_P95_CEILING,
};
pub use interact::{
    blocked_ease, chapter_plain, chapter_text, turn_sentence, ChapterText, LinkHit, LinkKind,
    SLIDE_MS,
};
pub use types::*;
