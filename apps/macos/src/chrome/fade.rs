//! Sample the top edge once per AppKit pump.
use super::*;
use crate::reading::{step_chrome, ChromeFade, ChromeSample};

// Both reading modes share one glass capsule.
pub(super) fn sync_contents_background(window: &NSWindow) {
    if shell_on() {
        crate::material::dismiss_plate(window, "slowpage.plate.contents");
    } else {
        crate::material::sync_anchor_plate(
            window,
            CONTENTS_ID,
            "slowpage.plate.contents",
            crate::material::Slot::Contents,
        );
    }
}

pub(super) fn reading_chrome_alpha(window: &NSWindow, rt: &Runtime) -> f64 {
    let now = Instant::now();
    // AppKit can apply a new frame inside sync, before the next layout callback.
    let size = window.frame().size;
    let key = crate::stage::shell_publish_key(
        size.width,
        size.height,
        crate::tokens::leading_edge(window.styleMask().contains(NSWindowStyleMask::FullScreen)),
        false,
    );
    if crate::stage::publish_key_effect(rt.fade_frame.replace(key), key).resize {
        rt.chrome_gen.set(rt.chrome_gen.get().wrapping_add(1));
        rt.chrome_tick.set(None);
    }
    let elapsed = rt
        .chrome_tick
        .replace(Some(now))
        .map_or(0, |then| now.duration_since(then).as_millis());
    let dt = u32::try_from(elapsed).unwrap_or(u32::MAX);
    let sample = crate::reading::ChromeSample {
        generation: rt.chrome_gen.get(),
        // The inspector keeps its toolbar in place, as in the browser reader.
        pointer_at_top: !crate::form::immersive_on()
            || crate::form::floating::pinned()
            || near_top(window),
        focused: window.isKeyWindow(),
        dt_ms: dt,
        cut: rt.chrome_cut.replace(false),
    };
    let clock = if crate::material::reduce_motion() {
        crate::reading::snap_chrome(rt.chrome_fade.get(), sample)
    } else {
        step_poll(rt.chrome_fade.get(), sample)
    };
    rt.chrome_fade.set(clock);
    f64::from(clock.alpha)
}

pub(super) fn hover_target(window: &NSWindow) -> f64 {
    f64::from(near_top(window))
}

pub(super) fn near_top(window: &NSWindow) -> bool {
    let mouse = objc2_app_kit::NSEvent::mouseLocation();
    let frame = window.frame();
    let top = frame.origin.y + frame.size.height;
    mouse.x >= frame.origin.x
        && mouse.x <= frame.origin.x + frame.size.width
        && mouse.y <= top
        && mouse.y >= top - 56.0
}

// The first off-edge poll tells us the pointer has left, but the preceding
// interval includes time over the toolbar. Only count known time away.
fn step_poll(clock: ChromeFade, mut sample: ChromeSample) -> ChromeFade {
    if !sample.pointer_at_top
        && (clock.away_ms.is_none() || sample.generation != clock.generation || sample.cut)
    {
        sample.dt_ms = 0;
    }
    step_chrome(clock, sample)
}

#[test]
fn a_slow_poll_before_leaving_cannot_shorten_the_hold() {
    let poll = |top, dt_ms| ChromeSample {
        generation: 0,
        focused: true,
        pointer_at_top: top,
        cut: false,
        dt_ms,
    };
    let mut clock = ChromeFade::hidden();
    for _ in 0..4 {
        clock = step_poll(clock, poll(true, 50));
    }
    for dt in [560, 250, 399] {
        clock = step_poll(clock, poll(false, dt));
        assert_eq!(clock.alpha, 1.);
        clock = step_poll(clock, poll(true, 50));
    }
    clock = step_poll(clock, poll(false, 80));
    clock = step_poll(clock, poll(false, 399));
    assert_eq!(clock.alpha, 1.);
    assert_eq!(step_poll(clock, poll(false, 1)).alpha, 0.75);
}
