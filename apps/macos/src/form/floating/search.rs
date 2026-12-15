//! Keep the field mounted while hits arrive. Only the count, edge markers
//! and optional results list depend on the scan.
use super::*;
pub(super) const WIDTH: f32 = 344.;
const BAR: f32 = 44.;

fn count(find: &column::Find) -> String {
    if find.composing || find.query.trim().is_empty() {
        return String::new();
    }
    if find.hits.is_empty() {
        return match find.phase {
            column::Phase::Idle => "",
            column::Phase::Searching => "搜索中",
            column::Phase::Incomplete => "未完成",
            column::Phase::Done if find.text_units == 0 => "无文本",
            column::Phase::Done => "无结果",
        }
        .into();
    }
    let n = find.hits.len();
    let suffix = match find.phase {
        column::Phase::Searching => "…",
        column::Phase::Incomplete => "+",
        _ => "",
    };
    match find.index {
        Some(i) => format!("{} / {n}{suffix}", i + 1),
        None => format!("{n} 处{suffix}"),
    }
}

impl Reader {
    pub(super) fn search(&self) -> AnyElement {
        let column = self.column;
        let live = self.live;
        let note = self.note;
        let stage = self.stage.clone();
        let close = self.stage.clone();
        let results = self.stage.clone();
        let height = self.size.height as f32;
        let show = signal(false);
        let (top, bar_height) = if inline_search(self.size) {
            ((t::CHROME_H - library::ACTION_H) / 2., library::ACTION_H)
        } else {
            (TOP, BAR)
        };
        let mut bar = glass("slowpage.anchor.find", bar_height / 2.)
            .right(px(EDGE))
            .top(px(top))
            .w(px(WIDTH))
            .h(px(bar_height))
            .px(px(10.))
            .flex_row()
            .items_center()
            .child(tool(
                "搜索结果",
                glyph_box("search", false, 16., None),
                move || show.update(|v| *v = !*v),
            ))
            .child(find::field(column, live, stage.clone()))
            .child(
                view().px(px(5.)).flex_shrink(0.).child(
                    text(move || count(&column.get().find))
                        .font_family(SharedString::from("Menlo"))
                        .text_color(icon_ink())
                        .text_size(px(13.)),
                ),
            );
        for (forward, label) in [(false, "上一个结果"), (true, "下一个结果")] {
            let s = stage.clone();
            let empty = move || column.get().find.hits.is_empty();
            bar = bar.child(
                tool(
                    label,
                    rotated("chevron-down", if forward { 0. } else { 180. }),
                    move || press_find_step(&column, &live, &s, forward),
                )
                .disabled(empty)
                .pointer_events(move || {
                    if empty() {
                        PointerEvents::None
                    } else {
                        PointerEvents::Auto
                    }
                })
                .opacity(move || if empty() { 0.35_f32 } else { 1. }),
            );
        }
        bar = bar.child(tool("关闭搜索", rotated("plus", 45.), move || {
            close_search(column, note, live, &close)
        }));
        view()
            .absolute()
            .inset(px(0.))
            .pointer_events(PointerEvents::BoxNone)
            .child(bar)
            .child(dynamic(move || {
                let c = column.get();
                let mut layer = view()
                    .absolute()
                    .inset(px(0.))
                    .pointer_events(PointerEvents::BoxNone);
                if show.get() || column::find_line(&c).retry {
                    return layer.child(
                        glass("slowpage.anchor.float", 19.)
                            .right(px(EDGE))
                            .top(px(top + bar_height + 6.))
                            .w(px(WIDTH))
                            .h(px((height - TOP - BAR - 60.).min(340.)))
                            .flex_col()
                            .p(px(16.))
                            .child(find::find_results(column, live, results.clone())),
                    );
                }
                if !c.find.composing {
                    FIND_STEP.with(|slot| {
                        slot.replace(Some((column, live, stage.clone())));
                    });
                    layer = layer.child(find_navigation_keys());
                }
                // Cap density by the number of distinct slots, even for very common words.
                let n = c.find.hits.len();
                let span = height - TOP - BAR - 96.;
                let slots = n.min((span / 6.).max(1.) as usize);
                for i in 0..slots {
                    let active = c.find.index.is_some_and(|j| j * slots / n == i);
                    layer = layer.child(
                        view()
                            .absolute()
                            .right(px(6.))
                            .top(px(TOP + BAR + 28. + span * (i as f32 + 0.5) / slots as f32))
                            .w(px(if active { 5. } else { 7. }))
                            .h(px(if active { 12. } else { 2. }))
                            .bg(rgb(masthead::ORANGE).to_hsla())
                            .opacity(if active { 0.95 } else { 0.45 })
                            .rounded(px(2.))
                            .pointer_events(PointerEvents::None),
                    );
                }
                layer
            }))
            .into_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_does_not_claim_a_jump_while_typing() {
        let mut f = column::Find {
            query: "東京".into(),
            phase: column::Phase::Done,
            hits: column::hits_in("東京、東京", "東京", 1, "a", column::IndexKind::Chars),
            ..Default::default()
        };
        assert_eq!(count(&f), "2 处");
        f.index = Some(1);
        assert_eq!(count(&f), "2 / 2");
        f.composing = true;
        assert_eq!(count(&f), "");
    }
}
