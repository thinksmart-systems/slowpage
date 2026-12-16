//! The same recovery actions stay under the toolbar on Home and Library.
use super::*;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};
use spike_library::Notice;

fn open_files_and_folders() {
    let link = NSString::from_str(
        "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders",
    );
    if !NSURL::URLWithString(&link).is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url))
    {
        tracing::warn!("could not open Files & Folders in System Settings");
    }
}

pub(in crate::form) fn import_feedback(
    library: &LibraryIn,
    home: home::Home,
    needs_download: bool,
    peer: impl Fn(Peer) + 'static,
) -> Option<AnyElement> {
    if home.focus_search.get() {
        return None;
    }
    if crate::sources::importing() {
        return None;
    }
    if home.dismissed.get() {
        return None;
    }
    let (title, detail) = match library.notice {
        Some(Notice::PermissionDenied) => {
            ("需要书库访问权限", "在「文件与文件夹」中允许慢卷访问。")
        }
        Some(Notice::Empty) => ("书库中没有图书", "请选择其他书库或本地书籍文件夹。"),
        Some(Notice::NoLibrary | Notice::NotALibrary) => {
            ("未找到书库", "请选择包含 EPUB 或 PDF 的文件夹。")
        }
        Some(Notice::CopyFailed | Notice::Unreadable) => {
            ("无法读取书库", "请重试，或选择本地书籍文件夹。")
        }
        None if needs_download && library.book_count > 0 => {
            ("书目已导入", "前往书库，点按 iCloud 图书即可下载。")
        }
        None if needs_download => ("图书尚未下载", "请先下载图书，或选择本地文件。"),
        None => return None,
    };
    let mut actions = view().flex().flex_row().items_center().gap(px(6.));
    if library.notice == Some(Notice::PermissionDenied) {
        actions = actions.child(
            view()
                .h(px(30.))
                .px(px(14.))
                .rounded(px(15.))
                .bg(ink())
                .flex()
                .items_center()
                .justify_center()
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label("打开系统设置")
                .focusable(true)
                .focus_visible(masthead::focus_ring)
                .hover(|s| s.bg(rgb(0x39393b).to_hsla()))
                .transition_colors()
                .duration(masthead::feedback_ms())
                .active(|s| s.opacity(0.7))
                .on_press(open_files_and_folders)
                .child(
                    text("打开系统设置")
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(t::CARD).to_hsla()),
                ),
        );
    }
    actions = if library.notice.is_none() && library.book_count > 0 {
        actions.child(home::button("前往书库", false, move || {
            home.browse(true, false)
        }))
    } else {
        actions.child(home::button("选择书籍文件夹", false, move || {
            peer(Peer::AddFolder)
        }))
    };
    Some(
        view()
            .absolute()
            .top(px(t::TOOLBAR_H))
            .right(px(TRAILING))
            .w(px(288.))
            .px(px(16.))
            .py(px(9.))
            .rounded(px(14.))
            .bg(rgb(t::CARD).to_hsla())
            .shadow(t::card_shadows())
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        text(title)
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ink())
                            .accessible(true)
                            .label(title),
                    )
                    .child(close_button("关闭提示", move || {
                        home.dismissed.set(true)
                    })),
            )
            .child(
                text(detail)
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(icon_ink())
                    .accessible(true)
                    .label(detail),
            )
            .child(actions.mt(px(4.)))
            .into_element(),
    )
}

pub(super) const PROGRESS_W: f32 = 276.;

// Keep the cancel target mounted across catalog publications, including one
// between pointer down and up. Only the meter subscribes to per-batch updates.
pub(in crate::form) fn progress_overlay(form: Signal<Form>, query: Signal<String>) -> AnyElement {
    let browse = use_context::<gallery::Browse>();
    let home = use_context::<home::Home>();
    let next = use_context::<next::Next>();
    dynamic(move || {
        if !crate::sources::importing()
            || !matches!(form.get(), Form::Full { .. })
            || !query.get().trim().is_empty()
            || home.is_some_and(|h| h.focus_search.get())
            || next.is_some_and(|n| n.active.get())
            || browse.is_some_and(|b| b.tools.get() || b.sorting.get())
        {
            return view().absolute().into_element();
        }
        progress_panel().unwrap_or_else(|| view().absolute().into_element())
    })
    .into_element()
}

fn progress_panel() -> Option<AnyElement> {
    let activity = use_context::<crate::sources::Activity>()?;
    let status = untracked(|| activity.progress())?;
    let title = format!("正在导入 {}", status.source);
    let panel = view()
        .absolute()
        .top(px(t::TOOLBAR_H))
        .right(px(TRAILING))
        .w(px(PROGRESS_W))
        .px(px(16.))
        .pt(px(8.))
        .pb(px(16.))
        .rounded(px(14.))
        .bg(rgb(t::CARD).to_hsla())
        .shadow(t::card_shadows())
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(title.clone())
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ink())
                        .accessible(true)
                        .label(title),
                )
                .child(home::button("取消", false, move || activity.cancel())),
        )
        .child(dynamic(move || {
            let Some(status) = activity.progress() else {
                return view();
            };
            let detail = match status.checked {
                Some((n, total)) => {
                    format!("已检查 {n} / {total} 项  ·  识别到 {} 本", status.ready)
                }
                None => "正在读取书目…".to_string(),
            };
            let mut meter = view().flex().flex_col().gap(px(6.)).child(
                text(detail.clone())
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(icon_ink())
                    .accessible(true)
                    .label(detail),
            );
            if let Some((n, total)) = status.checked.filter(|(_, total)| *total > 0) {
                let width = (PROGRESS_W - 32.) * n.min(total) as f32 / total as f32;
                meter = meter.child(
                    view()
                        .mt(px(4.))
                        .w_full()
                        .h(px(3.))
                        .rounded(px(1.5))
                        .bg(wash(0.10))
                        .child(view().w(px(width)).h(px(3.)).rounded(px(1.5)).bg(ink())),
                );
            }
            meter
        }));
    Some(panel.into_element())
}

pub(super) fn close_button(label: &'static str, press: impl Fn() + 'static) -> AnyElement {
    view()
        .size(px(24.))
        .rounded(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .hover(|s| s.bg(wash(0.075)))
        .active(|s| s.opacity(0.55))
        .transition_colors()
        .duration(masthead::feedback_ms())
        .on_press(press)
        .child(view().size(px(16.)).rotate(deg(45.)).child(glyph_box(
            "plus",
            false,
            16.,
            Some("565655"),
        )))
        .into_element()
}
