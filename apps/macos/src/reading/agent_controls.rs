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

fn toc_item_id(idx: usize, sec: &spike_epub::Section) -> String {
    if sec.fragment.is_empty() {
        format!("{idx}:{}", sec.href)
    } else {
        format!("{idx}:{}#{}", sec.href, sec.fragment)
    }
}

fn load_epub_toc(book_path: &str) -> Vec<spike_epub::Section> {
    if book_path.is_empty() {
        return Vec::new();
    }
    let path = std::path::Path::new(book_path);
    let Ok(index) = spike_epub::reading_index(path) else {
        return Vec::new();
    };
    spike_epub::contents(path, &index.spine)
}

fn active_book_path(
    margin_live: nsh_core::prelude::Signal<spike_library::margin::LivePage>,
    visit: nsh_core::prelude::Signal<crate::visit::Visit>,
) -> String {
    if let Some(live) = nsh_core::prelude::untracked(|| margin_live.try_get()) {
        if !live.book.is_empty() {
            return live.book;
        }
    }
    nsh_core::prelude::untracked(|| visit.try_get())
        .filter(|v| v.surface == crate::visit::Surface::Reading)
        .map(|v| v.path)
        .unwrap_or_default()
}

fn canonical_target_path(path: &std::path::Path) -> std::path::PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        if let Ok(canon_parent) = std::fs::canonicalize(parent) {
            return canon_parent.join(name);
        }
    }
    path.to_path_buf()
}

fn resolve_section_offset(book_path: &str, section: &spike_epub::Section) -> Result<u32, String> {
    if let Some(offset) = section.offset {
        return Ok(offset);
    }
    if section.fragment.is_empty() {
        return Ok(0);
    }
    let doc = superreader_typeset::load_chapter(book_path, &section.href)
        .map_err(|e| format!("failed to load chapter {}: {e}", section.href))?;
    let text = superreader_typeset::chapter_text(&doc.xhtml);
    let at = text.anchor(&section.fragment).ok_or_else(|| {
        format!(
            "TOC fragment '#{}' not found in {}",
            section.fragment, section.href
        )
    })?;
    Ok(text.to_web(at))
}

fn validate_export_path(raw: &str, book_path: &str) -> Result<std::path::PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("missing export target path".to_string());
    }
    let dest = std::path::PathBuf::from(trimmed);
    if !dest.is_absolute() {
        return Err("export target path must be absolute".to_string());
    }
    if dest
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("export target path must not contain '..'".to_string());
    }
    if !book_path.is_empty() {
        let src = std::path::Path::new(book_path);
        if dest == src || canonical_target_path(&dest) == canonical_target_path(src) {
            return Err("export target path must not overwrite the source book".to_string());
        }
    }
    Ok(dest)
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
        let stage_goto = Arc::clone(&handles.stage);
        let stage_leave = Arc::clone(&handles.stage);
        let visit_next = handles.visit;
        let visit_prev = handles.visit;
        let visit_goto = handles.visit;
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
                .action("goToPage", move |args: &[Value]| {
                    let Some(cur) = untracked(|| visit_goto.try_get()) else {
                        return ActionOutcome::Error("visit signal disposed".to_string());
                    };
                    if cur.surface != crate::visit::Surface::Reading {
                        return ActionOutcome::Error("not currently reading a book".to_string());
                    }
                    let Some(page) = args
                        .first()
                        .and_then(Value::as_u64)
                        .and_then(|n| u32::try_from(n).ok())
                        .filter(|&n| n >= 1)
                    else {
                        return ActionOutcome::Error(
                            "goToPage requires a positive integer page >= 1".to_string(),
                        );
                    };
                    stage_goto.stage_command("goto-page", json!(page));
                    visit_goto.try_set(crate::visit::note_page(&cur, page));
                    ActionOutcome::Ok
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

        let toc_visit_items = handles.visit;
        let toc_visit_state = handles.visit;
        let toc_visit_jump = handles.visit;
        let toc_stage_jump = Arc::clone(&handles.stage);
        register_control(
            ComponentDescriptor::new("list")
                .id("reader-toc")
                .label("Table of Contents")
                .auto_observe(true)
                .items_fn(move || {
                    let Some(cur) = untracked(|| toc_visit_items.try_get()) else {
                        return Vec::new();
                    };
                    if cur.surface != crate::visit::Surface::Reading {
                        return Vec::new();
                    }
                    load_epub_toc(&cur.path)
                        .into_iter()
                        .enumerate()
                        .map(|(idx, sec)| {
                            if sec.href.is_empty() {
                                nsh_ui_sdk::AgentItem::with_disabled(
                                    format!("{idx}:"),
                                    sec.title,
                                    true,
                                )
                            } else {
                                nsh_ui_sdk::AgentItem::new(toc_item_id(idx, &sec), sec.title)
                            }
                        })
                        .collect()
                })
                .state_fn(move || {
                    let mut map = BTreeMap::new();
                    if let Some(cur) = untracked(|| toc_visit_state.try_get()) {
                        map.insert(
                            "surface".to_string(),
                            json!(crate::agent_bridge::surface_name(cur.surface)),
                        );
                        map.insert("book".to_string(), json!(cur.path));
                        let count = if cur.surface == crate::visit::Surface::Reading {
                            load_epub_toc(&cur.path).len()
                        } else {
                            0
                        };
                        map.insert("count".to_string(), json!(count));
                    }
                    map
                })
                .action("jump", move |args: &[Value]| {
                    let Some(cur) = untracked(|| toc_visit_jump.try_get()) else {
                        return ActionOutcome::Error("visit signal disposed".to_string());
                    };
                    if cur.surface != crate::visit::Surface::Reading {
                        return ActionOutcome::Error("not currently reading a book".to_string());
                    }
                    let Some(arg) = args.first() else {
                        return ActionOutcome::Error(
                            "jump requires a TOC index, chapter href, or title".to_string(),
                        );
                    };
                    let sections = load_epub_toc(&cur.path);
                    let target = if let Some(idx) = arg.as_u64().map(|n| n as usize) {
                        sections.get(idx).cloned()
                    } else if let Some(raw) = arg.as_str() {
                        sections
                            .iter()
                            .enumerate()
                            .find(|(idx, s)| {
                                !s.href.is_empty()
                                    && (toc_item_id(*idx, s) == raw
                                        || (!s.fragment.is_empty()
                                            && format!("{}#{}", s.href, s.fragment) == raw)
                                        || s.href == raw
                                        || s.title.eq_ignore_ascii_case(raw)
                                        || s.title == raw)
                            })
                            .map(|(_, s)| s.clone())
                    } else {
                        None
                    };
                    let Some(section) = target.filter(|s| !s.href.is_empty()) else {
                        return ActionOutcome::Error(format!("TOC entry not found: {arg}"));
                    };
                    let offset = match resolve_section_offset(&cur.path, &section) {
                        Ok(o) => o,
                        Err(e) => return ActionOutcome::Error(e),
                    };
                    toc_stage_jump.stage_command(
                        "jump",
                        json!({
                            "href": section.href,
                            "page": 0,
                            "offset": offset,
                            "end": offset,
                            "intent": "toc"
                        }),
                    );
                    ActionOutcome::Ok
                }),
        );

        let m_live = handles.margin_live;
        let m_live_create = handles.margin_live;
        let m_live_export = handles.margin_live;
        let m_visit_state = handles.visit;
        let m_visit_create = handles.visit;
        let m_visit_export = handles.visit;
        let m_title_export = handles.title;
        let m_stage_create = Arc::clone(&handles.stage);
        let m_gen_create = handles.margin_gen;
        let m_note = handles.margin_note;
        let m_fault = handles.margin_fault;
        register_control(
            ComponentDescriptor::new("panel")
                .id("reader-notes")
                .label("Margin Notes")
                .auto_observe(true)
                .state_fn(move || {
                    let mut map = BTreeMap::new();
                    let book = active_book_path(m_live, m_visit_state);
                    if let Some(live) = untracked(|| m_live.try_get()) {
                        map.insert("book".to_string(), json!(book));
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
                    if !book.is_empty() {
                        let db = crate::settings::support_dir().join("annotations.sqlite");
                        if let Ok(notes) =
                            spike_library::margin::Notes::open(&db).and_then(|s| s.list_book(&book))
                        {
                            const MAX_SNAPSHOT_NOTES: usize = 50;
                            let truncated = notes.len() > MAX_SNAPSHOT_NOTES;
                            map.insert("noteCount".to_string(), json!(notes.len()));
                            map.insert("notesTruncated".to_string(), json!(truncated));
                            let compact: Vec<Value> = notes
                                .iter()
                                .take(MAX_SNAPSHOT_NOTES)
                                .map(|n| {
                                    json!({
                                        "id": n.id,
                                        "page": n.page,
                                        "spine": n.spine,
                                        "passage": n.passage,
                                        "body": n.body,
                                        "replyCount": n.replies.len(),
                                    })
                                })
                                .collect();
                            map.insert("notes".to_string(), json!(compact));
                        }
                    }
                    map
                })
                .action("createNote", move |args: &[Value]| {
                    let book = active_book_path(m_live_create, m_visit_create);
                    if book.is_empty() {
                        return ActionOutcome::Error("no active book for annotation".to_string());
                    }
                    let live = untracked(|| m_live_create.try_get()).unwrap_or_default();
                    let visit_page = untracked(|| m_visit_create.try_get())
                        .map(|v| v.page)
                        .unwrap_or(1);
                    let (body, passage, page, spine, author, start, end) = match args.first() {
                        Some(Value::Object(obj)) => {
                            let explicit_start = obj
                                .get("start")
                                .and_then(Value::as_u64)
                                .and_then(|n| u32::try_from(n).ok());
                            let explicit_end = obj
                                .get("end")
                                .and_then(Value::as_u64)
                                .and_then(|n| u32::try_from(n).ok());
                            let (start, end) = match (explicit_start, explicit_end) {
                                (Some(s), Some(e)) if e >= s => (s, e),
                                (Some(_), Some(_)) => {
                                    return ActionOutcome::Error(
                                        "createNote end offset must be >= start offset".to_string(),
                                    );
                                }
                                (Some(_), None) | (None, Some(_)) => {
                                    return ActionOutcome::Error(
                                        "createNote requires both start and end offsets when anchoring"
                                            .to_string(),
                                    );
                                }
                                (None, None) => (0, 0),
                            };
                            (
                                obj.get("body").and_then(Value::as_str).unwrap_or(""),
                                obj.get("passage").and_then(Value::as_str).unwrap_or(""),
                                obj.get("page")
                                    .and_then(Value::as_u64)
                                    .and_then(|n| u32::try_from(n).ok())
                                    .unwrap_or(if live.page > 0 { live.page } else { visit_page }),
                                obj.get("spine")
                                    .and_then(Value::as_str)
                                    .unwrap_or(&live.spine)
                                    .to_string(),
                                obj.get("author")
                                    .and_then(Value::as_str)
                                    .map(str::trim)
                                    .filter(|a| !a.is_empty())
                                    .unwrap_or("@agent")
                                    .to_string(),
                                start,
                                end,
                            )
                        }
                        Some(Value::String(text)) => (
                            text.as_str(),
                            args.get(1).and_then(Value::as_str).unwrap_or(""),
                            if live.page > 0 { live.page } else { visit_page },
                            live.spine.clone(),
                            "@agent".to_string(),
                            0,
                            0,
                        ),
                        _ => {
                            return ActionOutcome::Error(
                                "createNote requires a non-empty note body".to_string(),
                            );
                        }
                    };
                    let trimmed = body.trim();
                    if trimmed.is_empty() {
                        return ActionOutcome::Error("note body must not be empty".to_string());
                    }
                    if trimmed.len() > 65_536 {
                        return ActionOutcome::Error(
                            "note body exceeds 65536 byte limit".to_string(),
                        );
                    }
                    let db = crate::settings::support_dir().join("annotations.sqlite");
                    let store = match spike_library::margin::Notes::open(&db) {
                        Ok(s) => s,
                        Err(e) => return ActionOutcome::Error(e),
                    };
                    let note = spike_library::margin::NewNote {
                        book,
                        page: page.max(1),
                        spine,
                        start,
                        end,
                        passage: passage.to_string(),
                        body: trimmed.to_string(),
                        author,
                        quads: Vec::new(),
                        text_right: 0.0,
                    };
                    if let Err(e) = store.insert(&note) {
                        return ActionOutcome::Error(e);
                    }
                    if let Some(gen_sig) = m_gen_create {
                        let next = untracked(|| gen_sig.try_get()).unwrap_or(0).wrapping_add(1);
                        let _ = gen_sig.try_set(next);
                    }
                    m_stage_create.stage_command("notes-changed", json!(null));
                    ActionOutcome::Ok
                })
                .action("export", move |args: &[Value]| {
                    let book = active_book_path(m_live_export, m_visit_export);
                    if book.is_empty() {
                        return ActionOutcome::Error("no active book to export".to_string());
                    }
                    let Some(raw_dest) = args.first().and_then(Value::as_str) else {
                        return ActionOutcome::Error(
                            "export requires an absolute target path".to_string(),
                        );
                    };
                    let dest = match validate_export_path(raw_dest, &book) {
                        Ok(p) => p,
                        Err(e) => return ActionOutcome::Error(e),
                    };
                    let format = args.get(1).and_then(Value::as_str).unwrap_or("markdown");
                    let db = crate::settings::support_dir().join("annotations.sqlite");
                    let res = match format {
                        "markdown" | "md" => {
                            let title = untracked(|| m_title_export.try_get())
                                .filter(|t| !t.trim().is_empty())
                                .unwrap_or_else(|| "Slowpage".to_string());
                            crate::form::notebook::export_book_markdown(
                                &book, &title, None, &db, &dest,
                            )
                            .map(|_| ())
                        }
                        "pdf" => spike_library::margin::Notes::open(&db)
                            .and_then(|s| s.list_book(&book))
                            .and_then(|notes| {
                                let missing_quads =
                                    notes.iter().filter(|n| n.quads.is_empty()).count();
                                if missing_quads > 0 {
                                    Err(format!(
                                        "{missing_quads} note(s) have no PDF highlight quad geometry and cannot be embedded in an annotated PDF; export with format \"markdown\" to include all notes"
                                    ))
                                } else {
                                    crate::form::notebook::export_annotated_pdf(&book, &db, &dest)
                                        .map(|_| ())
                                }
                            }),
                        other => Err(format!("unsupported export format: {other}")),
                    };
                    match res {
                        Ok(()) => ActionOutcome::Ok,
                        Err(e) => ActionOutcome::Error(e),
                    }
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
