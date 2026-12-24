//! Contextual floating toolbar anchored near a text selection or PDF region.
use super::*;
use objc2_app_kit::NSPasteboard;
use objc2_foundation::NSString;
use spike_library::margin::{self, CardKey, CardKind, NewNote, Notes, Passage, LOCAL_AUTHOR};

const BAR_H: f32 = 36.0;
const BAR_GAP: f32 = 8.0;
const TEXT_BAR_W: f32 = 278.0;
const REGION_BAR_W: f32 = 216.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RegionRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct RegionSignal(pub Signal<Option<RegionRect>>);

pub(crate) fn install_region_context() -> Signal<Option<RegionRect>> {
    let sig = signal(None);
    provide_context(RegionSignal(sig));
    sig
}

pub(crate) fn parse_region(value: &serde_json::Value) -> Option<RegionRect> {
    let obj = value.as_object()?;
    let x = obj.get("x")?.as_f64()? as f32;
    let y = obj.get("y")?.as_f64()? as f32;
    let w = obj.get("w")?.as_f64()? as f32;
    let h = obj.get("h")?.as_f64()? as f32;
    (w > 2.0 && h > 2.0 && x.is_finite() && y.is_finite()).then_some(RegionRect { x, y, w, h })
}

/// Bounding box `(x, y, w, h)` of a text passage's quads in window coordinates.
pub(super) fn passage_bounds(passage: &Passage, fit: margin::Fit) -> Option<(f32, f32, f32, f32)> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for q in &passage.quads {
        let x0 = fit.origin_x + q.x * fit.scale;
        let y0 = fit.origin_y + q.y * fit.scale;
        let x1 = fit.origin_x + (q.x + q.w) * fit.scale;
        let y1 = fit.origin_y + (q.y + q.h) * fit.scale;
        if x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite() {
            min_x = min_x.min(x0);
            min_y = min_y.min(y0);
            max_x = max_x.max(x1);
            max_y = max_y.max(y1);
        }
    }
    if !min_x.is_finite() || !max_x.is_finite() || max_x <= min_x || max_y <= min_y {
        return None;
    }
    Some((
        min_x as f32,
        min_y as f32,
        (max_x - min_x) as f32,
        (max_y - min_y) as f32,
    ))
}

/// Place a contextual toolbar horizontally centered on `bounds` `(x, y, w, h)`,
/// preferring above the selection with `8pt` clearance and flipping below when
/// near the top chrome. Clamped inside safe window edges.
pub(super) fn bar_origin(
    win_w: f32,
    win_h: f32,
    bounds: (f32, f32, f32, f32),
    bar_w: f32,
    bar_h: f32,
) -> (f32, f32) {
    let (bx, by, bw, bh) = bounds;
    let cx = bx + bw / 2.0;
    let max_x = (win_w - EDGE - bar_w).max(EDGE);
    let x = (cx - bar_w / 2.0).clamp(EDGE, max_x);
    let max_y = (win_h - quiet::FOOTER_H - bar_h - BAR_GAP).max(TOP);
    let above = by - bar_h - BAR_GAP;
    let below = by + bh + BAR_GAP;
    let y = if above >= TOP {
        above
    } else if below <= max_y {
        below
    } else {
        above.clamp(TOP, max_y)
    };
    (x, y)
}

fn copy_plain_text(text: &str) {
    if !save_panel::interactive_dialog_allowed() || text.is_empty() {
        return;
    }
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    let content = NSString::from_str(text);
    let kind = NSString::from_str("public.utf8-plain-text");
    board.setString_forType(&content, &kind);
}

fn save_highlight(passage: &Passage) -> bool {
    let path = crate::settings::support_dir().join("annotations.sqlite");
    let Ok(notes) = Notes::open(&path) else {
        return false;
    };
    let ok = notes
        .insert(&NewNote {
            book: passage.book.clone(),
            page: passage.page,
            spine: passage.spine.clone(),
            start: passage.start,
            end: passage.end,
            passage: passage.text.clone(),
            body: String::new(),
            author: LOCAL_AUTHOR.into(),
            quads: passage.quads.clone(),
            text_right: passage.text_right,
        })
        .is_ok();
    if ok {
        spike_pdf::invalidate_saved_marks();
    }
    ok
}

fn clean_search_query(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(80)
        .collect()
}

fn bar_action(
    label: &'static str,
    accent: bool,
    press: impl Fn() + 'static,
) -> nsh_core::element::View {
    view()
        .window_drag(false)
        .h(px(28.0))
        .px(px(9.0))
        .rounded(px(14.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .flex_shrink(0.0)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .hover(|s| {
            if accent {
                s.bg(rgba(0xff4d0018).to_hsla())
            } else {
                s.bg(wash(0.065))
            }
        })
        .active(|s| s.opacity(0.55))
        .transition_colors()
        .duration(masthead::feedback_ms())
        .on_press(press)
        .child(
            text(label)
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if accent {
                    rgb(masthead::ORANGE).to_hsla()
                } else {
                    ink()
                }),
        )
}

fn divider() -> nsh_core::element::View {
    view()
        .w(px(1.0))
        .h(px(14.0))
        .mx(px(2.0))
        .bg(wash(0.10))
        .flex_shrink(0.0)
}

pub(in crate::form) fn text_bar(
    reader: &Reader,
    passage: &Passage,
    fit: margin::Fit,
) -> AnyElement {
    let bounds = passage_bounds(passage, fit).unwrap_or((
        (reader.size.width as f32 - TEXT_BAR_W) / 2.0,
        TOP + 34.0,
        TEXT_BAR_W,
        24.0,
    ));
    let (x, y) = bar_origin(
        reader.size.width as f32,
        reader.size.height as f32,
        bounds,
        TEXT_BAR_W,
        BAR_H,
    );

    let p_hl = passage.clone();
    let stage_hl = reader.stage.clone();
    let p_copy = passage.text.clone();
    let stage_copy = reader.stage.clone();
    let r_note = reader.clone();
    let p_search = clean_search_query(&passage.text);
    let r_search = reader.clone();
    let r_alan = reader.clone();

    glass("slowpage.anchor.selection-bar", 18.0)
        .left(px(x))
        .top(px(y))
        .h(px(BAR_H))
        .px(px(6.0))
        .gap(px(2.0))
        .flex_row()
        .items_center()
        .child(bar_action("高亮", false, move || {
            if save_highlight(&p_hl) {
                stage_hl.command("clear-selection", serde_json::Value::Null);
                stage_hl.command("notes-changed", serde_json::Value::Null);
            }
        }))
        .child(bar_action("笔记", false, move || {
            if r_note.form.get_untracked() == Form::Immersive {
                r_note.compose();
            } else {
                r_note.note.update(|ink| {
                    ink.focus_new = ink.focus_new.saturating_add(1);
                });
            }
        }))
        .child(bar_action("复制", false, move || {
            copy_plain_text(&p_copy);
            stage_copy.command("clear-selection", serde_json::Value::Null);
        }))
        .child(bar_action("搜索", false, move || {
            if p_search.is_empty() {
                return;
            }
            let old = r_search.column.get();
            let (entered, ink) =
                column::enter_find(&old, &r_search.note.get(), &r_search.live.get());
            let typed = column::type_find(&entered, &p_search);
            let next = column::retry_find(&typed);
            send_find(&r_search.stage, &next);
            r_search.column.set(next);
            if ink != r_search.note.get() {
                r_search.note.set(ink);
            }
            r_search
                .stage
                .command("clear-selection", serde_json::Value::Null);
        }))
        .child(divider())
        .child(bar_action("问 Alan", true, move || {
            if r_alan.form.get_untracked() == Form::Immersive {
                r_alan.compose();
            } else {
                r_alan.note.update(|ink| {
                    ink.focus_new = ink.focus_new.saturating_add(1);
                });
            }
            let cur = r_alan.note.get_untracked();
            if cur.new_note.body.trim().is_empty() {
                r_alan.note.set(margin::type_new(&cur, "@alan "));
            }
        }))
        .into_element()
}

pub(in crate::form) fn region_bar(reader: &Reader, rect: RegionRect) -> AnyElement {
    let (x, y) = bar_origin(
        reader.size.width as f32,
        reader.size.height as f32,
        (rect.x, rect.y, rect.w, rect.h),
        REGION_BAR_W,
        BAR_H,
    );
    let s_save = reader.stage.clone();
    let s_copy = reader.stage.clone();
    let s_ask = reader.stage.clone();

    glass("slowpage.anchor.region-bar", 18.0)
        .left(px(x))
        .top(px(y))
        .h(px(BAR_H))
        .px(px(6.0))
        .gap(px(2.0))
        .flex_row()
        .items_center()
        .child(bar_action("存笔记", false, move || {
            s_save.command("region-save", serde_json::Value::Null);
        }))
        .child(bar_action("复制截图", false, move || {
            s_copy.command("region-copy", serde_json::Value::Null);
        }))
        .child(divider())
        .child(bar_action("问 Alan", true, move || {
            s_ask.command("region-ask", serde_json::Value::Null);
        }))
        .into_element()
}

/// Open a newly saved region note directly in Reply mode seeded with `@alan `.
pub(crate) fn open_region_ask(
    hold: Signal<margin::Hold>,
    note: Signal<margin::MarginInk>,
    book: &str,
    note_id: i64,
) {
    hold.update(|h| h.selected = Some(note_id));
    let key = CardKey {
        book: book.to_string(),
        note_id,
        kind: CardKind::Reply,
    };
    let opened = margin::begin_card(&note.get_untracked(), key, "@alan ");
    note.set(opened);
}

#[cfg(test)]
mod tests {
    use super::*;
    use spike_library::margin::Quad;

    #[test]
    fn toolbar_centers_above_selection_on_left_or_right_column() {
        // Left column selection on a 1440x900 spread.
        let (lx, ly) = bar_origin(
            1440.0,
            900.0,
            (220.0, 300.0, 180.0, 22.0),
            TEXT_BAR_W,
            BAR_H,
        );
        assert!((lx - (310.0 - TEXT_BAR_W / 2.0)).abs() < 0.5);
        assert!((ly - (300.0 - BAR_H - BAR_GAP)).abs() < 0.5);

        // Right column selection on the same spread.
        let (rx, ry) = bar_origin(
            1440.0,
            900.0,
            (820.0, 420.0, 200.0, 22.0),
            TEXT_BAR_W,
            BAR_H,
        );
        assert!((rx - (920.0 - TEXT_BAR_W / 2.0)).abs() < 0.5);
        assert!((ry - (420.0 - BAR_H - BAR_GAP)).abs() < 0.5);
        assert!(lx < 500.0 && rx > 700.0);
    }

    #[test]
    fn toolbar_flips_below_when_selection_is_near_top_chrome() {
        let (_, y) = bar_origin(
            1280.0,
            832.0,
            (400.0, TOP + 4.0, 160.0, 20.0),
            TEXT_BAR_W,
            BAR_H,
        );
        assert!((y - (TOP + 4.0 + 20.0 + BAR_GAP)).abs() < 0.5);
    }

    #[test]
    fn toolbar_clamps_horizontally_inside_window_edges() {
        let (left_x, _) = bar_origin(600.0, 600.0, (8.0, 240.0, 40.0, 20.0), TEXT_BAR_W, BAR_H);
        assert_eq!(left_x, EDGE);
        let (right_x, _) = bar_origin(600.0, 600.0, (560.0, 240.0, 32.0, 20.0), TEXT_BAR_W, BAR_H);
        assert_eq!(right_x, 600.0 - EDGE - TEXT_BAR_W);
    }

    #[test]
    fn passage_bounds_unions_multiline_quads() {
        let passage = Passage {
            book: "a.epub".into(),
            gen: 1,
            page: 1,
            spine: "ch1.xhtml".into(),
            start: 0,
            end: 10,
            text: "hello world".into(),
            quads: vec![
                Quad {
                    x: 100.0,
                    y: 50.0,
                    w: 200.0,
                    h: 20.0,
                },
                Quad {
                    x: 40.0,
                    y: 74.0,
                    w: 120.0,
                    h: 20.0,
                },
            ],
            text_right: 300.0,
        };
        let fit = margin::Fit {
            origin_x: 100.0,
            origin_y: 60.0,
            scale: 1.0,
        };
        let (x, y, w, h) = passage_bounds(&passage, fit).expect("bounds");
        assert_eq!((x, y, w, h), (140.0, 110.0, 260.0, 44.0));
    }
}
