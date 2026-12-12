use super::*;
pub(super) fn find_list(
    column: Signal<spike_library::column::Column>,
    live: Signal<spike_library::margin::LivePage>,
    stage: ElementRef,
) -> AnyElement {
    let current = column.get();
    let focus = current.find.focus;
    let list = view().w_full().flex().flex_col().gap(px(8.0)).child(
        nsh_core::element::input()
            .key(format!("book-find-{focus}"))
            .auto_focus(current.mode == spike_library::column::Mode::Find)
            .w_full()
            .h(px(28.0))
            .font_family(SharedString::from(crate::tokens::FONT_STACK))
            .text_size(px(crate::tokens::BODY_SIZE))
            .font_weight(crate::tokens::BODY_WEIGHT)
            .text_color(ink())
            .placeholder_color(quiet())
            .placeholder("查找正文")
            .auto_correct(false)
            .bg(transparent_black())
            .submit_behavior(SubmitBehavior::Submit)
            .value({
                let column = column.clone();
                move || column.get().find.draft.clone()
            })
            .on_change({
                let column = column.clone();
                let stage = stage.clone();
                move |text: &str| {
                    let before = column.get();
                    let next = spike_library::column::type_find(&before, text);
                    if next.find.generation != before.find.generation {
                        send_find(&stage, &next);
                    }
                    column.set(next);
                }
            })
            .on_composition_change({
                let column = column.clone();
                let stage = stage.clone();
                move |event: &Composition| {
                    let before = column.get();
                    let next = spike_library::column::compose_find(&before, event.composing);
                    if next.find.generation != before.find.generation {
                        send_find(&stage, &next);
                    }
                    column.set(next);
                }
            })
            .on_submit({
                let column = column.clone();
                let live = live.clone();
                let stage = stage.clone();
                move |text: &str| {
                    let mut current = column.get();
                    if current.find.draft != text && !current.find.composing {
                        current = spike_library::column::type_find(&current, text);
                    }
                    let place = reading_place(&live.get());
                    let generation = current.find.generation;
                    let pending = current.find.pending;
                    let (next, hit) = spike_library::column::find_return(&current, &place);
                    if next.find.generation != generation || next.find.pending && !pending {
                        send_find(&stage, &next);
                    }
                    if let Some(hit) = hit {
                        send_jump(&stage, &hit);
                    }
                    commit_column(&column, next);
                }
            }),
    );
    list.child(dynamic(move || find_results(column, live, stage.clone())))
        .into_element()
}
pub(super) fn find_results(
    column: Signal<spike_library::column::Column>,
    live: Signal<spike_library::margin::LivePage>,
    stage: ElementRef,
) -> AnyElement {
    let current = column.get();
    let line = spike_library::column::find_line(&current);
    let mut list = view().w_full().flex().flex_col().gap(px(8.0));
    if !line.text.is_empty() {
        list = list.child(
            line!(
                line.text.clone(),
                crate::tokens::LABEL_SIZE,
                crate::tokens::BODY_WEIGHT,
                quiet(),
                0.0_f32
            )
            .line_height(px(16.0)),
        );
    }
    if line.retry {
        list = list.child(
            view()
                .on_press({
                    let column = column.clone();
                    let stage = stage.clone();
                    move || {
                        let next = spike_library::column::retry_find(&column.get());
                        send_find(&stage, &next);
                        column.set(next);
                    }
                })
                .child(
                    line!(
                        "重试",
                        crate::tokens::BODY_SIZE,
                        crate::tokens::NAME_WEIGHT,
                        ink(),
                        0.0_f32
                    )
                    .line_height(px(18.0)),
                ),
        );
    }
    for (index, hit) in current.find.hits.iter().enumerate() {
        let hit = hit.clone();
        let chosen = current.find.index == Some(index);
        list = list.child(
            view()
                .on_press({
                    let column = column.clone();
                    let live = live.clone();
                    let stage = stage.clone();
                    move || {
                        let place = reading_place(&live.get());
                        let (next, hit) =
                            spike_library::column::choose(&column.get(), index, &place);
                        if let Some(hit) = hit {
                            send_jump(&stage, &hit);
                        }
                        commit_column(&column, next);
                    }
                })
                .child(
                    line!(
                        hit.snippet.clone(),
                        crate::tokens::BODY_SIZE,
                        if chosen {
                            crate::tokens::NAME_WEIGHT
                        } else {
                            crate::tokens::BODY_WEIGHT
                        },
                        ink(),
                        0.0_f32
                    )
                    .line_height(px(18.0)),
                ),
        );
    }
    if current.find.composing {
        list.into_element()
    } else {
        FIND_STEP.with(|slot| {
            slot.replace(Some((column, live, stage)));
        });
        view()
            .w_full()
            .flex()
            .flex_col()
            .child(find_navigation_keys())
            .child(list)
            .into_element()
    }
}
