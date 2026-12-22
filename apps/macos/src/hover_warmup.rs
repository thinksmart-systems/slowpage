//! Toolbar hover warmup (Kubai 025) and truncation tooltip discipline (Kubai 029).
//!
//! - Initial hover in a toolbar icon group waits `INITIAL_DELAY_MS` (400 ms, within 300–500 ms).
//! - Switching to a sibling in the same group while warm opens at `SIBLING_DELAY_MS` (0 ms).
//! - Leaving the group starts a `COOLDOWN_MS` (400 ms) grace window before resetting to cold.
//! - Truncated text labels only attach a tooltip when the estimated text width overflows the slot.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nsh_core::prelude::*;

/// Initial warmup delay for a cold toolbar icon group (Kubai 025: 300–500 ms).
pub(crate) const INITIAL_DELAY_MS: u32 = 400;
/// Instant sibling reveal delay once a group is warm (Kubai 025: 0 ms).
pub(crate) const SIBLING_DELAY_MS: u32 = 0;
/// Grace cooldown after leaving a warm group before resetting to cold (Kubai 025: 400 ms).
pub(crate) const COOLDOWN_MS: u32 = 400;

/// Toolbar group identifier for library view/sort controls.
pub(crate) const GROUP_LIBRARY_TOOLBAR: &str = "library-toolbar";
/// Toolbar group identifier for floating reading toolbar icon buttons.
pub(crate) const GROUP_READING_TOOLBAR: &str = "reading-toolbar";

#[derive(Clone, Debug, Default)]
pub(crate) struct GroupState {
    active: Option<String>,
    entered_at: Option<Instant>,
    warm: bool,
    cooldown_until: Option<Instant>,
}

impl GroupState {
    pub(crate) fn is_warm(&self, now: Instant) -> bool {
        if self.warm {
            if let Some(until) = self.cooldown_until {
                return now <= until;
            }
            return true;
        }
        if let Some(entered) = self.entered_at {
            if self.active.is_some()
                && now.saturating_duration_since(entered)
                    >= Duration::from_millis(u64::from(INITIAL_DELAY_MS))
            {
                return true;
            }
        }
        false
    }

    pub(crate) fn enter(&mut self, item: &str, now: Instant) -> u32 {
        let warm = self.is_warm(now);
        self.active = Some(item.to_string());
        self.cooldown_until = None;
        if warm {
            self.warm = true;
            self.entered_at = Some(now);
            SIBLING_DELAY_MS
        } else {
            self.warm = false;
            self.entered_at = Some(now);
            INITIAL_DELAY_MS
        }
    }

    pub(crate) fn mark_shown(&mut self, item: &str) {
        if self.active.as_deref() == Some(item) {
            self.warm = true;
            self.cooldown_until = None;
        }
    }

    pub(crate) fn leave(&mut self, item: &str, now: Instant) {
        if self.active.as_deref() != Some(item) {
            return;
        }
        let warm = self.is_warm(now);
        self.active = None;
        self.entered_at = None;
        if warm {
            self.warm = true;
            self.cooldown_until = Some(now + Duration::from_millis(u64::from(COOLDOWN_MS)));
        } else {
            self.warm = false;
            self.cooldown_until = None;
        }
    }

    pub(crate) fn delay_ms(&self, now: Instant) -> u32 {
        if self.is_warm(now) {
            SIBLING_DELAY_MS
        } else {
            INITIAL_DELAY_MS
        }
    }
}

static GROUPS: Mutex<BTreeMap<String, GroupState>> = Mutex::new(BTreeMap::new());

fn lock() -> std::sync::MutexGuard<'static, BTreeMap<String, GroupState>> {
    GROUPS.lock().unwrap_or_else(|poison| poison.into_inner())
}

pub(crate) fn enter(group: &str, item: &str) -> u32 {
    let mut map = lock();
    map.entry(group.to_string())
        .or_default()
        .enter(item, Instant::now())
}

pub(crate) fn leave(group: &str, item: &str) {
    let mut map = lock();
    if let Some(state) = map.get_mut(group) {
        state.leave(item, Instant::now());
    }
}

pub(crate) fn mark_shown(group: &str, item: &str) {
    let mut map = lock();
    map.entry(group.to_string()).or_default().mark_shown(item);
}

pub(crate) fn delay_ms(group: &str) -> u32 {
    let map = lock();
    map.get(group)
        .map(|state| state.delay_ms(Instant::now()))
        .unwrap_or(INITIAL_DELAY_MS)
}

/// Estimates single-line text width in points using Slowpage's Latin/CJK cell metrics.
pub(crate) fn estimate_text_width(label: &str, size: f32) -> f32 {
    label
        .chars()
        .map(|ch| if ch.is_ascii() { size * 0.56 } else { size })
        .sum()
}

/// Returns `true` only when `label` overflows `max_width` and will be truncated with an ellipsis.
pub(crate) fn is_truncated(label: &str, size: f32, max_width: f32) -> bool {
    if label.trim().is_empty() || max_width <= 0.0 || !max_width.is_finite() {
        return false;
    }
    estimate_text_width(label, size) > max_width + 0.5
}

/// Attaches a hover-warmed tooltip to a toolbar icon button in `group`.
pub(crate) fn attach_group_tooltip(
    button: View,
    group: &'static str,
    item: String,
    label: impl Into<String>,
    align: nsh_core::overlay::Align,
) -> View {
    let tip_label = label.into();
    let delay = signal(f64::from(delay_ms(group)));
    let enter_delay = delay.clone();
    let enter_item = item.clone();
    let leave_item = item.clone();
    let open_item = item;
    button
        .on_mouse_enter(move |_: &MouseEvent| {
            let ms = enter(group, &enter_item);
            enter_delay.set(f64::from(ms));
        })
        .on_mouse_leave(move |_: &MouseEvent| {
            leave(group, &leave_item);
        })
        .tooltip(
            nsh_base::tooltip()
                .placement(nsh_core::overlay::Placement::Bottom)
                .align(align)
                .offset(nsh_core::Points(16.))
                .margin(nsh_core::Points(10.))
                .delay(move || delay.get())
                .on_open(move || mark_shown(group, &open_item))
                .child(
                    view()
                        .max_w(px(300.))
                        .rounded(px(6.))
                        .px(px(9.))
                        .py(px(5.))
                        .bg(rgb(0x303033).to_hsla())
                        .child(
                            text(tip_label)
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .text_color(rgb(0xffffff).to_hsla())
                                .number_of_lines(4),
                        ),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_warmup_waits_cold_switches_instant_and_cools_down() {
        let mut group = GroupState::default();
        let t0 = Instant::now();

        assert_eq!(group.enter("grid", t0), INITIAL_DELAY_MS);
        const { assert!(INITIAL_DELAY_MS >= 300 && INITIAL_DELAY_MS <= 500) };
        assert!(!group.is_warm(t0 + Duration::from_millis(200)));

        let t1 = t0 + Duration::from_millis(u64::from(INITIAL_DELAY_MS));
        assert!(group.is_warm(t1));

        group.leave("grid", t1);
        let t2 = t1 + Duration::from_millis(120);
        assert_eq!(group.enter("list", t2), SIBLING_DELAY_MS);
        assert_eq!(SIBLING_DELAY_MS, 0);

        group.leave("list", t2);
        let t3 = t2 + Duration::from_millis(u64::from(COOLDOWN_MS) + 1);
        assert!(!group.is_warm(t3));
        assert_eq!(group.enter("grid", t3), INITIAL_DELAY_MS);
    }

    #[test]
    fn truncation_check_only_flags_overflowing_labels() {
        assert!(!is_truncated("全部书籍", 13.0, 140.0));
        assert!(is_truncated(
            "穷查理宝典：查理·芒格的智慧箴言录（全新增订本）",
            12.5,
            128.0
        ));
        assert!(!is_truncated("Short", 12.5, 128.0));
        assert!(is_truncated(
            "Language Models are Few-Shot Learners (Extended Edition)",
            12.5,
            128.0
        ));
        assert!(!is_truncated("   ", 12.5, 10.0));
    }
}
