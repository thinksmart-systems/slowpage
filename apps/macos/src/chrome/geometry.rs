use super::*;

/// Width that leaves the same gap on both sides of the traffic lights.
/// `close_min_x` and `zoom_max_x` are in window coordinates.
pub fn centered_bar_width(close_min_x: f64, zoom_max_x: f64) -> f64 {
    zoom_max_x + close_min_x
}

/// Horizontal origin of the reader page. The side mats are equal. The
/// traffic-light row is not a column, and it does not push the page right.
pub fn reader_page_x(left: f64, ix: f64) -> f64 {
    left + ix
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FittedPage {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl FittedPage {
    pub fn key(self) -> (i32, i32, i32, i32) {
        (
            self.x.round() as i32,
            self.y.round() as i32,
            self.w.round() as i32,
            self.h.round() as i32,
        )
    }
}

/// The rectangle `place_page` gives the web view, and the key that decides
/// whether that draw refits.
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
        x: reader_page_x(left, ix),
        y: top + iy,
        w,
        h,
    }
}

/// Where a page would sit if it were kept clear of a left bar. The reader
/// does not use this. The test keeps it to show the shift that was removed.
#[cfg(test)]
pub fn content_page_x(stage_w: f64, page_w: f64, bar: f64) -> Option<f64> {
    if bar <= 1.0 || page_w <= 0.0 || stage_w <= bar + 1.0 || page_w > stage_w - bar + 0.5 {
        return None;
    }
    Some(bar + (stage_w - bar - page_w) / 2.0)
}

pub fn title_face(title: &str) -> &'static str {
    if title
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    {
        "Songti SC"
    } else {
        "Iowan Old Style"
    }
}

pub fn fit(ratio_w: f64, ratio_h: f64, visible_w: f64, visible_h: f64) -> Frame {
    let ratio = if ratio_h <= 0.0 {
        1.0
    } else {
        (ratio_w / ratio_h).max(0.05)
    };
    let max_w = (visible_w * FIT).max(1.0);
    let max_h = (visible_h * FIT).max(1.0);
    let from_h = max_h - TOP;
    let from_w = (max_w - SIDE * 2.0) / ratio;
    let page_h = from_h.min(from_w).max(1.0);
    let page_w = page_h * ratio;
    Frame {
        window_w: page_w + SIDE * 2.0,
        window_h: page_h + TOP,
        page_w,
        page_h,
    }
}

pub fn content_box(stage_w: f64, stage_h: f64) -> (f64, f64, f64, f64) {
    let box_w = (stage_w - SIDE * 2.0).max(1.0);
    let box_h = (stage_h - TOP).max(1.0);
    (box_w, box_h, SIDE, TOP)
}

pub fn reading_page(
    ratio_w: f64,
    ratio_h: f64,
    full: bool,
    remembered: &Cell<(f64, f64)>,
) -> (f64, f64) {
    let Some(mtm) = MainThreadMarker::new() else {
        return (1.0, 1.0);
    };
    let Some(screen) = NSScreen::mainScreen(mtm) else {
        return (1.0, 1.0);
    };
    let visible = screen.visibleFrame().size;
    let saved = remembered.get();
    if !full && (saved.0 < 1.0 || visible.height <= saved.1 + 1.0) {
        remembered.set((visible.width, visible.height));
    }
    let saved = remembered.get();
    let (width, height) = if saved.0 > 1.0 {
        saved
    } else {
        (visible.width, visible.height)
    };
    let frame = fit(ratio_w, ratio_h, width, height);
    (frame.page_w, frame.page_h)
}

pub fn should_drag_margin(x: f64, y: f64, placed: Option<(i32, i32, i32, i32)>) -> bool {
    let Some((left, top, width, height)) = placed else {
        return false;
    };
    let right = f64::from(left + width);
    let bottom = f64::from(top + height);
    x < f64::from(left) || y < f64::from(top) || x > right || y > bottom
}

static SHELL: AtomicBool = AtomicBool::new(false);

pub fn engage_shell() {
    SHELL.store(true, Ordering::Relaxed);
}

pub fn shell_on() -> bool {
    SHELL.load(Ordering::Relaxed)
}

pub fn shell_opening_size() -> (i32, i32) {
    if let Some((width, height)) = spike_window() {
        return (width.round() as i32, height.round() as i32);
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return (1280, 800);
    };
    let Some(screen) = NSScreen::mainScreen(mtm) else {
        return (1280, 800);
    };
    let visible = screen.visibleFrame();
    let width = (visible.size.width * 0.86).round() as i32;
    let height = (visible.size.height * 0.86).round() as i32;
    (width.max(960), height.max(640))
}

pub fn opening_size() -> (i32, i32) {
    if let Some((width, height)) = spike_window() {
        return (width.round() as i32, height.round() as i32);
    }
    let id = crate::settings::load(&crate::settings::path());
    let item = crate::reading::trim(&id);
    let Some(mtm) = MainThreadMarker::new() else {
        return (700, 1040);
    };
    let Some(screen) = NSScreen::mainScreen(mtm) else {
        return (700, 1040);
    };
    let visible = screen.visibleFrame();
    let frame = fit(
        f64::from(item.width_mm),
        f64::from(item.height_mm),
        visible.size.width,
        visible.size.height,
    );
    (frame.window_w.round() as i32, frame.window_h.round() as i32)
}
