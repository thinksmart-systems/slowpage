use super::*;

#[component]
pub(crate) fn ShellRoot() -> impl IntoElement {
    let app_owner = Owner::current();
    let main_window = nsh_core::element::desktop::current_window();
    nsh_core::element::desktop::on_reopen(move || {
        main_window.focus();
    });
    form::talk::install();
    let stage = element_ref();
    let footer_stage = stage.clone();
    let title = signal(String::new());
    let trim_id = signal(settings::load(&settings::path()));
    let bold_on = signal(settings::bold_word_starts(&settings::path()));
    let controls = layout::Controls::install(bold_on);
    let empty = signal(false);
    let shelf_on = shelf_launch();
    let catalog = signal(empty_catalog());
    let imports = Imports::install(app_owner, catalog);
    let visit = signal(visit::Visit::shelf());
    visit::publish_surface(visit::Surface::Library);
    let notice = signal(String::new());
    let arrival = signal((0_u64, String::new()));
    let arrival_menu = arrival.clone();
    let shell_form = signal(form::launch());
    form::home::install(arrival, imports.dismissed, shell_form);
    let column = signal(spike_library::column::Column::default());
    #[cfg(target_os = "macos")]
    {
        let needs_folder = computed(move || shelf_on && catalog.with(|c| c.needs_folder()));
        let immersive_menu = computed(move || matches!(shell_form.get(), form::Form::Immersive));
        effect({
            let stage = stage.clone();
            let imports = imports.clone();
            move || {
                let current = trim_id.get();
                let bold = bold_on.get();
                let needs_folder = needs_folder.get();
                let immersive = immersive_menu.get();
                let stage_trim = stage.clone();
                let stage_bold = stage.clone();
                let imports_slot = imports.clone();
                let stage_immersive = stage.clone();
                set_application_menu(menus::reading_menu(
                    controls,
                    stage.clone(),
                    &current,
                    bold,
                    needs_folder,
                    move || apply_chosen(app_owner, &catalog, &imports_slot),
                    move |id: String| {
                        stage_trim.command("trim", json!(id));
                    },
                    move || {
                        let next = !bold_on.get();
                        bold_on.set(next);
                        let cleared = spike_library::column::invalidate_find_text(&column.get());
                        column.set(cleared.clone());
                        let query = if cleared.mode == spike_library::column::Mode::Find {
                            cleared.find.query.clone()
                        } else {
                            String::new()
                        };
                        stage_bold.command(
                            "bold",
                            json!({
                                "on": next,
                                "book": cleared.book,
                                "query": query,
                                "generation": cleared.find.generation,
                            }),
                        );
                    },
                    move || choose_book(arrival_menu),
                    immersive,
                    move || {
                        let reading = visit.get().surface == visit::Surface::Reading;
                        form::apply_immersive(&shell_form, reading, false, &stage_immersive);
                    },
                ));
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = shelf_on;
        on_key("mod+o", move |_| choose_book(arrival_menu));
    }
    let variant = signal(String::new());
    let left = signal(String::new());
    let right = signal(String::new());
    let html = signal(String::new());
    let show_text = signal(false);
    let title_opacity = signal(1.0_f32);
    let title_rest = signal(1.0_f32);
    let title_hover = signal(false);
    let chrome_shared = signal(false);
    let footer_opacity = signal(0.0_f32);
    let shell_on = product_shell();
    let shell_selected = signal(form::SelectId::default());
    let shell_window = signal(form::Window {
        width: 1280.0,
        height: 800.0,
    });
    let shelf_ease = signal(0_u64);
    let chrome_ease = signal(0_u64);
    let margin_ease = signal(0_u64);
    let card_ease = signal(0_u64);
    let body_opacity = animated_value(1.0_f32);
    let body_on = signal(false);
    let shelf_on = signal(false);
    let margin_live = signal(spike_library::margin::LivePage::default());
    let turns = signal(form::quiet::Turns::default());
    let writing = signal(false);
    let margin_hold = signal(spike_library::margin::Hold::default());
    let margin_fault = signal(String::new());
    let margin_note = signal(spike_library::margin::MarginInk::default());
    let margin_gen = signal(0_u64);
    let margin_notes_rev = signal(0_u64);
    let margin_measures = signal(Vec::<spike_library::margin::FreshMeasure>::new());
    let shell_chrome = signal(form::chrome_off());
    let bars_row = signal(shell_on);
    let search_query = signal(String::new());
    let history = signal(settings::load_history(&settings::path()));
    form::next::install(history);
    form::gallery::install(shell_selected, search_query);
    let zoom_scale = signal("retina-1x".to_string());
    let dropped = stage.clone();
    // Number keys select sample books and engines only in the forced spike.
    if !shell_on && !in_app_bundle() {
        for (key, command, value) in [
            ("1", "pdf", "pdfium"),
            ("2", "pdf", "hayro"),
            ("3", "epub", "webkit"),
            ("4", "epub", "blitz"),
            ("5", "epub", "text"),
            ("8", "book", "pride"),
            ("9", "book", "zhaohua"),
        ] {
            let stage = stage.clone();
            on_key(key, move |_| stage.command(command, json!(value)));
        }
    }
    on_key("mod+minus", {
        let stage = stage.clone();
        let zoom_scale = zoom_scale.clone();
        move |_| {
            zoom_scale.set("retina-1x".to_string());
            stage.command("zoom", json!("retina-1x"));
        }
    });
    on_key("mod+plus", {
        let stage = stage.clone();
        let zoom_scale = zoom_scale.clone();
        move |_| {
            zoom_scale.set("zoom-2x".to_string());
            stage.command("zoom", json!("zoom-2x"));
        }
    });
    let page_keys = KeyOptions {
        when: nsh_core::keymap::When::NotEditing,
        ..KeyOptions::default()
    };
    for (key, forward) in [
        ("left", false),
        ("right", true),
        ("space", true),
        ("shift+space", false),
        ("up", false),
        ("down", true),
        ("pageup", false),
        ("pagedown", true),
    ] {
        on_key_with(key, page_keys, move |_| {
            if !controls.open.get_untracked() {
                turn_page(&stage, &visit, &column, shell_on, forward);
            }
        });
    }
    form::notebook::bind_reading_undo(shell_form, margin_live, margin_fault);
    form::bind_image_paste(margin_note);
    let leave_keys = page_keys;
    // Older than the leave binding, so it wins only while a field is focused.
    // It passes the key on. A new-note field still receives Escape.
    let dismiss_library = form::gallery::dismiss_action(search_query, catalog);
    let region_rect = form::floating::selection::install_region_context();
    let (footnote_state, return_state) = form::floating::footnote::install_link_context();
    let footer_editing = form::quiet::install_footer_edit_context();
    let dismiss_tools = {
        let stage = stage.clone();
        move || {
            if footer_editing.get_untracked() {
                footer_editing.set(false);
                form::quiet::clear_footer_pin();
                stage.command(
                    "folio-overlay",
                    serde_json::json!({"hide_left": false, "hide_right": false}),
                );
                return true;
            }
            if footnote_state.get_untracked().is_some() {
                footnote_state.set(None);
                form::floating::footnote::clear_footnote_hover();
                stage.command("dismiss-footnote", serde_json::Value::Null);
                return true;
            }
            if region_rect.get_untracked().is_some() {
                region_rect.set(None);
                stage.command("clear-selection", serde_json::Value::Null);
                return true;
            }
            if column.get().mode == spike_library::column::Mode::Find {
                form::floating::close_search(column, margin_note, margin_live, &stage);
                return true;
            }
            shell_form.get() == form::Form::Immersive
                && form::floating::dismiss(column, writing, margin_hold, margin_note)
        }
    };
    on_key_with(
        "escape",
        KeyOptions {
            when: nsh_core::keymap::When::Always,
            pass_through: true,
            ..KeyOptions::default()
        },
        {
            let margin_note = margin_note.clone();
            let dismiss_tools = dismiss_tools.clone();
            move |_| {
                form::clear_find_escape();
                if controls.open.get_untracked() {
                    controls.dismiss(&stage);
                    form::hold_find_escape();
                    return;
                }
                if visit.get_untracked().surface == visit::Surface::Library && dismiss_library() {
                    form::hold_find_escape();
                    return;
                }
                if dismiss_tools() {
                    form::hold_find_escape();
                    return;
                }
                let current = margin_note.get();
                if let spike_library::margin::Face::Card(key) = current.face.clone() {
                    margin_note.set(spike_library::margin::cancel_card(&current, &key));
                }
            }
        },
    );
    on_key_with("escape", leave_keys, {
        let visit = visit.clone();
        let shell_form = shell_form.clone();
        let stage = stage.clone();
        let margin_note = margin_note.clone();
        move |_| {
            if form::take_find_escape()
                || (visit.get_untracked().surface == visit::Surface::Library && dismiss_library())
            {
                return;
            }
            if dismiss_tools() {
                return;
            }
            apply_leave(
                &visit,
                &shell_form,
                &margin_note,
                visit::LeaveKey::Escape,
                &stage,
            );
        }
    });
    on_key_with("mod+[", leave_keys, {
        let visit = visit.clone();
        let shell_form = shell_form.clone();
        let stage = stage.clone();
        let margin_note = margin_note.clone();
        move |_| {
            if visit.get_untracked().surface == visit::Surface::Reading
                && return_state.get_untracked().is_some()
            {
                stage.command("return-place", serde_json::Value::Null);
                return;
            }
            apply_leave(
                &visit,
                &shell_form,
                &margin_note,
                visit::LeaveKey::Back,
                &stage,
            );
        }
    });
    let find_keys = || KeyOptions {
        when: nsh_core::keymap::When::Always,
        pass_through: false,
        ..KeyOptions::default()
    };
    let search_library = form::gallery::search_action();
    on_key_with("mod+f", find_keys(), {
        let column = column.clone();
        let note = margin_note.clone();
        let live = margin_live.clone();
        let form = shell_form.clone();
        let stage = stage.clone();
        let visit = visit.clone();
        move |_| {
            if visit.get().surface == visit::Surface::Library {
                search_library();
                return;
            }
            form::floating::open_search(column, note, live, &stage);
            if !form::immersive_on() {
                let opened = form::show_reading_margin(form.get());
                if opened != form.get() {
                    let shown = form::margin_column_open(opened);
                    form.set(opened);
                    form::publish_margin(shown);
                    stage.command("margin", serde_json::json!(shown));
                }
            }
        }
    });
    on_key_with(IMMERSIVE_KEY, leave_keys, {
        let visit = visit.clone();
        let shell_form = shell_form.clone();
        let stage = stage.clone();
        move |_| {
            let reading = visit.get().surface == visit::Surface::Reading;
            form::apply_immersive(&shell_form, reading, false, &stage);
        }
    });
    let import_peer = {
        let imports = imports.clone();
        move |peer| match peer {
            form::Peer::AppleBooks => stream_import(
                app_owner,
                catalog,
                imports.clone(),
                apple_scope(),
                SourceName::AppleBooks,
            ),
            form::Peer::Calibre => {
                if let Some(scope) = calibre_scope() {
                    stream_import(
                        app_owner,
                        catalog,
                        imports.clone(),
                        scope,
                        SourceName::Calibre,
                    );
                } else {
                    apply_chosen(app_owner, &catalog, &imports);
                }
            }
            form::Peer::AddFolder => apply_chosen(app_owner, &catalog, &imports),
        }
    };
    let source_menu = signal(false);
    let reading_query = signal(String::new());
    let shell_library = signal(shelf::project(
        &catalog.get(),
        shell_selected.get(),
        &history.get(),
    ));
    effect({
        let visit = visit.clone();
        let history = history.clone();
        let imports = imports.clone();
        let last_read = std::cell::RefCell::new(None);
        move || {
            let current = visit.get();
            if current.surface == visit::Surface::Library {
                let rows = settings::load_history(&settings::path());
                if let Some(path) = last_read.take() {
                    if rows.iter().any(|row| row.path == path) {
                        imports.opened(app_owner, catalog, PathBuf::from(path));
                    }
                }
                history.set(rows);
            } else {
                last_read.replace(Some(current.path));
            }
        }
    });
    effect({
        let stage = stage.clone();
        let seen = std::cell::Cell::new(0_u64);
        move || {
            let (seq, path) = arrival.get();
            if path.is_empty() || !visit::fresh_arrival(seq, seen.get()) {
                return;
            }
            seen.set(seq);
            receive_file(
                &visit,
                &shell_form,
                &notice,
                &stage,
                &title,
                &variant,
                &history,
                &body_on,
                &shelf_on,
                &path,
            );
        }
    });
    listen_for_opens(arrival);
    effect(move || {
        let mut shelf =
            history.with(|rows| catalog.with(|c| shelf::project(c, shell_selected.get(), rows)));
        let settings_path = settings::path();
        shelf.lists = settings::load_lists(&settings_path)
            .into_iter()
            .map(|row| form::BookList {
                label: row.label,
                count: row.count,
                color: row.color,
            })
            .collect();
        shelf.chat = settings::load_chat(&settings_path)
            .into_iter()
            .map(|row| form::ChatLine {
                kind: row.kind,
                text: row.text,
            })
            .collect();
        set_if_changed(shell_library, shelf);
    });
    if crate::scopes::form_fixture_enabled() {
        // This composition includes a seeded conversation. Exercise the
        // expanded layout through the same command as the panel button.
        shell_form.set(form::step(form::launch(), form::Command::TogglePanel));
        if let Some(root) = env_path_or("SLOWPAGE_LIBRARY", "SUPERREADER_LIBRARY") {
            stream_import(
                app_owner,
                catalog.clone(),
                imports.clone(),
                root_scope(root),
                SourceName::AppleBooks,
            );
        }
        if let Some(root) = env_path_or("SLOWPAGE_CALIBRE", "SUPERREADER_CALIBRE") {
            stream_import(
                app_owner,
                catalog.clone(),
                imports.clone(),
                root_scope(root),
                SourceName::Calibre,
            );
        }
        if let Some(root) = env_path_or("SLOWPAGE_FOLDER", "SUPERREADER_FOLDER") {
            stream_import(
                app_owner,
                catalog.clone(),
                imports.clone(),
                root_scope(root),
                SourceName::Folder("~/Books".into()),
            );
        }
    } else if shell_on {
        sources::restore(app_owner, catalog, imports.clone());
    }
    let agent_registry = agent_bridge::mount_without_appearance(agent_bridge::BridgeHandles {
        shell_on,
        stage: std::sync::Arc::new(stage.clone()),
        visit: visit.clone(),
        shell_form: shell_form.clone(),
        shell_selected: shell_selected.clone(),
        shell_library: shell_library.clone(),
        search_query: search_query.clone(),
        title: title.clone(),
        variant: variant.clone(),
        left: left.clone(),
        right: right.clone(),
        notice: notice.clone(),
        trim_id: trim_id.clone(),
        bold_on: bold_on.clone(),
        zoom_scale: zoom_scale.clone(),
        history: history.clone(),
        margin_live: margin_live.clone(),
        margin_note: margin_note.clone(),
        margin_fault: margin_fault.clone(),
        body_on: Some(body_on),
        shelf_on: Some(shelf_on),
        home_shown: use_context::<form::home::Home>().map(|h| h.shown),
        pdf_mode: Some(controls.pdf_mode),
        margin_gen: Some(margin_gen),
    });
    let agent_presence = agent_presence::install();
    let _live_bridge = agent_bridge::use_live_agent_bridge();
    let _control_socket = control_ipc::start_control_ipc(agent_registry);
    if let Some(ap_handle) = alan::start_live_ap_listener(&settings::support_dir()) {
        let _ = stored(ap_handle);
    }
    effect({
        let catalog = catalog.clone();
        move || {
            let entries = spike_library::slowpage_fs::BookEntry::from_catalog(&catalog.get());
            alan::sync_live_books(entries);
        }
    });
    effect({
        let margin_live = margin_live.clone();
        let title = title.clone();
        move || {
            let live = margin_live.get();
            if live.book.is_empty() || live.page == 0 {
                alan::sync_live_page(None);
            } else {
                alan::sync_live_page(Some(spike_library::slowpage_fs::CurrentPage {
                    book_id: alan::resolve_book_id_for_path(&live.book),
                    title: title.get(),
                    spine: live.spine,
                    page: live.page,
                    total_pages: 0,
                    selection_passage: None,
                }));
            }
        }
    });
    let drop_visit = visit.clone();
    let drop_notice = notice.clone();
    let drop_title = title.clone();
    let drop_variant = variant.clone();
    let drop_history = history.clone();
    let drop_body = body_on.clone();
    let drop_shelf = shelf_on.clone();
    let drop_form = shell_form.clone();
    let root_visit = visit.clone();
    let root_notice = notice.clone();
    view()
        .relative()
        .flex_1()
        .bg(move || {
            let paper = visit::paper_background(shell_on, root_visit.get().surface);
            match material::root_fill_now(shell_on, paper) {
                material::Fill::Clear => hsla(0.0, 0.0, 1.0, 0.0),
                material::Fill::Paper => rgb(reading::paper_u32()).to_hsla(),
                material::Fill::Field => rgb(form::FIELD_HEX).to_hsla(),
            }
        })
        .on_file_drop(move |event: &FileDropEvent| {
            if let Some(path) = event
                .uris
                .iter()
                .find_map(|uri| books::path_from_file_url(uri))
            {
                receive_file(
                    &drop_visit,
                    &drop_form,
                    &drop_notice,
                    &dropped,
                    &drop_title,
                    &drop_variant,
                    &drop_history,
                    &drop_body,
                    &drop_shelf,
                    &path,
                );
                if drop_visit.get().path == path {
                    if let Some(cmd) = spike_library::dropped_open(std::path::Path::new(&path)) {
                        drop_title.set(cmd.title().to_string());
                    }
                }
            }
        })
        .child(
            view()
                .flex_1()
                .relative()
                .on_layout({
                    // The shell mounts before reader.stage can publish its first native event.
                    let window = shell_window.clone();
                    move |bounds: &Bounds<Points>| {
                        let width = f64::from(bounds.size.width.0);
                        let height = f64::from(bounds.size.height.0);
                        if width > 1.0 && height > 1.0 {
                            window.set(form::Window { width, height });
                        }
                    }
                })
                .child(
                    native("reader.stage")
                        .element_ref(&stage)
                        .flex_1()
                        .on_native_event({
                            let stage = stage.clone();
                            let history_stamp = std::cell::Cell::new(None);
                            move |event: &NativeEvent| {
                                if event.name.as_ref() == "ease" {
                                    let stamps = form::marginalia::ease_stamps(&event.data);
                                    body_opacity.set(shelf_pass::body_alpha() as f32);
                                    batch(|| {
                                        set_if_changed(shelf_ease, stamps.shelf);
                                        set_if_changed(chrome_ease, stamps.chrome);
                                        set_if_changed(margin_ease, stamps.margin);
                                        set_if_changed(card_ease, stamps.card);
                                        note_shelf_flags(&visit, &body_on, &shelf_on);
                                    });
                                    return;
                                }
                                match event.name.as_ref() {
                                    "pdf-scroll" => return controls.receive_scroll(&event.data),
                                    "status" => {}
                                    _ => return,
                                }
                                batch(|| {
                                    let settings_path = settings::path();
                                    let stamp = settings_file_stamp(&settings_path);
                                    if stamp != history_stamp.get() {
                                        history_stamp.set(stamp);
                                        set_if_changed(
                                            history,
                                            settings::load_history(&settings_path),
                                        );
                                    }
                                    let page = event.data["page"].as_u64().unwrap_or(0) as u32;
                                    let pages = event.data["pages"].as_u64().unwrap_or(0) as u32;
                                    set_if_changed(
                                        turns,
                                        form::quiet::Turns {
                                            back: event.data["can_back"] == true,
                                            next: event.data["can_next"] == true,
                                        },
                                    );
                                    if pages > 0 {
                                        let mut current = visit.get();
                                        if current.surface == visit::Surface::Reading
                                            && current.page != page
                                        {
                                            current.page = page.max(1);
                                            visit.set(current);
                                        }
                                    }
                                    let next_live = spike_library::margin::LivePage {
                                        book: event.data["margin_book"]
                                            .as_str()
                                            .unwrap_or("")
                                            .to_string(),
                                        spine: event.data["margin_spine"]
                                            .as_str()
                                            .unwrap_or("")
                                            .to_string(),
                                        page: event.data["margin_page"].as_u64().unwrap_or(0)
                                            as u32,
                                        page_w: event.data["margin_pw"].as_f64().unwrap_or(0.0),
                                        page_h: event.data["margin_ph"].as_f64().unwrap_or(0.0),
                                        moving: event.data["margin_moving"]
                                            .as_bool()
                                            .unwrap_or(false),
                                    };
                                    let previous = margin_live.get();
                                    if previous != next_live {
                                        if previous.book != next_live.book
                                            || previous.spine != next_live.spine
                                            || previous.page != next_live.page
                                        {
                                            writing.set(false);
                                        }
                                        margin_live.set(next_live.clone());
                                    }
                                    let order = event.data["margin_order"]
                                        .as_array()
                                        .map(|items| {
                                            items
                                                .iter()
                                                .filter_map(|item| {
                                                    item.as_str().map(str::to_string)
                                                })
                                                .collect::<Vec<_>>()
                                        })
                                        .unwrap_or_default();
                                    let excerpt = event.data["margin_excerpt"]
                                        .as_str()
                                        .unwrap_or("")
                                        .to_string();
                                    crate::web::set_reading_excerpt(&excerpt);
                                    let mut shelf = column.get();
                                    if shelf.book != next_live.book {
                                        shelf = spike_library::column::clear_book(
                                            &shelf,
                                            &next_live.book,
                                        );
                                        let path =
                                            settings::support_dir().join("annotations.sqlite");
                                        if let Ok(marks) = spike_library::column::Marks::open(&path)
                                        {
                                            if let Ok(rows) = marks.list(&shelf.book) {
                                                shelf = spike_library::column::reload(&shelf, rows);
                                            }
                                        }
                                    }
                                    if shelf.order != order {
                                        shelf.order = order;
                                    }
                                    let place = form::reading_place(&next_live);
                                    let (shelf, hit) =
                                        form::apply_find_status(&shelf, &event.data, &place);
                                    if let Some(hit) = hit.as_ref() {
                                        form::send_landing(&stage, hit);
                                    }
                                    form::commit_column(&column, shelf);
                                    let gen = event.data["book_gen"].as_u64().unwrap_or(0);
                                    let prev_gen = margin_gen.get_untracked();
                                    set_if_changed(margin_gen, gen);
                                    if footer_editing.get_untracked()
                                        && (next_live.moving
                                            || prev_gen != gen
                                            || previous.book != next_live.book
                                            || event.data["empty"] == true)
                                    {
                                        footer_editing.set(false);
                                        form::quiet::clear_footer_pin();
                                        stage.command(
                                            "folio-overlay",
                                            serde_json::json!({"hide_left": false, "hide_right": false}),
                                        );
                                    }
                                    let next_measures = crate::visit::fresh_measures(
                                        event
                                            .data
                                            .get("margin_measures")
                                            .unwrap_or(&serde_json::Value::Null),
                                    );
                                    set_if_changed(margin_measures, next_measures);
                                    set_if_changed(
                                        margin_notes_rev,
                                        event.data["notes_rev"].as_u64().unwrap_or(0),
                                    );
                                    let updated = margin_note.with_untracked(|cur| {
                                        form::absorb_margin(cur, &event.data, &next_live)
                                    });
                                    set_if_changed(margin_note, updated);
                                    set_if_changed(
                                        region_rect,
                                        form::floating::selection::parse_region(
                                            event
                                                .data
                                                .get("region")
                                                .unwrap_or(&serde_json::Value::Null),
                                        ),
                                    );
                                    set_if_changed(
                                        footnote_state,
                                        form::floating::footnote::parse_footnote(
                                            event
                                                .data
                                                .get("footnote")
                                                .unwrap_or(&serde_json::Value::Null),
                                        ),
                                    );
                                    set_if_changed(
                                        return_state,
                                        form::floating::footnote::parse_return(
                                            event
                                                .data
                                                .get("return_place")
                                                .unwrap_or(&serde_json::Value::Null),
                                        ),
                                    );
                                    if let Some(ask_id) = event.data["region_ask_note_id"].as_i64()
                                    {
                                        form::floating::selection::open_region_ask(
                                            margin_hold,
                                            margin_note,
                                            &next_live.book,
                                            ask_id,
                                        );
                                    }
                                    set_str_if_changed(
                                        title,
                                        event.data["title"].as_str().unwrap_or(""),
                                    );
                                    set_str_if_changed(
                                        variant,
                                        event.data["variant"].as_str().unwrap_or(""),
                                    );
                                    controls.receive(&event.data);
                                    set_str_if_changed(
                                        left,
                                        event.data["left"].as_str().unwrap_or(""),
                                    );
                                    set_str_if_changed(
                                        right,
                                        event.data["right"].as_str().unwrap_or(""),
                                    );
                                    set_if_changed(
                                        show_text,
                                        event.data["show_text"].as_bool().unwrap_or(false),
                                    );
                                    let faded =
                                        event.data["title_opacity"].as_f64().unwrap_or(1.0) as f32;
                                    let shared =
                                        event.data["chrome_shared"].as_bool().unwrap_or(false);
                                    set_if_changed(chrome_shared, shared);
                                    set_if_changed(title_rest, faded);
                                    if shared || !title_hover.get_untracked() {
                                        set_if_changed(title_opacity, faded);
                                    }
                                    set_if_changed(
                                        footer_opacity,
                                        event.data["footer_opacity"].as_f64().unwrap_or(1.0) as f32,
                                    );
                                    set_if_changed(
                                        bars_row,
                                        event.data["bars_row"].as_bool().unwrap_or(false),
                                    );
                                    set_if_changed(
                                        empty,
                                        event.data["empty"].as_bool().unwrap_or(false),
                                    );
                                    if let (Some(width), Some(height)) = (
                                        event.data["stage_w"].as_f64(),
                                        event.data["stage_h"].as_f64(),
                                    ) {
                                        if width > 1.0 && height > 1.0 {
                                            set_if_changed(
                                                shell_window,
                                                form::Window { width, height },
                                            );
                                        }
                                    }
                                    let mut chrome = shell_chrome.get_untracked();
                                    if let Some(span) = event.data["bar_w"].as_f64() {
                                        if span > 1.0 {
                                            chrome.bar = span as f32;
                                        }
                                    }
                                    if let Some(shown) = event.data["lights_visible"].as_bool() {
                                        chrome.lights = shown;
                                    }
                                    if let Some(top) = event.data["content_top"].as_f64() {
                                        chrome.top = top as f32;
                                    }
                                    set_if_changed(shell_chrome, chrome);
                                    if let Some(id) = event.data["trim"].as_str() {
                                        set_str_if_changed(trim_id, id);
                                    }
                                    if let Some(body) = event.data["html"].as_str() {
                                        set_str_if_changed(html, body);
                                    }
                                });
                            }
                        }),
                )
                .child(when(
                    move || visit::show_library(shell_on, visit.get().surface) || shelf_on.get(),
                    {
                        let import_peer = import_peer.clone();
                        let stage = stage.clone();
                        move || {
                            let stage_open = stage.clone();
                            form::mount(
                                shell_form,
                                shell_selected,
                                shell_window,
                                shell_chrome,
                                shell_library,
                                source_menu,
                                shelf_ease,
                                search_query,
                                Some(stage.clone()),
                                import_peer.clone(),
                                move |path, from| {
                                    if !ready_book(&path) {
                                        notice.set(visit::OPEN_REFUSAL.to_string());
                                        return;
                                    }
                                    let page = settings::resume_page(&settings::path(), &path);
                                    record_simulated_open(&path, page);
                                    notice.set(String::new());
                                    // Immersion removes the library immediately. Fade in the page
                                    // without keeping a second copy of the shelf above the stage.
                                    shelf_pass::note_shelf(shell_form.get());
                                    footer_editing.set(false);
                                    form::quiet::clear_footer_pin();
                                    form::show_reading(&shell_form);
                                    let mut current = visit.get();
                                    current.scroll = form::shelf_scroll();
                                    commit_visit(&visit, visit::open_cover(&current, &path, page));
                                    shelf_pass::intend_reading(&path, None);
                                    body_opacity.set(shelf_pass::body_alpha() as f32);
                                    note_shelf_flags(&visit, &body_on, &shelf_on);
                                    if let Some(name) = cover_title(&shell_library.get(), &path) {
                                        title.set(name);
                                    }
                                    variant.set(String::new());
                                    stage_open.command(
                                        "open",
                                        match from {
                                            form::CoverFrom::Note(id) => {
                                                json!({"path":path,"note":id})
                                            }
                                            _ => json!(path),
                                        },
                                    );
                                    history.set(settings::load_history(&settings::path()));
                                },
                            )
                        }
                    },
                )),
        )
        .child(when(
            {
                let bars_row = bars_row.clone();
                let visit = visit.clone();
                move || visit::show_reader_chrome(shell_on, bars_row.get(), visit.get().surface)
            },
            {
                move || {
                    if shell_on {
                        return form::quiet::book_title(
                            column,
                            title,
                            title_opacity,
                            shell_chrome,
                            shell_form,
                            shell_window,
                        );
                    }
                    view()
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .h(px(44.0))
                        .px_4()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .opacity(title_opacity)
                        .on_mouse_enter({
                            move |_: &MouseEvent| {
                                if !chrome_shared.get() {
                                    title_hover.set(true);
                                    title_opacity.set(1.0);
                                }
                            }
                        })
                        .on_mouse_leave({
                            move |_: &MouseEvent| {
                                if !chrome_shared.get() {
                                    title_hover.set(false);
                                    title_opacity.set(title_rest.get());
                                }
                            }
                        })
                        .child(
                            text(move || title.get())
                                .text_size(px(15.0))
                                .text_color(hsla(0.0, 0.0, 0.12, 1.0)),
                        )
                        .child(
                            text(move || variant.get())
                                .text_size(px(13.0))
                                .text_color(hsla(0.0, 0.0, 0.12, 1.0)),
                        )
                }
            },
        ))
        .child(when(
            {
                let bars_row = bars_row.clone();
                let visit = visit.clone();
                move || visit::show_reader_chrome(shell_on, bars_row.get(), visit.get().surface)
            },
            move || {
                form::quiet::footer(
                    left,
                    right,
                    shell_form,
                    shell_on,
                    shell_window,
                    footer_stage.clone(),
                    controls,
                    footer_opacity,
                )
            },
        ))
        .child(when(
            move || visit::show_reading_chrome(shell_on, visit.get().surface, shelf_on.get()),
            {
                let import_peer = import_peer.clone();
                let stage = stage.clone();
                move || {
                    let stage_back = stage.clone();
                    let stage_chrome = stage.clone();
                    form::reading_chrome(
                        shell_form,
                        title_opacity,
                        shell_selected,
                        shell_window,
                        shell_chrome,
                        shell_library,
                        source_menu,
                        reading_query,
                        chrome_ease,
                        import_peer.clone(),
                        move || {
                            apply_leave(
                                &visit,
                                &shell_form,
                                &margin_note,
                                visit::LeaveKey::Back,
                                &stage_back,
                            );
                            body_opacity.set(shelf_pass::body_alpha() as f32);
                            note_shelf_flags(&visit, &body_on, &shelf_on);
                        },
                        stage_chrome,
                    )
                }
            },
        ))
        .child(when(move || shell_on && body_on.get(), {
            let stage = stage.clone();
            move || {
                let stage = stage.clone();
                let layout = form::quiet::editor_layout(margin_note, column);
                let margin_phase = computed(move || {
                    let _ = margin_ease.get();
                    form::marginalia::margin_phase(shell_window.get())
                });
                view()
                    .absolute()
                    .size_full()
                    .pointer_events(PointerEvents::BoxNone)
                    .bind_opacity(&body_opacity)
                    .child(dynamic(move || {
                        layout();
                        controls.observe_panel();
                        shell_form.with(|_| ());
                        shell_window.with(|_| ());
                        shell_chrome.with(|_| ());
                        margin_phase.get();
                        margin_live.with(|_| ());
                        margin_hold.with(|_| ());
                        writing.with(|_| ());
                        margin_gen.with(|_| ());
                        margin_notes_rev.with(|_| ());
                        margin_measures.with(|_| ());
                        turns.with(|_| ());
                        untracked(|| {
                            form::reading_margin(
                                shell_form,
                                shell_window,
                                shell_chrome,
                                stage.clone(),
                                margin_ease,
                                card_ease,
                                margin_live,
                                margin_hold,
                                margin_fault,
                                writing,
                                margin_note,
                                margin_gen,
                                margin_measures,
                                column,
                                title_opacity,
                                turns,
                            )
                        })
                    }))
            }
        }))
        .child(form::floating::appearance::overlay(
            controls, stage, body_on,
        ))
        .child(when(move || show_text.get(), {
            let html = html.clone();
            move || {
                text_view()
                    .absolute()
                    .inset(px(0.0))
                    .html(move || SharedString::from(html.get()))
                    .selectable(true)
                    .p_6()
                    .bg(hsla(40.0, 0.25, 0.97, 1.0))
            }
        }))
        .child(when(
            {
                let notice = root_notice.clone();
                let fault = margin_fault.clone();
                let note = margin_note.clone();
                let visit = visit.clone();
                move || {
                    let reading = visit.get().surface == visit::Surface::Reading;
                    !notice.get().is_empty()
                        || (reading
                            && (!fault.get().is_empty() || !note.get().notice_line().is_empty()))
                }
            },
            {
                let notice = root_notice.clone();
                let fault = margin_fault.clone();
                let note = margin_note.clone();
                move || {
                    view()
                        .absolute()
                        .top(px(tokens::CHROME_H + 6.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .pointer_events(PointerEvents::None)
                        .child(
                            view()
                                .h(px(28.0))
                                .px(px(12.0))
                                .rounded(px(14.0))
                                .bg(rgb(tokens::CARD).to_hsla())
                                .border_1()
                                .border_color(hsla(0.0, 0.0, 0.0, 0.08))
                                .shadow(tokens::card_shadows())
                                .flex()
                                .items_center()
                                .child(
                                    text(move || {
                                        let open = notice.get();
                                        if !open.is_empty() {
                                            open
                                        } else {
                                            let save = note.get().notice_line();
                                            if !save.is_empty() {
                                                save
                                            } else {
                                                fault.get()
                                            }
                                        }
                                    })
                                    .text_size(px(13.0))
                                    .text_color(rgb(tokens::INK).to_hsla()),
                                ),
                        )
                }
            },
        ))
        .child(agent_presence::overlay(agent_presence))
}
