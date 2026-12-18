//! The same recovery actions stay under the toolbar on Home and Library.
use super::*;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};
use spike_library::Notice;

fn open_files_and_folders() {
    if !crate::should_open_native_dialog() {
        tracing::info!("suppressing System Settings NSWorkspace::openURL during agent action");
        return;
    }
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

/// Duration of the quiet upward fade-out when a cover-bottom background task completes.
#[allow(dead_code)]
pub(crate) const COVER_PROGRESS_FADE_MS: f32 = 240.0;

/// Single active background stage shown at the bottom of a shelf cover.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoverProgressStage {
    LayoutAnalysis,
    Indexing,
    Completed,
    Failed,
}

#[allow(dead_code)]
impl CoverProgressStage {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::LayoutAnalysis => "解析版面",
            Self::Indexing => "建立索引",
            Self::Completed => "已完成",
            Self::Failed => "解析失败",
        }
    }

    pub(crate) const fn is_active(self) -> bool {
        matches!(self, Self::LayoutAnalysis | Self::Indexing)
    }
}

/// Visual frame for the quiet single-line cover-bottom progress indicator.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CoverProgressFrame {
    pub visible: bool,
    pub label: &'static str,
    pub opacity: f32,
    pub y_offset_px: f32,
    pub pulse_alpha: f32,
}

impl CoverProgressFrame {
    const fn hidden() -> Self {
        Self {
            visible: false,
            label: "",
            opacity: 0.0,
            y_offset_px: 0.0,
            pulse_alpha: 0.0,
        }
    }
}

/// Quiet single-line cover-bottom progress state machine.
///
/// Displays one stage at a time, gently pulses while active, fades upward on completion,
/// and disables pulse/drift animations when `Reduce Motion` is enabled.
#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CoverProgressState {
    stage: Option<CoverProgressStage>,
    elapsed_ms: f32,
}

#[allow(dead_code)]
impl CoverProgressState {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn stage(&self) -> Option<CoverProgressStage> {
        self.stage
    }

    /// Transitions to a single new stage, replacing any previous stage immediately.
    pub(crate) fn set_stage(&mut self, stage: CoverProgressStage) {
        self.stage = Some(stage);
        self.elapsed_ms = 0.0;
    }

    /// Clears the cover progress bar immediately.
    pub(crate) fn clear(&mut self) {
        self.stage = None;
        self.elapsed_ms = 0.0;
    }

    /// The frame for the current elapsed time, without advancing the clock.
    pub(crate) fn peek(&self, reduce_motion: bool) -> Option<CoverProgressFrame> {
        self.clone().advance_peek(reduce_motion)
    }

    fn advance_peek(mut self, reduce_motion: bool) -> Option<CoverProgressFrame> {
        self.stage?;
        Some(self.advance(0.0, reduce_motion))
    }

    /// Advances the state by `dt_ms` using the live macOS `Reduce Motion` preference.
    pub(crate) fn advance_live(&mut self, dt_ms: f32) -> CoverProgressFrame {
        self.advance(dt_ms, crate::material::reduce_motion())
    }

    /// Advances the state by `dt_ms` with an explicit `reduce_motion` flag.
    pub(crate) fn advance(&mut self, dt_ms: f32, reduce_motion: bool) -> CoverProgressFrame {
        let Some(stage) = self.stage else {
            return CoverProgressFrame::hidden();
        };
        self.elapsed_ms += dt_ms.max(0.0);

        match stage {
            CoverProgressStage::LayoutAnalysis | CoverProgressStage::Indexing => {
                let pulse_alpha = if reduce_motion {
                    0.72
                } else {
                    let phase = (self.elapsed_ms / 1600.0) * std::f32::consts::TAU;
                    0.675 + 0.325 * phase.cos()
                };
                CoverProgressFrame {
                    visible: true,
                    label: stage.label(),
                    opacity: 1.0,
                    y_offset_px: 0.0,
                    pulse_alpha,
                }
            }
            CoverProgressStage::Completed => {
                if reduce_motion {
                    if self.elapsed_ms > 0.0 {
                        self.stage = None;
                        self.elapsed_ms = 0.0;
                        return CoverProgressFrame::hidden();
                    }
                    return CoverProgressFrame {
                        visible: true,
                        label: stage.label(),
                        opacity: 1.0,
                        y_offset_px: 0.0,
                        pulse_alpha: 0.0,
                    };
                }
                let t = (self.elapsed_ms / COVER_PROGRESS_FADE_MS).clamp(0.0, 1.0);
                if t >= 1.0 {
                    self.stage = None;
                    self.elapsed_ms = 0.0;
                    return CoverProgressFrame::hidden();
                }
                CoverProgressFrame {
                    visible: true,
                    label: stage.label(),
                    opacity: 1.0 - t,
                    y_offset_px: -4.0 * t,
                    pulse_alpha: 0.0,
                }
            }
            CoverProgressStage::Failed => CoverProgressFrame {
                visible: true,
                label: stage.label(),
                opacity: 1.0,
                y_offset_px: 0.0,
                pulse_alpha: 0.0,
            },
        }
    }
}

/// Cover-bottom progress for every book being prepared, keyed by `open_path`.
/// Producers call [`CoverProgressBoard::set_stage`]; covers read [`CoverProgressBoard::frame`].
#[derive(Clone, Copy)]
pub(crate) struct CoverProgressBoard {
    states: Signal<Vec<(String, CoverProgressState)>>,
    running: Signal<bool>,
}

pub(in crate::form) fn install_cover_progress() {
    provide_context(CoverProgressBoard {
        states: signal(Vec::new()),
        running: signal(false),
    });
}

impl CoverProgressBoard {
    pub(crate) fn set_stage(self, book: &str, stage: CoverProgressStage) {
        self.states
            .update(|all| match all.iter_mut().find(|(path, _)| path == book) {
                Some((_, state)) => state.set_stage(stage),
                None => {
                    let mut state = CoverProgressState::new();
                    state.set_stage(stage);
                    all.push((book.to_string(), state));
                }
            });
        self.start_clock();
    }

    /// Current frame for one cover; hidden when nothing is running for it.
    pub(in crate::form) fn frame(self, book: &str) -> Option<CoverProgressFrame> {
        self.states.with(|all| {
            let (_, state) = all.iter().find(|(path, _)| path == book)?;
            state
                .peek(crate::material::reduce_motion())
                .filter(|f| f.visible)
        })
    }

    // One ~20 fps clock, alive only while some cover has a stage.
    fn start_clock(self) {
        if self.running.get_untracked() {
            return;
        }
        self.running.set(true);
        spawn(async move {
            const STEP_MS: u64 = 50;
            loop {
                timer(std::time::Duration::from_millis(STEP_MS)).await;
                let mut busy = false;
                self.states.update(|all| {
                    for (_, state) in all.iter_mut() {
                        state.advance_live(STEP_MS as f32);
                    }
                    all.retain(|(_, state)| state.stage().is_some());
                    busy = !all.is_empty();
                });
                if !busy {
                    self.running.set(false);
                    return;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_progress_shows_one_stage_at_a_time_and_fades_on_completion() {
        let mut state = CoverProgressState::new();
        assert!(!state.advance(16.0, false).visible);

        state.set_stage(CoverProgressStage::LayoutAnalysis);
        let f1 = state.advance(0.0, false);
        assert!(f1.visible);
        assert_eq!(f1.label, "解析版面");
        assert_eq!(f1.opacity, 1.0);
        assert!(f1.pulse_alpha > 0.9);

        // Switching stages replaces the active label cleanly.
        state.set_stage(CoverProgressStage::Indexing);
        let f2 = state.advance(400.0, false);
        assert!(f2.visible);
        assert_eq!(f2.label, "建立索引");
        assert!(f2.pulse_alpha < 0.8);

        // Completion fades upward over COVER_PROGRESS_FADE_MS and clears.
        state.set_stage(CoverProgressStage::Completed);
        let mid = state.advance(COVER_PROGRESS_FADE_MS * 0.5, false);
        assert!(mid.visible);
        assert_eq!(mid.label, "已完成");
        assert!((mid.opacity - 0.5).abs() < 1e-4);
        assert!((mid.y_offset_px + 2.0).abs() < 1e-4);

        let end = state.advance(COVER_PROGRESS_FADE_MS * 0.5, false);
        assert!(!end.visible);
        assert_eq!(state.stage(), None);
    }

    #[test]
    fn cover_progress_respects_reduce_motion() {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                crate::material::force_reduce_motion(None);
            }
        }
        let _reset = Reset;
        crate::material::force_reduce_motion(Some(true));

        let mut state = CoverProgressState::new();
        state.set_stage(CoverProgressStage::LayoutAnalysis);
        let a = state.advance_live(0.0);
        let b = state.advance_live(800.0);
        // Breathing dot stays static under Reduce Motion.
        assert_eq!(a.pulse_alpha, 0.72);
        assert_eq!(b.pulse_alpha, 0.72);
        assert_eq!(b.y_offset_px, 0.0);

        // Completion snaps cleanly without upward drift under Reduce Motion.
        state.set_stage(CoverProgressStage::Completed);
        let snap = state.advance_live(16.0);
        assert!(!snap.visible);
        assert_eq!(snap.y_offset_px, 0.0);
        assert_eq!(state.stage(), None);
    }
}
