//! Reading-mode chrome, find navigation/status, and margin orchestration.

use super::*;

pub(super) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn reading_place(
    live: &spike_library::margin::LivePage,
) -> spike_library::column::Place {
    if live.spine.is_empty() {
        return spike_library::column::Place {
            href: String::new(),
            page: live.page,
            offset: 0,
        };
    }
    let place = crate::web::reader_place();
    spike_library::column::Place {
        href: if place.href.is_empty() {
            live.spine.clone()
        } else {
            place.href
        },
        page: if place.page == 0 {
            live.page
        } else {
            place.page
        },
        offset: place.offset,
    }
}

fn load_marks(column: &spike_library::column::Column) -> spike_library::column::Column {
    let path = crate::settings::support_dir().join("annotations.sqlite");
    match spike_library::column::Marks::open(&path) {
        Ok(marks) => {
            let rows = marks.list(&column.book).unwrap_or_default();
            spike_library::column::reload(column, rows)
        }
        Err(_) => column.clone(),
    }
}

pub(super) fn send_find(stage: &ElementRef, column: &spike_library::column::Column) {
    stage.command(
        "find",
        serde_json::json!({
            "book": column.book,
            "query": column.find.query,
            "generation": column.find.generation,
        }),
    );
}

pub(crate) fn press_find_step(
    column: &Signal<spike_library::column::Column>,
    live: &Signal<spike_library::margin::LivePage>,
    stage: &ElementRef,
    forward: bool,
) {
    if column.get().mode != spike_library::column::Mode::Find {
        return;
    }
    let place = reading_place(&live.get());
    let (next, hit) = spike_library::column::step(&column.get(), forward, &place);
    if let Some(hit) = hit.as_ref() {
        send_jump(stage, hit);
    }
    commit_column(column, next);
}

pub(crate) fn send_jump(stage: &ElementRef, hit: &spike_library::column::Hit) {
    stage.command(
        "jump",
        serde_json::json!({
            "href": hit.href,
            "page": hit.page,
            "offset": hit.start,
            "end": hit.end,
        }),
    );
}

pub(crate) fn send_landing(stage: &ElementRef, hit: &spike_library::column::Hit) {
    stage.command(
        "jump",
        serde_json::json!({
            "href": hit.href,
            "page": hit.page,
            "offset": hit.start,
            "end": hit.end,
            "landing": true,
        }),
    );
}

pub(crate) fn commit_column(
    column: &Signal<spike_library::column::Column>,
    next: spike_library::column::Column,
) {
    let settled = spike_library::column::observe_nav(&column.get(), &next);
    if settled != column.get() {
        column.set(settled);
    }
}

pub fn apply_find_status(
    column: &spike_library::column::Column,
    value: &serde_json::Value,
    here: &spike_library::column::Place,
) -> (
    spike_library::column::Column,
    Option<spike_library::column::Hit>,
) {
    let Some(find) = value.get("find") else {
        return (column.clone(), None);
    };
    if find.is_null() {
        return (column.clone(), None);
    }
    let kind = |name: &str| {
        if name == "chars" {
            spike_library::column::IndexKind::Chars
        } else {
            spike_library::column::IndexKind::Utf16
        }
    };
    let hits = find
        .get("hits")
        .and_then(|hits| hits.as_array())
        .map(|hits| {
            hits.iter()
                .filter_map(|hit| {
                    Some(spike_library::column::Hit {
                        page: hit.get("page")?.as_u64()? as u32,
                        href: hit.get("href")?.as_str()?.to_string(),
                        start: hit.get("start")?.as_u64()? as u32,
                        end: hit.get("end")?.as_u64()? as u32,
                        kind: kind(hit.get("kind").and_then(|k| k.as_str()).unwrap_or("utf16")),
                        snippet: hit.get("snippet")?.as_str()?.to_string(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let scan = spike_library::column::Scan {
        book: find
            .get("book")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        query: find
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        generation: find.get("generation").and_then(|v| v.as_u64()).unwrap_or(0),
        hits,
        seen: find.get("seen").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        total: find.get("total").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        text_units: find.get("text_units").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        empty_units: find
            .get("empty_units")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
        failed_units: find
            .get("failed_units")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
        done: find.get("done").and_then(|v| v.as_bool()).unwrap_or(false),
        nav: find
            .get("nav")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .max(spike_library::column::nav_epoch()),
    };
    spike_library::column::on_scan_publish(column, &scan, here)
}

/// Back control and the optional contents sidebar while reading.
/// The root ignores hits, so page clicks reach the native stage.
pub fn reading_chrome(
    form: Signal<Form>,
    title_opacity: Signal<f32>,
    selected: Signal<SelectId>,
    window: Signal<Window>,
    chrome: Signal<crate::tokens::ChromeIn>,
    library: Signal<LibraryIn>,
    menu: Signal<bool>,
    query: Signal<String>,
    ease: Signal<u64>,
    on_peer: impl Fn(Peer) + Clone + 'static,
    on_back: impl Fn() + Clone + 'static,
    stage: ElementRef,
) -> impl IntoElement {
    let sidebar_shown = computed(move || {
        let _ = ease.get();
        let current = form.get();
        current != Form::Immersive && marginalia::reading_sidebar_width_for(current) > 0.5
    });
    let panel = dynamic({
        let on_back = on_back.clone();
        move || {
            let current = form.get();
            if current == Form::Immersive {
                return view().into_element();
            }
            let chrome_now = quiet::reading_row(chrome.get());
            let seats = reading_chrome_seats(chrome_now);
            if !sidebar_shown.get() {
                return sidebar_toggle_button(
                    crate::tokens::chrome_row(chrome_now),
                    form,
                    Some(stage.clone()),
                    Some(seats.sidebar_toggle.x),
                );
            }
            let size = window.get();
            let placed = place(
                &PlaceIn {
                    form: current,
                    window: size,
                    chrome: chrome_now,
                },
                &library.get(),
            );
            let mut layer = view()
                .absolute()
                .inset(px(0.0))
                .pointer_events(PointerEvents::BoxNone);
            if !crate::material::base_shows() {
                layer = layer.child(
                    view()
                        .absolute()
                        .left(px(0.0))
                        .top(px(0.0))
                        .w(move || {
                            let _ = ease.get();
                            px(marginalia::reading_sidebar_width_for(form.get()) as f32)
                        })
                        .h_full()
                        .pointer_events(PointerEvents::Auto)
                        .bg_linear_to_b()
                        .gradient_from(rgb(crate::tokens::FIELD_TOP).to_hsla())
                        .gradient_to(rgb(crate::tokens::FIELD_BOTTOM).to_hsla()),
                );
            }
            layer
                .child(sidebar_pane(
                    placed.sidebar,
                    &placed,
                    form,
                    selected,
                    menu,
                    ease,
                    true,
                    query,
                    on_peer.clone(),
                    Some(stage.clone()),
                    on_back.clone(),
                    Some(seats.sidebar_toggle.x),
                ))
                .into_element()
        }
    });
    let pair = dynamic(move || {
        let seats = reading_chrome_seats(quiet::reading_row(chrome.get()));
        reading_back_button(seats.pair, on_back.clone(), title_opacity)
    });
    view()
        .absolute()
        .inset(px(0.0))
        .pointer_events(PointerEvents::BoxNone)
        .child(panel)
        .child(pair)
}

fn reading_back_button(
    seat: Rect,
    on_back: impl Fn() + Clone + 'static,
    alpha: Signal<f32>,
) -> AnyElement {
    let group = view()
        .test_id("slowpage.anchor.back")
        .opacity(alpha)
        .pointer_events(move || chrome_events(alpha.get()))
        .absolute()
        .left(px(seat.x as f32))
        .top(px(seat.y as f32))
        .w(px(seat.w as f32))
        .h(px(seat.h as f32))
        .rounded(px(seat.h as f32 / 2.))
        .bg(wash(0.045));
    let back = view()
        .h_full()
        .rounded(px(seat.h as f32 / 2.))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label("返回")
        .role(AccessibilityRole::Button)
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .hover(|s| s.bg(wash(0.06)))
        .active(|s| s.opacity(0.65))
        .transition_colors()
        .duration(masthead::feedback_ms())
        .on_press(move || on_back())
        .w(px(crate::tokens::READER_CELL))
        .tooltip(hint("返回"))
        .child(
            view()
                .rotate(deg(90.))
                .child(glyph_box("chevron-down", false, 17., None)),
        );
    group.child(back).into_element()
}

pub fn reading_margin(
    form: Signal<Form>,
    window: Signal<Window>,
    chrome: Signal<crate::tokens::ChromeIn>,
    stage: ElementRef,
    ease: Signal<u64>,
    card_ease: Signal<u64>,
    live: Signal<spike_library::margin::LivePage>,
    hold: Signal<spike_library::margin::Hold>,
    fault: Signal<String>,
    writing: Signal<bool>,
    note: Signal<spike_library::margin::MarginInk>,
    book_gen: Signal<u64>,
    measures: Signal<Vec<spike_library::margin::FreshMeasure>>,
    column: Signal<spike_library::column::Column>,
    title_opacity: Signal<f32>,
    turns: Signal<quiet::Turns>,
) -> AnyElement {
    let _form = form.get();
    if matches!(_form, Form::Full { .. }) {
        return view().pointer_events(PointerEvents::None).into_element();
    }
    let _note = note.get();
    let size = window.get();
    let row = chrome.get();
    let trip = crate::ease::current();
    let frame = marginalia::stage_frame(size, trip);
    let expired = column.with_untracked(|c| spike_library::column::expire_undo(c, now_ms()));
    if column.with_untracked(|c| *c != expired) {
        column.set(expired);
    }
    let mode = column.with_untracked(|c| c.mode);
    let column_rect = marginalia::column_rect_for(size, mode);
    let live_now = live.get();
    let mut live_for_page = live_now.clone();
    live_for_page.moving = live_for_page.moving || trip.moving();
    let page_hold = hold.with_untracked(|h| spike_library::margin::reconcile(h, &live_for_page));
    let loaded = if page_hold.spine.is_empty() {
        load_margin(&page_hold.book, page_hold.page, "")
    } else {
        load_spine(&page_hold.book, &page_hold.spine)
    };
    let (mut notes, error) = match loaded {
        Ok(notes) if page_hold.spine.is_empty() => (notes, String::new()),
        Ok(notes) => (
            measures
                .with_untracked(|m| spike_library::margin::epub_shown(&notes, m, page_hold.page)),
            String::new(),
        ),
        Err(err) => (Vec::new(), err),
    };
    if fault.with_untracked(|cur| *cur != error) {
        fault.set(error);
    }
    let margin_x = frame.margin.map(|rect| rect.x).unwrap_or(0.0);
    let editor = note.with_untracked(|ink| card_editor_height(ink, &notes, &page_hold.book));
    let paper = use_context::<crate::layout::Controls>()
        .and_then(|c| c.pdf_view.get_untracked())
        .filter(|_| live_now.page_w > 0. && live_now.page_h > 0.)
        .map_or(frame.page, |v| {
            let p = v.place(frame.page, live_now.page_w, live_now.page_h);
            for note in &mut notes {
                note.quads.retain(|q| p.shows(q));
            }
            p.paper
        });
    let settled = hold.with_untracked(|h| {
        settle_margin(
            h,
            &live_now,
            trip.moving(),
            &paper,
            margin_x,
            size.height,
            &notes,
            editor,
        )
    });
    if crate::card_ease::take_redraw() {
        stage.redraw();
    }
    if hold.with_untracked(|h| *h != settled.hold) {
        hold.set(settled.hold);
    }
    let scene = settled.scene;
    let mut root = view()
        .absolute()
        .size_full()
        .pointer_events(PointerEvents::BoxNone);
    if _form == Form::Immersive {
        return floating::Reader {
            size,
            stage,
            form,
            hold,
            note,
            live,
            column,
            writing,
            book_gen,
        }
        .layer(
            &notes,
            settled.fit,
            turns.get(),
            title_opacity,
            live_for_page.moving,
            1.0,
        );
    }
    if !live_for_page.moving && live_now.page > 0 {
        root = root.child(quiet::controls_in(
            frame.card.x,
            frame.card.w,
            size.height,
            turns.get(),
            stage.clone(),
        ));
        let ink_now = note.get();
        let passage = ink_now.new_note.passage.as_ref().filter(|p| {
            p.book == live_now.book && p.page == live_now.page && p.spine == live_now.spine
        });
        let reader = floating::Reader {
            size,
            stage: stage.clone(),
            form,
            hold,
            note,
            live,
            column,
            writing,
            book_gen,
        };
        if let Some(passage) = passage.filter(|_| ink_now.new_note.fingerprint.is_none()) {
            root = root.child(floating::selection::text_bar(&reader, passage, settled.fit));
        } else if let Some(rect) =
            use_context::<floating::selection::RegionSignal>().and_then(|s| s.0.get())
        {
            root = root.child(floating::selection::region_bar(&reader, rect));
        }
        root = root.child(floating::footnote::footnote_popover(size, stage.clone()));
        root = root.child(floating::footnote::return_pill(
            frame.card.x as f32,
            frame.card.w as f32,
            size,
            stage.clone(),
        ));
    }
    if column_rect.is_some() {
        root = marginalia::attach_drawer(
            root,
            size,
            mode,
            frame.covers,
            paper,
            margin_x,
            editor,
            ease,
            card_ease,
            live,
            live_now,
            hold,
            note,
            book_gen,
            column,
            stage.clone(),
            notes,
            page_hold.book,
            scene,
        );
    }
    if frame.panel_toggle {
        root = root.child(margin_toggle(
            form.clone(),
            row,
            size.width,
            stage.clone(),
            note.clone(),
        ));
    }
    root = root.child(immersive_button(
        form,
        crate::ease::button_seat(size.width, f64::from(row.top.max(0.0))),
        frame.plate,
        title_opacity,
        stage,
    ));
    root.into_element()
}

pub(super) fn press_column_mode(
    mode: spike_library::column::Mode,
    column: &Signal<spike_library::column::Column>,
    note: &Signal<spike_library::margin::MarginInk>,
    live: &Signal<spike_library::margin::LivePage>,
    stage: &ElementRef,
) {
    let current = column.get();
    let was_find = current.mode == spike_library::column::Mode::Find;
    match mode {
        spike_library::column::Mode::Notes => {
            column.set(spike_library::column::enter_notes(&current))
        }
        spike_library::column::Mode::Marks => {
            let (next, ink) = spike_library::column::enter_marks(&current, &note.get());
            column.set(load_marks(&next));
            note.set(ink);
        }
        spike_library::column::Mode::Find => {
            floating::open_search(*column, *note, *live, stage);
        }
    }
    if was_find && mode != spike_library::column::Mode::Find {
        stage.command("find-stop", serde_json::json!(null));
    }
}
