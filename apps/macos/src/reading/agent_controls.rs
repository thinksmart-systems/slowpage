#[derive(Clone, PartialEq, Eq)]
pub(crate) enum ZoomScaleChoice {
    Retina1x,
    Zoom2x,
}

nsh_ui_sdk::agent_choice! {
    ZoomScaleChoice {
        Retina1x => ("retina-1x", "1x Retina"),
        Zoom2x => ("zoom-2x", "2x Zoom"),
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum PdfFitChoice {
    Page,
    Width,
    Content,
    Column,
}

nsh_ui_sdk::agent_choice! {
    PdfFitChoice {
        Page => ("page", "整页"),
        Width => ("width", "适宽"),
        Content => ("content", "智能裁边"),
        Column => ("column", "双栏分栏"),
    }
}

fn pdf_fit_name(mode: crate::layout::pdf::Fit) -> &'static str {
    match mode {
        crate::layout::pdf::Fit::Page => "page",
        crate::layout::pdf::Fit::Width => "width",
        crate::layout::pdf::Fit::Content => "content",
        crate::layout::pdf::Fit::Column => "column",
    }
}

fn parse_pdf_fit(raw: &str) -> Option<crate::layout::pdf::Fit> {
    match raw {
        "page" => Some(crate::layout::pdf::Fit::Page),
        "width" => Some(crate::layout::pdf::Fit::Width),
        "content" => Some(crate::layout::pdf::Fit::Content),
        "column" => Some(crate::layout::pdf::Fit::Column),
        _ => None,
    }
}

fn turn_reader_page(
    visit_sig: nsh_core::prelude::Signal<crate::visit::Visit>,
    stage: &dyn crate::form::StageCommand,
    shell_on: bool,
    forward: bool,
) -> nsh_ui_sdk::ActionOutcome {
    let Some(cur) = nsh_core::prelude::untracked(|| visit_sig.try_get()) else {
        return nsh_ui_sdk::ActionOutcome::Error("visit signal disposed".to_string());
    };
    let delta = crate::visit::page_key_delta(shell_on, cur.surface, forward);
    if delta == 0 {
        return nsh_ui_sdk::ActionOutcome::Error("not currently reading a book".to_string());
    }
    let next_page = if forward {
        cur.page.saturating_add(1).max(1)
    } else {
        cur.page.saturating_sub(1).max(1)
    };
    stage.stage_command("page", serde_json::json!(delta));
    visit_sig.try_set(crate::visit::note_page(&cur, next_page));
    nsh_ui_sdk::ActionOutcome::Ok
}

/// Registers Reader section semantic controls on the ambient `AgentRegistry`.
pub fn register_agent_controls(
    registry: &nsh_ui_sdk::AgentRegistry,
    handles: &crate::agent_bridge::BridgeHandles,
) {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use nsh_core::prelude::untracked;
    use nsh_ui_sdk::{
        register_control, use_select_parts, use_switch_parts, with_agent_scope, ActionOutcome,
        AgentChoice, AgentScope, ComponentDescriptor, SelectPartsConfig, SwitchPartsConfig,
    };
    use serde_json::{json, Value};

    with_agent_scope(AgentScope::section("Reader"), || {
        let h_state = handles.clone();
        let stage_next = Arc::clone(&handles.stage);
        let stage_prev = Arc::clone(&handles.stage);
        let stage_leave = Arc::clone(&handles.stage);
        let visit_next = handles.visit;
        let visit_prev = handles.visit;
        let visit_leave = handles.visit;
        let form_leave = handles.shell_form;
        let note_leave = handles.margin_note;
        let body_leave = handles.body_on;
        let shelf_leave = handles.shelf_on;
        let h_file = handles.clone();
        let reg_file = registry.clone();
        let shell_on = handles.shell_on;

        register_control(
            ComponentDescriptor::new("reader")
                .id("reader-navigation")
                .label("Current Book")
                .auto_observe(true)
                .state_fn(move || {
                    let mut map = BTreeMap::new();
                    if let Some(c) = untracked(|| h_state.visit.try_get()) {
                        map.insert(
                            "surface".to_string(),
                            json!(crate::agent_bridge::surface_name(c.surface)),
                        );
                        map.insert("book".to_string(), json!(c.path));
                        map.insert("page".to_string(), json!(c.page));
                    }
                    if let Some(t) = untracked(|| h_state.title.try_get()) {
                        map.insert("title".to_string(), json!(t));
                    }
                    if let Some(v) = untracked(|| h_state.variant.try_get()) {
                        map.insert("variant".to_string(), json!(v));
                    }
                    if let Some(l) = untracked(|| h_state.left.try_get()) {
                        map.insert("footerLeft".to_string(), json!(l));
                    }
                    if let Some(r) = untracked(|| h_state.right.try_get()) {
                        map.insert("footerRight".to_string(), json!(r));
                    }
                    map
                })
                .action("nextPage", move |_| {
                    turn_reader_page(visit_next, &*stage_next, shell_on, true)
                })
                .action("prevPage", move |_| {
                    turn_reader_page(visit_prev, &*stage_prev, shell_on, false)
                })
                .action("returnToShelf", move |_| {
                    let Some(cur) = untracked(|| visit_leave.try_get()) else {
                        return ActionOutcome::Error("visit signal disposed".to_string());
                    };
                    if cur.surface == crate::visit::Surface::Library {
                        return ActionOutcome::Ok;
                    }
                    if let Some(ink) = untracked(|| note_leave.try_get()) {
                        let rel = spike_library::margin::release_composition(&ink);
                        if rel != ink {
                            note_leave.try_set(rel);
                        }
                    }
                    let next = crate::visit::leave_to_library(&cur);
                    crate::form::restore_shelf_scroll(next.scroll);
                    crate::shelf_pass::reset();
                    crate::form::show_shelf(&form_leave);
                    crate::commit_visit(&visit_leave, next);
                    if let (Some(body_on), Some(shelf_on)) = (body_leave, shelf_leave) {
                        crate::note_shelf_flags(&visit_leave, &body_on, &shelf_on);
                    }
                    stage_leave.stage_command("redraw", json!(null));
                    ActionOutcome::Ok
                })
                .action("openFile", move |args: &[Value]| {
                    let Some(path) = args.first().and_then(Value::as_str) else {
                        return ActionOutcome::Error("missing file path".to_string());
                    };
                    if !crate::ready_book(path) {
                        h_file
                            .notice
                            .try_set(crate::visit::OPEN_REFUSAL.to_string());
                        return ActionOutcome::Error(crate::visit::OPEN_REFUSAL.to_string());
                    }
                    crate::agent_bridge::open_shelf_book(&h_file, &reg_file, path, false);
                    ActionOutcome::Ok
                }),
        );

        let sf = handles.shell_form;
        let vs = handles.visit;
        let vs_dis = handles.visit;
        let stage_imm = Arc::clone(&handles.stage);
        let _ = use_switch_parts(
            SwitchPartsConfig::new(
                "reader-immersive",
                "Immersive Reading",
                move || {
                    untracked(|| sf.try_get())
                        .is_some_and(|f| matches!(f, crate::form::Form::Immersive))
                },
                move |desired| {
                    let reading = untracked(|| vs.try_get())
                        .is_some_and(|v| v.surface == crate::visit::Surface::Reading);
                    if !reading {
                        return Err("not reading a book".to_string());
                    }
                    let prev = untracked(|| sf.try_get())
                        .is_some_and(|f| matches!(f, crate::form::Form::Immersive));
                    if prev != desired {
                        crate::form::apply_immersive(
                            &sf,
                            reading,
                            !desired,
                            &crate::agent_bridge::DynStage(&*stage_imm),
                        );
                    }
                    Ok(())
                },
            )
            .disabled_fn(move || {
                untracked(|| vs_dis.try_get())
                    .map(|v| v.surface != crate::visit::Surface::Reading)
                    .unwrap_or(true)
            }),
        );

        let sf_m = handles.shell_form;
        let vs_m = handles.visit;
        let mn = handles.margin_note;
        let _ = use_switch_parts(
            SwitchPartsConfig::new(
                "reader-margin",
                "Annotation Margin",
                move || untracked(|| sf_m.try_get()).is_some_and(crate::form::margin_column_open),
                move |desired| {
                    let cur = untracked(|| sf_m.try_get())
                        .ok_or_else(|| "form signal disposed".to_string())?;
                    if crate::form::margin_column_open(cur) != desired {
                        let ink = untracked(|| mn.try_get()).unwrap_or_default();
                        let (next_form, next_ink) = crate::form::press_margin_toggle(cur, &ink);
                        sf_m.try_set(next_form);
                        mn.try_set(next_ink);
                        crate::form::publish_margin(crate::form::margin_column_open(next_form));
                    }
                    Ok(())
                },
            )
            .disabled_fn(move || {
                let reading = untracked(|| vs_m.try_get())
                    .is_some_and(|v| v.surface == crate::visit::Surface::Reading);
                let immersive = untracked(|| sf_m.try_get())
                    .is_some_and(|f| matches!(f, crate::form::Form::Immersive));
                !reading || immersive
            }),
        );

        let zoom_sig = handles.zoom_scale;
        let stage_zoom = Arc::clone(&handles.stage);
        let _ = use_select_parts(
            SelectPartsConfig::new(
                "reader-zoom",
                "Page Zoom",
                ZoomScaleChoice::agent_items(),
                move || untracked(|| zoom_sig.try_get()),
                move |next| {
                    if !zoom_sig.try_set(next.to_string()) {
                        return Err("zoom signal disposed".to_string());
                    }
                    Ok(())
                },
            )
            .on_before_set(move |scale| {
                stage_zoom.stage_command("zoom", json!(scale));
                true
            }),
        );

        let pdf_mode_get = handles.pdf_mode;
        let pdf_mode_set = handles.pdf_mode;
        let stage_fit = Arc::clone(&handles.stage);
        let _ = use_select_parts(
            SelectPartsConfig::new(
                "reader-pdf-fit",
                "PDF Fit",
                PdfFitChoice::agent_items(),
                move || {
                    pdf_mode_get
                        .and_then(|sig| untracked(|| sig.try_get()).flatten())
                        .map(|mode| pdf_fit_name(mode).to_string())
                },
                move |next| {
                    let mode = parse_pdf_fit(next)
                        .ok_or_else(|| format!("unknown PDF fit mode: {next}"))?;
                    if let Some(sig) = pdf_mode_set {
                        let _ = sig.try_set(Some(mode));
                    }
                    Ok(())
                },
            )
            .on_before_set(move |next| {
                if let Some(mode) = parse_pdf_fit(next) {
                    stage_fit.stage_command("pdf-fit", json!(mode));
                }
                true
            }),
        );

        let m_live = handles.margin_live;
        let m_note = handles.margin_note;
        let m_fault = handles.margin_fault;
        register_control(
            ComponentDescriptor::new("panel")
                .id("reader-notes")
                .label("Margin Notes")
                .auto_observe(true)
                .state_fn(move || {
                    let mut map = BTreeMap::new();
                    if let Some(live) = untracked(|| m_live.try_get()) {
                        map.insert("book".to_string(), json!(live.book));
                        map.insert("page".to_string(), json!(live.page));
                        map.insert("spine".to_string(), json!(live.spine));
                    }
                    if let Some(ink) = untracked(|| m_note.try_get()) {
                        let editing = matches!(ink.face, spike_library::margin::Face::Card(_));
                        map.insert(
                            "composing".to_string(),
                            json!(ink.new_note.composing || editing),
                        );
                        map.insert("draftBody".to_string(), json!(ink.new_note.body));
                        map.insert("editingCard".to_string(), json!(editing));
                    }
                    if let Some(fault) = untracked(|| m_fault.try_get()) {
                        map.insert("fault".to_string(), json!(fault));
                    }
                    map
                })
                .action("cancelDraft", move |_| {
                    let Some(cur) = untracked(|| m_note.try_get()) else {
                        return ActionOutcome::Error("margin note signal disposed".to_string());
                    };
                    let next = match cur.face.clone() {
                        spike_library::margin::Face::Card(key) => {
                            spike_library::margin::cancel_card(&cur, &key)
                        }
                        spike_library::margin::Face::New => {
                            spike_library::margin::release_composition(&cur)
                        }
                    };
                    m_note.try_set(next);
                    ActionOutcome::Ok
                }),
        );
    });
}
