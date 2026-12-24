//! Linux/Omarchy window chrome geometry & state adapter.
use std::sync::atomic::{AtomicBool, Ordering};

pub const SIDE: f64 = 52.0;
pub const TOP: f64 = crate::tokens::CHROME_H as f64;
pub const FIT: f64 = 0.88;

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub window_w: f64,
    pub window_h: f64,
    pub box_w: f64,
    pub box_h: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct FittedPage {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub fn fitted_page(
    left: f64,
    top: f64,
    box_w: f64,
    box_h: f64,
    ratio_w: f64,
    ratio_h: f64,
) -> FittedPage {
    let (ix, iy, w, h) = crate::reading::fit_page(box_w, box_h, ratio_w, ratio_h);
    FittedPage {
        x: (left + ix).round(),
        y: (top + iy).round(),
        w,
        h,
    }
}

static SHELL_ON: AtomicBool = AtomicBool::new(false);

pub fn shell_on() -> bool {
    SHELL_ON.load(Ordering::Relaxed)
}

pub fn engage_shell() {
    SHELL_ON.store(true, Ordering::Relaxed);
}

pub fn raise_census_display() {}

pub fn shell_opening_size() -> (i32, i32) {
    (1280, 860)
}

pub fn opening_size() -> (i32, i32) {
    (1280, 860)
}

pub fn title_face(title: &str) -> &'static str {
    let has_cjk = title
        .chars()
        .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
    if has_cjk {
        "Noto Serif CJK SC, Noto Sans CJK SC, serif"
    } else {
        "Noto Serif, Georgia, serif"
    }
}

pub mod window_launch {
    pub fn background_launch() -> bool {
        nsh_ui_sdk::is_background_launch_requested(Some("SLOWPAGE_NSH_BACKGROUND"))
    }
}
