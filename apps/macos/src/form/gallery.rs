//! A book occupies one place in the collection. Sort and presentation are
//! local to this window and never reorder the most-recent history on Home.
use super::*;
use crate::sources::cloud::{Downloads, Unavailable};
use crate::tokens as t;
use nsh_ui_sdk::{
    use_disclosure_parts, use_tabs_parts, AgentItem, AgentViewExt, DisclosurePartsConfig,
    TabsPartsConfig,
};

#[derive(Clone, Copy)]
pub(super) struct Browse {
    pub selected: Signal<SelectId>,
    order: Signal<String>,
    mode: Signal<String>,
    pub(super) tools: Signal<bool>,
    pub(super) adding: Signal<bool>,
    pub(super) sorting: Signal<bool>,
}

pub(crate) fn install(selected: Signal<SelectId>, query: Signal<String>) {
    masthead::install();
    let browse = Browse {
        selected,
        order: signal("recent".into()),
        mode: signal("grid".into()),
        tools: signal(false),
        adding: signal(false),
        sorting: signal(false),
    };
    provide_context(browse);
    library::feedback::install_cover_progress();
    let previous = RefCell::new(None);
    effect(move || {
        let next = (
            selected.get(),
            query.get(),
            browse.order.get(),
            browse.mode.get(),
        );
        if previous.borrow().as_ref() == Some(&next) {
            return;
        }
        if previous.replace(Some(next)).is_some() {
            browse.tools.set(false);
            browse.sorting.set(false);
            restore_shelf_scroll(0.0);
            SHELF_SCROLL.with(|slot| {
                if let Some(shelf) = slot.borrow().as_ref() {
                    shelf.scroll_to(point(px(0.0), px(0.0)), false);
                }
            });
        }
    });
}

pub(crate) fn search_action() -> impl Fn() {
    let browse = use_context::<Browse>();
    let home = use_context::<home::Home>();
    let next = use_context::<next::Next>();
    move || {
        let (Some(browse), Some(home)) = (browse, home) else {
            return;
        };
        if next.is_some_and(|nav| nav.active.get_untracked()) {
            return;
        }
        browse.tools.set(false);
        browse.sorting.set(false);
        if home.shown.get_untracked() {
            home.browse(true, true);
        } else if home.focus_search.get_untracked() {
            if let Some(input) = nsh_ui_sdk::use_part::<nsh_ui_sdk::InputParts>("library-search") {
                input.focus();
            }
        } else {
            home.focus_search.set(true);
        }
    }
}

pub(crate) fn dismiss_action(
    query: Signal<String>,
    catalog: Signal<spike_library::Catalog>,
) -> impl Fn() -> bool + Copy {
    let browse = use_context::<Browse>();
    let home = use_context::<home::Home>();
    let next = use_context::<next::Next>();
    let activity = use_context::<crate::sources::Activity>();
    move || {
        let (Some(browse), Some(home)) = (browse, home) else {
            return false;
        };
        if let Some(nav) = next.filter(|nav| nav.active.get_untracked()) {
            nav.close();
            return true;
        }
        for (open, search) in [
            (browse.tools, false),
            (browse.sorting, false),
            (home.focus_search, true),
        ] {
            if open.get_untracked() {
                open.set(false);
                if search {
                    query.set(String::new());
                }
                return true;
            }
        }
        if let Some(activity) = activity.filter(|a| untracked(|| a.importing())) {
            activity.cancel();
            return true;
        }
        if !home.dismissed.get_untracked() && catalog.with_untracked(|c| c.notice().is_some()) {
            home.dismissed.set(true);
            return true;
        }
        false
    }
}

pub(super) fn standalone(placed: &Placement) -> bool {
    placed.sidebar.is_none() && placed.chat.is_none() && placed.face != CardFace::Page
}

const ORDER: &[(&str, &str)] = &[("recent", "最近"), ("title", "书名"), ("author", "作者")];
const MODE: &[(&str, &str)] = &[("grid", "网格"), ("editions", "书衣"), ("list", "列表")];
pub(super) const MODE_COUNT: f32 = MODE.len() as f32;
const ORDER_ITEM: f32 = 34.;
const ORDER_W: f32 = 96.;
pub(super) const OPEN_W: f32 = 28. + ORDER_ITEM * ORDER.len() as f32;

fn sort_trigger(browse: Browse, current: &str) -> AnyElement {
    let parts = use_disclosure_parts(
        DisclosurePartsConfig::from_signal("shelf-sort", "排序方式", browse.sorting)
            .section("Library"),
    );
    nsh_ui_sdk::bind_presence_element("shelf-sort", parts.trigger_ref());
    let expanded = browse.sorting.get();
    let mut button = view()
        .w(px(if expanded { 28. } else { ORDER_W }))
        .h(px(t::TOOL_H))
        .flex_shrink(0.)
        .rounded(px(t::TOOL_RADIUS))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(t::TOOL_GAP))
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .hover(|s| s.bg(wash(0.055)))
        .active(|s| s.opacity(0.6))
        .child(glyph_box("sort-desc", false, t::SORT_ICON, Some("565655")));
    let name = ORDER
        .iter()
        .find(|(key, _)| *key == current)
        .map_or("最近", |item| item.1);
    if !expanded {
        let order_label = if name == "最近" {
            "最近阅读"
        } else {
            name
        };
        remember_font(order_label, 14., FontWeight::NORMAL);
        button = button.child(text(order_label).text_size(px(14.)).text_color(ink()));
    }
    parts
        .bind_trigger_with_test_id(
            button.tooltip(hint(format!("排序方式 · {name}"))),
            "排序方式",
        )
        .into_element()
}

pub(super) fn controls(browse: Browse, mode: bool) -> AnyElement {
    let (id, label, options, value) = if mode {
        ("shelf-view", "书库视图", MODE, browse.mode)
    } else {
        ("shelf-order", "书库排序", ORDER, browse.order)
    };
    let parts = use_tabs_parts(
        TabsPartsConfig::new(
            id,
            label,
            options
                .iter()
                .map(|&(key, name)| AgentItem::new(key, name))
                .collect(),
            move || untracked(|| value.try_get()).unwrap_or_default(),
            move |key| {
                if !options.iter().any(|&(k, _)| k == key) {
                    return Err("Unknown shelf option".into());
                }
                browse.sorting.try_set(false);
                value
                    .try_set(key.to_owned())
                    .then_some(())
                    .ok_or_else(|| "Library closed".into())
            },
        )
        .section("Library"),
    );
    let current = value.get();
    let mut group = if mode {
        let index = options
            .iter()
            .position(|(key, _)| *key == current)
            .unwrap_or_default();
        masthead::pill("slowpage.anchor.modes").child(masthead::selection(true, index))
    } else {
        view().flex().flex_row().items_center().flex_shrink(0.0)
    };
    let trigger = if mode {
        None
    } else {
        let button = sort_trigger(browse, &current);
        if !browse.sorting.get() {
            if crate::sources::importing() {
                return button;
            }
            return view()
                .w(px(OPEN_W))
                .flex()
                .flex_row()
                .justify_end()
                .child(button)
                .into_element();
        }
        Some(button)
    };
    for &(key, name) in options {
        let active = key == current;
        let mut item = view()
            .h(px(if mode { t::SEG_BTN_H } else { t::TOOL_H }))
            .w(px(if mode { t::SEG_BTN_W } else { ORDER_ITEM }))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(if mode { t::SEG_BTN_RADIUS } else { 8.0 }))
            .focusable(true)
            .focus_visible(masthead::focus_ring)
            .active(|s| s.opacity(0.66))
            .transition_colors()
            .duration(masthead::feedback_ms());
        if active {
            item = if mode {
                item
            } else {
                item.child(
                    view()
                        .absolute()
                        .bottom(px(0.0))
                        .w(px(18.0))
                        .h(px(2.0))
                        .bg(rgb(masthead::ORANGE).to_hsla()),
                )
            };
        } else {
            item = item.hover(|s| s.bg(wash(0.045)));
        }
        let icon = mode
            .then(|| {
                crate::icons::glyph_ink(
                    if key == "editions" { "book" } else { key },
                    if active { "1D1D1F" } else { "6E6E73" },
                )
            })
            .flatten();
        if let Some(path) = icon {
            item = crate::hover_warmup::attach_group_tooltip(
                item.child(image(path).size(px(t::VIEW_ICON))),
                crate::hover_warmup::GROUP_LIBRARY_TOOLBAR,
                (*key).to_string(),
                name,
                nsh_core::overlay::Align::Center,
            );
        } else {
            item = item.child(
                text(name)
                    .text_size(px(t::TOOL_SIZE))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active { ink() } else { icon_ink() }),
            );
        }
        group = group.child(parts.bind_trigger_with_test_id(item, key, name));
    }
    let options = parts
        .bind_list_with_test_id(group)
        .agent_presence_target(id);
    if let Some(trigger) = trigger {
        view()
            .flex()
            .flex_row()
            .items_center()
            .child(trigger)
            .child(options)
            .into_element()
    } else {
        options.into_element()
    }
}

pub(super) fn arrange(library: &mut LibraryIn) -> bool {
    if matches!(
        library.selected,
        SelectId::Notes | SelectId::Settings | SelectId::Want
    ) {
        return false;
    }
    let Some(browse) = use_context::<Browse>() else {
        return false;
    };
    match browse.order.get().as_str() {
        "title" => library
            .covers
            .sort_by_cached_key(|b| b.title.to_lowercase()),
        "author" => library.covers.sort_by_cached_key(|b| {
            (
                b.author.trim().is_empty(),
                b.author.to_lowercase(),
                b.title.to_lowercase(),
            )
        }),
        _ => {}
    }
    let mode = browse.mode.get();
    library.jackets = mode == "editions";
    mode == "list"
}

fn detail(card: &CoverCard) -> String {
    if let Some(label) = &card.unavailable {
        return match label {
            Unavailable::Other(label) => label.clone(),
            Unavailable::Cloud(Some(id)) => use_context::<Downloads>()
                .map_or_else(|| "iCloud · 点按下载".into(), |d| d.label(id)),
            Unavailable::Cloud(None) => "请在 Apple Books 中下载".into(),
        };
    }
    let mut fields = Vec::new();
    if card.pdf {
        fields.push("PDF".to_owned());
    }
    if !card.position.is_empty() {
        fields.push(card.position.clone());
    }
    if let Some(p) = card.percent {
        fields.push(format!("{p}%"));
    }
    if card.read_count > 0 {
        fields.push(format!("已读 {} 遍", card.read_count));
    }
    fields.join("  ·  ")
}

fn target(card: &CoverCard, open: impl Fn(String, CoverFrom) + 'static) -> nsh_core::element::View {
    let item = view()
        .flex_shrink(0.0)
        .accessible(true)
        .label(card.title.clone());
    if let Some(path) = card
        .open_path
        .clone()
        .filter(|_| card.unavailable.is_none())
    {
        item.role(AccessibilityRole::Button)
            .focusable(true)
            .focus_visible(masthead::focus_ring)
            .active(|s| s.opacity(0.72))
            .on_press(move || open(path.clone(), CoverFrom::Shelf))
    } else if let (Some(Unavailable::Cloud(Some(id))), Some(downloads)) =
        (&card.unavailable, use_context::<Downloads>())
    {
        let id = id.clone();
        let home = use_context::<home::Home>();
        let item = item.role(AccessibilityRole::Button).label(format!(
            "{}，{}",
            card.title,
            downloads.label(&id)
        ));
        if downloads.busy(&id) {
            return item.disabled(true).accessibility_state(AccessibilityState {
                busy: true,
                ..Default::default()
            });
        }
        let open = std::rc::Rc::new(open);
        item.focusable(true)
            .focus_visible(masthead::focus_ring)
            .active(|s| s.opacity(0.72))
            .on_press(move || {
                let open = open.clone();
                downloads.open(&id, move |path| {
                    if crate::visit::on_library() && !home.is_some_and(|h| h.shown.get_untracked())
                    {
                        open(path, CoverFrom::Shelf);
                    }
                });
            })
    } else {
        item.role(AccessibilityRole::Button)
            .disabled(true)
            .accessibility_state(library::inactive())
            .opacity(0.62)
    }
}

// Measure actual laid-out glyphs and their viewport separately. The long
// line lives outside flex flow, so neither hover nor a resize moves the shelf.
#[derive(Clone, Copy)]
pub(super) struct Title {
    over: Signal<bool>,
    viewport: Signal<f32>,
    line: Signal<f32>,
}
impl Title {
    pub fn new() -> Self {
        Self {
            over: signal(false),
            viewport: signal(0.),
            line: signal(0.),
        }
    }
    pub fn bind(self, view: nsh_core::element::View) -> nsh_core::element::View {
        view.on_mouse_enter(move |_: &MouseEvent| self.over.set(true))
            .on_mouse_leave(move |_: &MouseEvent| self.over.set(false))
    }
    fn distance(self) -> f32 {
        let width = self.viewport.get();
        if width <= 0. || !self.over.get() {
            return 0.;
        }
        (self.line.get() - width).max(0.)
    }
    pub fn show(
        self,
        value: &str,
        size: f32,
        weight: FontWeight,
        normal: AnyElement,
    ) -> AnyElement {
        self.styled(
            value,
            size,
            weight,
            normal,
            t::FONT_STACK,
            ink(),
            (size * 1.32).ceil(),
        )
    }
    pub fn styled(
        self,
        value: &str,
        size: f32,
        weight: FontWeight,
        normal: AnyElement,
        family: &'static str,
        color: Hsla,
        height: f32,
    ) -> AnyElement {
        if crate::material::reduce_motion() {
            return normal;
        }
        view()
            .w_full()
            .min_w(px(0.))
            .relative()
            .overflow_hidden()
            .on_layout(move |bounds: &Bounds<Points>| self.viewport.set(bounds.size.width.0))
            .child(
                view()
                    .w_full()
                    .opacity(move || if self.distance() > 1. { 0_f32 } else { 1. })
                    .child(normal),
            )
            .child(
                view()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .pointer_events(PointerEvents::None)
                    .opacity(move || if self.distance() > 1. { 1_f32 } else { 0. })
                    .translate_x(move || DefiniteLength::from(px(-self.distance())))
                    .transition_transform()
                    .ease_linear()
                    .duration(move || self.distance() * 25.)
                    .delay(move || if self.over.get() { 400_f32 } else { 0_f32 })
                    .child(
                        view()
                            .flex_shrink(0.)
                            .on_layout(move |bounds: &Bounds<Points>| {
                                self.line.set(bounds.size.width.0)
                            })
                            .child(
                                text(value.to_owned())
                                    .accessible(false)
                                    .font_family(SharedString::from(family))
                                    .text_size(px(size))
                                    .font_weight(weight)
                                    .text_color(color)
                                    .line_height(px(height))
                                    .whitespace_nowrap(),
                            ),
                    ),
            )
            .into_element()
    }
}

fn caption(value: String, strong: bool, lines: u32) -> AnyElement {
    let size = if strong {
        t::SHELF_TITLE_SIZE
    } else {
        t::SHELF_META_SIZE
    };
    view()
        .min_w(px(0.0))
        .w_full()
        .child(
            text(value.clone())
                .w_full()
                .text_size(px(size))
                .font_weight(if strong {
                    t::SHELF_TITLE_WEIGHT
                } else {
                    t::BODY_WEIGHT
                })
                .text_color(if strong { ink() } else { icon_ink() })
                .font_family(SharedString::from(t::FONT_STACK))
                .line_height(px(if strong { 21.0 } else { 17.0 }))
                .number_of_lines(lines)
                .accessible(true)
                .label(value),
        )
        .into_element()
}

const JACKET_STATUS_H: f32 = 32.;

pub(super) fn grid_for_view(width: f32, jackets: bool) -> spike_library::ShelfGrid {
    let mut grid = spike_library::shelf_grid(width);
    if jackets {
        // The jacket already carries title and author. Reserve just one status line.
        grid.caption_h = JACKET_STATUS_H;
    }
    grid
}

pub(super) fn cover_tile(
    card: &CoverCard,
    open: impl Fn(String, CoverFrom) + 'static,
    grid: spike_library::ShelfGrid,
    jackets: bool,
) -> AnyElement {
    let title = Title::new();
    let mut lines = view()
        .h(px(grid.caption_h))
        .w_full()
        .pt(px(if jackets { 10. } else { 16. }))
        .flex()
        .flex_col()
        .gap(px(2.0));
    if !jackets {
        lines = lines.child(title.show(
            &card.title,
            t::SHELF_TITLE_SIZE,
            t::SHELF_TITLE_WEIGHT,
            caption(card.title.clone(), true, 2),
        ));
        if !card.author.is_empty() && !matches!(card.unavailable, Some(Unavailable::Cloud(_))) {
            lines = lines.child(caption(card.author.clone(), false, 1));
        }
    }
    let info = detail(card);
    if !info.is_empty()
        && (!jackets
            || card.unavailable.is_some()
            || !card.position.is_empty()
            || card.percent.is_some()
            || card.read_count > 0)
    {
        lines = lines.child(caption(info, false, 1));
    }
    if card.unavailable.is_none() {
        if let Some(p) = card.percent.filter(|&p| p > 0) {
            lines = lines.child(
                view()
                    .mt(px(3.))
                    .w_full()
                    .h(px(2.))
                    .rounded(px(1.))
                    .bg(wash(0.08))
                    .child(
                        view()
                            .w(px(grid.cover_w * f32::from(p.min(100)) / 100.))
                            .h(px(2.))
                            .rounded(px(1.))
                            .bg(if p >= 100 {
                                wash(0.35)
                            } else {
                                rgb(masthead::ORANGE).to_hsla()
                            }),
                    ),
            );
        }
    }
    if let Some(Unavailable::Cloud(Some(id))) = &card.unavailable {
        if let Some(n) = use_context::<Downloads>().and_then(|d| d.completion(id)) {
            lines = lines.child(
                view().w_full().h(px(2.)).bg(wash(0.12)).child(
                    view()
                        .w(px(grid.cover_w * f32::from(n) / 100.))
                        .h(px(2.))
                        .bg(ink()),
                ),
            );
        }
    }
    if let (Some(path), Some(board)) = (
        card.open_path.as_deref(),
        use_context::<library::feedback::CoverProgressBoard>(),
    ) {
        if let Some(frame) = board.frame(path) {
            lines = lines.child(
                text(frame.label)
                    .text_size(px(t::SHELF_META_SIZE))
                    .text_color(quiet())
                    .opacity(
                        frame.opacity
                            * if frame.pulse_alpha > 0.0 {
                                frame.pulse_alpha
                            } else {
                                1.0
                            },
                    )
                    .translate_y(px(frame.y_offset_px))
                    .truncate(),
            );
        }
    }
    let art = view()
        .flex()
        .flex_col()
        .justify_end()
        .items_center()
        .w_full()
        .h(px(grid.cover_h))
        .flex_shrink(0.0);
    let mut tile = title.bind(target(card, open));
    if card.open_path.is_some() || matches!(card.unavailable, Some(Unavailable::Cloud(Some(_)))) {
        tile = tile
            .hover(|s| s.opacity(0.9))
            .transition_opacity()
            .duration(masthead::feedback_ms());
    }
    tile.w(px(grid.cover_w))
        .flex()
        .flex_col()
        .child(art.child(
            if jackets
                || (card.cover.is_none() && matches!(card.unavailable, Some(Unavailable::Cloud(_))))
            {
                editions::jacket(card, grid.cover_w, grid.cover_h, jackets.then_some(title))
            } else {
                cover_art(card, grid.cover_w, grid.cover_h)
            },
        ))
        .child(lines)
        .into_element()
}

pub(super) const ROW_H: f32 = 92.0;
pub(super) fn index_row(
    item: nsh_core::element::View,
    index: usize,
    title: &str,
    author: &str,
    detail: Option<&str>,
    wide: bool,
) -> AnyElement {
    // Give hover and keyboard focus room beyond the printed column edges.
    let bleed = if wide { 16. } else { 12. };
    let marquee = Title::new();
    let mut row = marquee
        .bind(item)
        .mx(px(-bleed))
        .px(px(bleed))
        .h(px(ROW_H))
        .flex()
        .flex_row()
        .items_center()
        .child(
            view().w(px(if wide { 50. } else { 34. })).child(
                text(format!("{:02}", index + 1))
                    .font_family(SharedString::from(t::FONT_STACK))
                    .tabular_nums()
                    .text_size(px(13.))
                    .text_color(ink()),
            ),
        );
    let title_size = if wide { 28. } else { 18. };
    let mut name = view()
        .flex_1()
        .min_w(px(0.))
        .pr(px(12.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            marquee.show(
                title,
                title_size,
                FontWeight::SEMIBOLD,
                text(title.to_owned())
                    .text_size(px(title_size))
                    .line_height(px((title_size * 1.32).ceil()))
                    .letter_spacing(px(t::track(
                        title_size,
                        if wide {
                            t::DISPLAY_TRACK_EM
                        } else {
                            t::BODY_TRACK_EM
                        },
                    )))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink())
                    .truncate()
                    .accessible(true)
                    .label(title.to_owned())
                    .into_element(),
            ),
        );
    if wide {
        row = row
            .child(name)
            .child(
                view()
                    .w(px(190.))
                    .pr(px(10.))
                    .child(caption(author.to_owned(), false, 1)),
            );
        if let Some(detail) = detail {
            row = row.child(view().w(px(178.)).pr(px(18.)).child(caption(
                detail.to_owned(),
                false,
                1,
            )));
        }
    } else {
        for line in [author, detail.unwrap_or_default()]
            .into_iter()
            .filter(|x| !x.is_empty())
        {
            name = name.child(caption(line.to_owned(), false, 1));
        }
        row = row.child(name);
    }
    row.child(
        view()
            .size(px(22.))
            .rotate(deg(90.))
            .child(glyph_box("arrow-up", false, 22., None)),
    )
    .child(
        view()
            .absolute()
            .left(px(bleed))
            .right(px(bleed))
            .bottom(px(0.))
            .h(px(1.))
            .bg(wash(0.17)),
    )
    .into_element()
}

fn index_item(
    index: usize,
    card: &CoverCard,
    wide: bool,
    open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let mut item = target(card, open);
    if card.open_path.is_some() || matches!(card.unavailable, Some(Unavailable::Cloud(Some(_)))) {
        item = item
            .hover(|s| s.bg(wash(0.04)))
            .transition_colors()
            .duration(masthead::feedback_ms());
    }
    index_row(
        item,
        index,
        &card.title,
        &card.author,
        Some(&detail(card)),
        wide,
    )
}

fn list(
    library: &LibraryIn,
    width: f32,
    open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let mut rows = view().w_full().flex().flex_col();
    let wide = width >= 730.;
    for (i, card) in library.covers.iter().enumerate() {
        rows = rows.child(index_item(i, card, wide, open.clone()));
    }
    rows.into_element()
}

pub(super) fn viewport(
    library: &LibraryIn,
    rect: Rect,
    list_mode: bool,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let shelf = element_ref();
    remember_shelf(&shelf);
    let saved = shelf_scroll();
    let width = t::card_content_width(rect.w as f32);
    let pad_x = t::shelf_pad(rect.w as f32);
    if library.covers.len() > 36 && !crate::cover_move::moving() {
        let covers = std::sync::Arc::new(library.covers.clone());
        if list_mode {
            let count = covers.len();
            let wide = width >= 730.;
            return nsh_core::prelude::list(count, move |at| {
                let covers = std::sync::Arc::clone(&covers);
                let open = on_open.clone();
                dynamic(move || {
                    let index = at.index();
                    let Some(card) = covers.get(index) else {
                        return view().h(px(ROW_H)).into_element();
                    };
                    view()
                        .w_full()
                        .px(px(pad_x))
                        .child(index_item(index, card, wide, open.clone()))
                        .into_element()
                })
            })
            .estimated_item_size(px(ROW_H))
            .content_offset(point(px(0.0), px(saved)))
            .on_scroll(|scroll: &ScrollEvent| note_shelf_offset(scroll.offset.y.0))
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .element_ref(&shelf)
            .into_element();
        }
        let jackets = library.jackets;
        let grid = grid_for_view(width, jackets);
        write_geometry(
            &grid,
            jackets,
            library.covers.last().map(|card| card.title.as_str()),
            rect.w as f32,
        );
        let columns = grid.columns.max(1) as usize;
        let row_count = covers.len().div_ceil(columns);
        let row_w = spike_library::row_width(grid);
        let row_est = grid.cover_h + grid.caption_h + grid.row_gap;
        return nsh_core::prelude::list(row_count, move |at| {
            let covers = std::sync::Arc::clone(&covers);
            let open = on_open.clone();
            dynamic(move || {
                let row_idx = at.index();
                let start = row_idx * columns;
                let end = (start + columns).min(covers.len());
                let mut row = view()
                    .w(px(row_w))
                    .mb(px(grid.row_gap))
                    .flex()
                    .flex_row()
                    .gap(px(grid.column_gap));
                if start < end {
                    for card in &covers[start..end] {
                        row = row.child(cover_tile(card, open.clone(), grid, jackets));
                    }
                }
                let mut wrap = view().w_full().px(px(pad_x)).child(row);
                if row_idx == 0 {
                    wrap = wrap.pt(px(t::SHELF_TOP));
                }
                wrap.into_element()
            })
        })
        .estimated_item_size(px(row_est))
        .content_offset(point(px(0.0), px(saved)))
        .on_scroll(|scroll: &ScrollEvent| note_shelf_offset(scroll.offset.y.0))
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .element_ref(&shelf)
        .into_element();
    }
    let content = if list_mode {
        self::list(library, width, on_open)
    } else {
        book_grid(library, rect, on_open)
    };
    // Leave the clip at the window edges. Shadows and scrollbar belong in
    // the margins, outside the columns used for hit testing.
    scroll()
        .element_ref(&shelf)
        .flex_1()
        .flex_shrink(0.0)
        .min_h(px(0.0))
        .overflow_hidden()
        .w_full()
        .flex()
        .flex_col()
        .scrollable(true)
        .content_offset(point(px(0.0), px(saved)))
        .on_scroll(|scroll: &ScrollEvent| note_shelf_offset(scroll.offset.y.0))
        .child(view().w_full().px(px(pad_x)).child(content))
        .into_element()
}

fn book_grid(
    library: &LibraryIn,
    rect: Rect,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let width = t::card_content_width(rect.w as f32);
    let mut column = view()
        .flex()
        .flex_col()
        .w_full()
        .pt(px(crate::tokens::shelf_top(rect.h as f32)));
    let grid = grid_for_view(width, library.jackets);
    write_geometry(
        &grid,
        library.jackets,
        library.covers.last().map(|card| card.title.as_str()),
        rect.w as f32,
    );
    if crate::cover_move::moving() {
        column = column.child(moving_covers(library, width, on_open));
    } else {
        let columns = grid.columns.max(1);
        let gap = grid.column_gap;
        let row_w = spike_library::row_width(grid);
        let mut row = view()
            .w(px(row_w))
            .mb(px(grid.row_gap))
            .flex()
            .flex_row()
            .gap(px(gap));
        let mut placed = 0u32;
        for card in &library.covers {
            if placed == columns {
                column = column.child(row);
                row = view()
                    .w(px(row_w))
                    .mb(px(grid.row_gap))
                    .flex()
                    .flex_row()
                    .gap(px(gap));
                placed = 0;
            }
            row = row.child(cover_tile(card, on_open.clone(), grid, library.jackets));
            placed += 1;
        }
        if placed > 0 {
            column = column.child(row);
        }
    }
    column.into_element()
}

fn write_geometry(
    grid: &spike_library::ShelfGrid,
    jackets: bool,
    last_title: Option<&str>,
    card_width: f32,
) {
    if !crate::verify_session::ipc_enabled() {
        return;
    }
    let body = serde_json::json!({
        "presentation": if jackets {"editions"}else{"grid"},
        "cover_w": grid.cover_w,
        "cover_h": grid.cover_h,
        "column_gap": grid.column_gap,
        "row_gap": grid.row_gap,
        "columns": grid.columns,
        "caption_h": grid.caption_h,
        "scrolls": grid.scrolls,
        "last_title": last_title.unwrap_or(""),
        "content_w": t::card_content_width(card_width),
        "chrome_center": crate::tokens::chrome_center(),
        "inset": 0.0,
        "card_pad_x": t::shelf_pad(card_width),
    });
    let dir = crate::verify_session::ipc_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("geometry.json"), body.to_string());
}

#[test]
fn editions_only_reserve_space_for_status_under_the_cover() {
    for width in [498., 1126.] {
        let covers = grid_for_view(width, false);
        let jackets = grid_for_view(width, true);
        assert_eq!(covers.columns, jackets.columns);
        assert_eq!(covers.cover_h, jackets.cover_h);
        assert!(jackets.caption_h < covers.caption_h);
    }
}

#[test]
fn sdk_browse_controls_are_independent_and_reject_unknown_modes() {
    use nsh_ui_sdk::{testing::AgentCoreHarness, AgentStep};
    let (mut harness, browse) = AgentCoreHarness::mount_with(|| {
        install(signal(SelectId::AllBooks), signal(String::new()));
        let b = use_context::<Browse>().unwrap();
        let root = view().child(controls(b, false)).child(controls(b, true));
        (root, b)
    });
    harness.with_agent(move |registry| {
        let steps = registry.act(
            &[
                AgentStep::new("书库排序", "select").with_arg("author"),
                AgentStep::new("书库视图", "select").with_arg("editions"),
                AgentStep::new("书库视图", "select").with_arg("list"),
            ],
            None,
        );
        assert!(steps.iter().all(|step| step.ok), "{steps:?}");
        assert!(
            !registry.act(
                &[AgentStep::new("书库视图", "select").with_arg("invalid")],
                None
            )[0]
            .ok
        );
        assert_eq!(browse.order.get_untracked(), "author");
        assert_eq!(browse.mode.get_untracked(), "list");
    });
}

#[test]
fn shortcuts_dismiss_only_the_frontmost_library_control() {
    use nsh_ui_sdk::testing::AgentCoreHarness;
    let (mut harness, (search, dismiss, browse, home, nav, query)) =
        AgentCoreHarness::mount_with(|| {
            let query = signal(String::new());
            home::install(signal((0, String::new())), signal(false), signal(launch()));
            next::install(signal(Vec::new()));
            install(signal(SelectId::AllBooks), query);
            let home = use_context::<home::Home>().unwrap();
            let browse = use_context::<Browse>().unwrap();
            let nav = use_context::<next::Next>().unwrap();
            (
                view(),
                (
                    search_action(),
                    dismiss_action(query, signal(spike_library::Catalog::streaming(Vec::new()))),
                    browse,
                    home,
                    nav,
                    query,
                ),
            )
        });
    harness.with_agent(move |_| {
        home.shown.set(true);
        nav.active.set(true);
        search();
        assert!(home.shown.get_untracked());
        assert!(dismiss());
        assert!(!nav.active.get_untracked());
        assert!(!dismiss());
        search();
        assert!(!home.shown.get_untracked());
        assert!(home.focus_search.get_untracked());
        query.set("Pride".into());
        browse.tools.set(true);
        assert!(dismiss());
        assert!(!browse.tools.get_untracked());
        assert_eq!(query.get_untracked(), "Pride");
        browse.sorting.set(true);
        assert!(dismiss());
        assert!(!browse.sorting.get_untracked());
        assert!(home.focus_search.get_untracked());
        assert!(dismiss());
        assert!(!home.focus_search.get_untracked());
        assert!(query.get_untracked().is_empty());
        assert!(!dismiss());
    });
}
