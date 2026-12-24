//! Inline footnote / link preview popover and unified bottom-center return pill.
use super::*;
use objc2_app_kit::NSPasteboard;
use objc2_foundation::NSString;

const POPOVER_W: f32 = 324.0;
const POPOVER_MIN_H: f32 = 96.0;
const POPOVER_MAX_H: f32 = 250.0;
const RETURN_PILL_H: f32 = 32.0;
const RETURN_PILL_BOTTOM: f32 = quiet::FOOTER_H + 10.0;

static FOOTNOTE_HOVERED: AtomicBool = AtomicBool::new(false);

pub(crate) fn footnote_hovered() -> bool {
    FOOTNOTE_HOVERED.load(Ordering::Relaxed)
}

pub(crate) fn clear_footnote_hover() {
    FOOTNOTE_HOVERED.store(false, Ordering::Relaxed);
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FootnoteState {
    pub href: String,
    pub label: String,
    pub text: String,
    pub pinned: bool,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReturnState {
    pub label: String,
}

#[derive(Clone, Copy)]
pub(crate) struct FootnoteSignal(pub Signal<Option<FootnoteState>>);

#[derive(Clone, Copy)]
pub(crate) struct ReturnSignal(pub Signal<Option<ReturnState>>);

pub(crate) fn install_link_context() -> (Signal<Option<FootnoteState>>, Signal<Option<ReturnState>>)
{
    let footnote = signal(None);
    let back = signal(None);
    provide_context(FootnoteSignal(footnote));
    provide_context(ReturnSignal(back));
    (footnote, back)
}

pub(crate) fn parse_footnote(value: &serde_json::Value) -> Option<FootnoteState> {
    let obj = value.as_object()?;
    let href = obj.get("href")?.as_str()?.to_string();
    let text = obj.get("text")?.as_str()?.to_string();
    if href.is_empty() || text.is_empty() {
        return None;
    }
    let label = obj
        .get("label")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let pinned = obj.get("pinned").and_then(|v| v.as_bool()).unwrap_or(false);
    let x = obj.get("x")?.as_f64()? as f32;
    let y = obj.get("y")?.as_f64()? as f32;
    let w = obj.get("w")?.as_f64()? as f32;
    let h = obj.get("h")?.as_f64()? as f32;
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
        return None;
    }
    Some(FootnoteState {
        href,
        label,
        text,
        pinned,
        x,
        y,
        w: w.max(8.0),
        h: h.max(12.0),
    })
}

pub(crate) fn parse_return(value: &serde_json::Value) -> Option<ReturnState> {
    let obj = value.as_object()?;
    let label = obj.get("label")?.as_str()?.trim().to_string();
    (!label.is_empty()).then_some(ReturnState { label })
}

fn copy_text(content: &str) {
    if !save_panel::interactive_dialog_allowed() || content.is_empty() {
        return;
    }
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    let s = NSString::from_str(content);
    let kind = NSString::from_str("public.utf8-plain-text");
    board.setString_forType(&s, &kind);
}

fn estimate_popover_height(body: &str) -> f32 {
    // Roughly 19 CJK chars or 36 Latin chars per line inside 296pt inner width.
    let units: f32 = body
        .chars()
        .map(|c| if c.is_ascii() { 0.55 } else { 1.0 })
        .sum();
    let lines = (units / 18.5).ceil().max(1.0);
    (lines * 21.0 + 58.0).clamp(POPOVER_MIN_H, POPOVER_MAX_H)
}

fn mini_action(label: &'static str, accent: bool, press: impl Fn() + 'static) -> impl IntoElement {
    view()
        .h(px(24.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .flex_row()
        .items_center()
        .justify_center()
        .flex_shrink(0.0)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .hover(move |s| {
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
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if accent {
                    rgb(masthead::ORANGE).to_hsla()
                } else {
                    quiet()
                }),
        )
}

pub(in crate::form) fn footnote_popover(size: Window, stage: ElementRef) -> AnyElement {
    let Some(FootnoteSignal(sig)) = use_context::<FootnoteSignal>() else {
        return view().pointer_events(PointerEvents::None).into_element();
    };
    let Some(item) = sig.get() else {
        clear_footnote_hover();
        return view().pointer_events(PointerEvents::None).into_element();
    };
    let est_h = estimate_popover_height(&item.text);
    let (x, y) = selection::bar_origin(
        size.width as f32,
        size.height as f32,
        (item.x, item.y, item.w, item.h),
        POPOVER_W,
        est_h,
    );
    let badge = if item.label.is_empty() || item.label.chars().count() > 6 {
        "注释".to_string()
    } else {
        format!("注释 {}", item.label)
    };
    let copy_body = item.text.clone();
    let follow_href = item.href.clone();
    let stage_follow = stage.clone();
    let stage_leave = stage.clone();
    let pinned = item.pinned;

    glass("slowpage.anchor.footnote-popover", 12.0)
        .left(px(x))
        .top(px(y))
        .w(px(POPOVER_W))
        .max_h(px(POPOVER_MAX_H))
        .p(px(14.0))
        .gap(px(10.0))
        .flex_col()
        .on_mouse_enter(move |_: &MouseEvent| {
            FOOTNOTE_HOVERED.store(true, Ordering::Relaxed);
        })
        .on_mouse_leave(move |_: &MouseEvent| {
            FOOTNOTE_HOVERED.store(false, Ordering::Relaxed);
            if !pinned {
                stage_leave.command("dismiss-footnote", serde_json::Value::Null);
            }
        })
        .child(
            scroll().max_h(px(POPOVER_MAX_H - 72.0)).child(
                text(item.text)
                    .text_size(px(13.5))
                    .line_height(px(21.0))
                    .text_color(ink()),
            ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .pt(px(4.0))
                .border_t(px(1.0))
                .border_color(wash(0.08))
                .child(
                    text(badge)
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(quiet()),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(mini_action("复制", false, move || {
                            copy_text(&copy_body);
                        }))
                        .child(mini_action("前往原文 →", true, move || {
                            clear_footnote_hover();
                            stage_follow
                                .command("follow-link", serde_json::json!({ "href": follow_href }));
                        })),
                ),
        )
        .into_element()
}

pub(in crate::form) fn return_pill(
    left: f32,
    width: f32,
    size: Window,
    stage: ElementRef,
) -> AnyElement {
    let Some(ReturnSignal(sig)) = use_context::<ReturnSignal>() else {
        return view().pointer_events(PointerEvents::None).into_element();
    };
    let Some(ret) = sig.get() else {
        return view().pointer_events(PointerEvents::None).into_element();
    };
    let top = (size.height as f32 - RETURN_PILL_BOTTOM - RETURN_PILL_H).max(TOP);
    let label = format!("← {}", ret.label);
    let stage_back = stage.clone();

    view()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(width))
        .h(px(RETURN_PILL_H))
        .flex_row()
        .items_center()
        .justify_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(
            glass("slowpage.anchor.return-pill", RETURN_PILL_H / 2.0)
                .relative()
                .h(px(RETURN_PILL_H))
                .px(px(13.0))
                .gap(px(8.0))
                .flex_row()
                .items_center()
                .justify_center()
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(label.clone())
                .focusable(true)
                .focus_visible(masthead::focus_ring)
                .hover(|s| s.bg(wash(0.06)))
                .active(|s| s.opacity(0.6))
                .transition_colors()
                .duration(masthead::feedback_ms())
                .on_press(move || {
                    stage_back.command("return-place", serde_json::Value::Null);
                })
                .child(
                    text(label)
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ink()),
                )
                .child(
                    text("⌘[")
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(quiet()),
                ),
        )
        .into_element()
}
