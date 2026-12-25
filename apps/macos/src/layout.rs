//! Reading preferences belong to the reader. Column count belongs to a window.
pub mod pdf;
use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Auto,
    Single,
    Scroll,
}

pub const MODES: [(Mode, &str); 3] = [
    (Mode::Auto, "自动对页"),
    (Mode::Single, "单页"),
    (Mode::Scroll, "连续阅读"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub mode: Mode,
    /// None follows the page. Older settings with a numeric size stay manual.
    pub size: Option<u8>,
}
pub const MIN_SIZE: u8 = 15;
pub const MAX_SIZE: u8 = 28;

impl Default for Preferences {
    fn default() -> Self {
        Self {
            mode: Mode::Auto,
            size: None,
        }
    }
}
impl Preferences {
    pub fn load(path: &Path) -> Self {
        let mut p = crate::settings::store::read_settings(path)
            .reading_layout
            .as_ref()
            .and_then(crate::settings::store::StoredReadingLayout::as_preferences)
            .unwrap_or_default();
        p.size = p.size.map(|n| n.clamp(MIN_SIZE, MAX_SIZE));
        p
    }
    fn save(self, path: &Path) -> Result<(), String> {
        let mut s = crate::settings::store::read_settings(path);
        s.reading_layout =
            Some(crate::settings::store::StoredReadingLayout::from_preferences(self));
        crate::settings::store::write_settings(path, &s)
    }
}
#[derive(Clone, Copy)]
pub struct Controls {
    pub prefs: Signal<Preferences>,
    pub draft: Signal<Option<u8>>,
    pub effective: Signal<u8>,
    pub open: Signal<bool>,
    pub available: Signal<bool>,
    pub pdf_mode: Signal<Option<pdf::Fit>>,
    pub pdf_view: Signal<Option<pdf::View>>,
    pub chapter: Signal<String>,
    pub span: Signal<(f32, bool)>,
    pub fraction: Signal<f32>,
    pub bold: Signal<bool>,
    pub reading_caret: Signal<bool>,
    pub book_total: Signal<Option<u32>>,
    pub region_capture: Signal<bool>,
}
impl Controls {
    pub fn install(bold: Signal<bool>) -> Self {
        let c = Self {
            prefs: signal(Preferences::load(&crate::settings::path())),
            draft: signal(None),
            effective: signal(19),
            open: signal(false),
            available: signal(false),
            pdf_mode: signal(None),
            pdf_view: signal(None),
            chapter: signal(String::new()),
            span: signal((0., false)),
            fraction: signal(0.),
            bold,
            reading_caret: signal(crate::settings::reading_caret(&crate::settings::path())),
            book_total: signal(None),
            region_capture: signal(false),
        };
        provide_context(c);
        c
    }
    pub fn preview(self, size: u8, stage: &ElementRef) {
        let current = self
            .draft
            .get_untracked()
            .or(self.prefs.get_untracked().size)
            .unwrap_or_else(|| self.effective.get_untracked());
        if !self.open.get_untracked() || current == size {
            return;
        }
        self.draft.set(Some(size));
        stage.command("preview-size", serde_json::json!(size));
    }
    pub fn dismiss(self, stage: &ElementRef) {
        self.open.set(false);
        if self.draft.get_untracked().is_some() {
            self.draft.set(None);
            stage.command(
                "reading-layout",
                serde_json::json!(self.prefs.get_untracked()),
            );
        }
    }
    pub fn apply(self, next: Preferences, stage: &ElementRef) {
        let current = self.prefs.get_untracked();
        let previewed = self.draft.get_untracked().is_some();
        if !previewed && next == current {
            return;
        }
        self.draft.set(None);
        if next != current {
            match next.save(&crate::settings::path()) {
                Ok(()) => self.prefs.set(next),
                Err(err) => eprintln!("Could not store reading layout: {err}"),
            }
        }
        stage.command(
            "reading-layout",
            serde_json::json!(self.prefs.get_untracked()),
        );
    }
    pub fn has_panel(self) -> bool {
        self.available.get() || self.pdf_mode.get().is_some()
    }

    pub fn observe_panel(self) {
        let _ = (self.has_panel(), self.pdf_view.get(), self.open.get());
    }

    pub fn choose_pdf(self, mode: pdf::Fit, stage: &ElementRef) {
        self.dismiss(stage);
        stage.command("pdf-fit", serde_json::json!(mode));
    }

    pub fn receive_scroll(self, data: &serde_json::Value) {
        if self.pdf_mode.get_untracked().is_some() {
            self.pdf_view
                .set(serde_json::from_value(data["pdf_view"].clone()).ok());
        }
    }

    pub fn receive(self, data: &serde_json::Value) {
        let pdf: Option<pdf::View> = serde_json::from_value(data["pdf_view"].clone()).ok();
        if self.pdf_view.get_untracked() != pdf {
            self.pdf_view.set(pdf);
            let mode = pdf.map(|view| view.mode);
            if self.pdf_mode.get_untracked() != mode {
                self.open.set(false);
                self.pdf_mode.set(mode);
            }
        }
        let visible = data["reading_fraction"].is_number();
        if self.available.get_untracked() != visible {
            self.available.set(visible);
            self.draft.set(None);
            self.open.set(false);
        }
        let chapter = data["section_title"].as_str().unwrap_or_default();
        if self.chapter.get_untracked() != chapter {
            self.chapter.set(chapter.into());
        }
        if visible {
            if let Some(n) = data["reading_size"].as_u64() {
                if self.effective.get_untracked() != n as u8 {
                    self.effective.set(n as u8);
                }
            }
            let span = (
                data["text_span"].as_f64().unwrap_or_default() as f32,
                data["spread"].as_bool().unwrap_or(false),
            );
            if self.span.get_untracked() != span {
                self.span.set(span);
            }
            let value = data["reading_fraction"].as_f64().unwrap_or_default() as f32;
            if self.fraction.get_untracked() != value {
                self.fraction.set(value);
            }
            let total = data["leaves"].as_u64().map(|n| n as u32);
            if self.book_total.get_untracked() != total {
                self.book_total.set(total);
            }
        }
    }
}
#[test]
fn layout_survives_reopen_alongside_history_and_bold() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("settings.json");
    assert_eq!(Preferences::load(&file), Preferences::default());
    let legacy: Preferences = serde_json::from_str(r#"{"mode":"auto","size":19}"#).unwrap();
    assert_eq!(legacy.size, Some(19));
    Preferences::default().save(&file).unwrap();
    assert_eq!(Preferences::load(&file).size, None);
    for (mode, _) in MODES {
        let p = Preferences {
            mode,
            size: Some(23),
        };
        p.save(&file).unwrap();
        crate::settings::store_bold(&file, true).unwrap();
        crate::settings::record_open(&file, "test.epub", 4, Some(17), 18).unwrap();
        assert_eq!(Preferences::load(&file), p);
        assert!(crate::settings::bold_word_starts(&file));
        assert_eq!(crate::settings::resume_page(&file, "test.epub"), 4);
    }
}

/// Trackpad samples are in points. Keep the existing single-commit token flow,
/// and decide only the release threshold here. Discrete wheels keep their step.
#[derive(Default)]
pub struct Flick {
    last: Option<std::time::Instant>,
    speed: f64,
    travel: f64,
    vertical: bool,
    release_velocity: f64,
}
impl Flick {
    pub fn track(
        &mut self,
        mut tick: crate::visit::WheelTick,
        width: f64,
        swipe: &mut crate::visit::Swipe,
    ) -> crate::visit::WheelTick {
        use crate::visit::Finger;
        let now = std::time::Instant::now();
        if tick.finger == Finger::Down && !tick.momentum {
            self.release_velocity = 0.0;
            if self.last.is_none() && tick.dx.abs() + tick.dy.abs() > 0. {
                self.vertical = tick.dy.abs() >= tick.dx.abs();
            }
            if self.vertical {
                tick.dx = 0.;
            }
            if tick.dx != 0. || tick.dy != 0. {
                let dt = self
                    .last
                    .map_or(16., |t| now.duration_since(t).as_secs_f64() * 1000.);
                self.speed = 0.6 * self.speed + 0.4 * tick.dx / dt.max(8.);
                self.travel += tick.dx;
                self.last = Some(now);
            }
        } else if self.last.is_some() {
            let fresh = self
                .last
                .is_some_and(|t| now.duration_since(t).as_millis() < 95);
            let velocity = if fresh && self.speed.is_finite() {
                self.speed * 1000.0
            } else {
                0.0
            };
            swipe.threshold = Some(self.threshold(width, fresh));
            *self = Self::default();
            self.release_velocity = velocity;
        }
        tick
    }
    /// Release horizontal velocity in points per second captured on finger lift.
    pub fn take_release_velocity(&mut self) -> f64 {
        std::mem::take(&mut self.release_velocity)
    }
    /// True once the active touch locked onto vertical scrolling.
    pub fn is_vertical(&self) -> bool {
        self.vertical
    }
    /// Seed horizontal travel when catching a returning glide mid-flight so
    /// flick-direction checks stay aligned with `Swipe::travel`.
    pub fn seed_resume(&mut self, shift: f64) {
        *self = Self::default();
        if shift.is_finite() {
            self.travel = shift;
        }
    }
    fn threshold(&self, width: f64, fresh: bool) -> f64 {
        if fresh && self.speed.abs() > 0.42 && self.speed * self.travel > 0. {
            16.
        } else {
            (width * 0.14).clamp(56., 145.)
        }
    }
}

#[test]
fn short_swipes_need_recent_velocity_in_the_same_direction() {
    let mut f = Flick {
        travel: 22.,
        speed: 0.6,
        ..Default::default()
    };
    assert_eq!(f.threshold(1000., true), 16.);
    assert_eq!(f.threshold(1000., false), 140.);
    f.speed = -0.75;
    assert_eq!(f.threshold(1000., true), 140.);
}

#[test]
fn flick_captures_release_velocity_in_points_per_second() {
    use crate::visit::{Finger, Swipe, WheelTick};
    let mut flick = Flick::default();
    let mut swipe = Swipe::default();
    let down = WheelTick {
        finger: Finger::Down,
        momentum: false,
        dx: 24.0,
        dy: 0.0,
    };
    let _ = flick.track(down, 1000.0, &mut swipe);
    let up = WheelTick {
        finger: Finger::Up,
        momentum: false,
        dx: 0.0,
        dy: 0.0,
    };
    let _ = flick.track(up, 1000.0, &mut swipe);
    let v = flick.take_release_velocity();
    assert!(
        v > 100.0,
        "expected positive pt/s release velocity, got {v}"
    );
    assert_eq!(flick.take_release_velocity(), 0.0);
}

/// AppKit already applies the user's scrolling preference. It reports
/// content motion. A leftward motion reveals the page on the right.
pub(crate) fn page_wheel(phase: u64, momentum: u64, dx: f64, dy: f64) -> crate::visit::WheelTick {
    crate::visit::WheelTick {
        finger: crate::visit::finger_bits(phase),
        momentum: momentum != 0,
        dx: -dx,
        dy,
    }
}

#[test]
fn content_follows_the_swipe_and_momentum_cannot_turn_twice() {
    use crate::visit::{Swipe, WheelMove};
    for (dx, turn) in [(-180., 1), (180., -1)] {
        let mut swipe = Swipe::default();
        assert_eq!(
            swipe.offer(page_wheel(1, 0, dx, 0.), 3, 7),
            WheelMove::Follow(-dx)
        );
        assert_eq!(
            swipe.offer(page_wheel(8, 0, 0., 0.), 3, 7),
            WheelMove::Commit(turn)
        );
        assert!(!matches!(
            swipe.offer(page_wheel(0, 4, dx, 0.), 3, 7),
            WheelMove::Commit(_)
        ));
    }
    let vertical = page_wheel(4, 0, 1., -72.);
    assert_eq!(vertical.dy, -72.);
    assert_eq!(Swipe::default().offer(vertical, 3, 7), WheelMove::Pass);
}
