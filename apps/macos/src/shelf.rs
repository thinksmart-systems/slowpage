use objc2_foundation::{NSDate, NSTimeZone};
use spike_library::{plate_color, Book, Catalog, OpenKind};

use crate::form::{CoverCard, LibraryCounts, LibraryIn, SelectId, SourceIn};
use crate::settings::ReadingRecord;

pub(crate) fn select_id_value(id: &SelectId) -> String {
    match id {
        SelectId::AllBooks => "all-books".to_string(),
        SelectId::Reading => "reading".to_string(),
        SelectId::Want => "want".to_string(),
        SelectId::Done => "done".to_string(),
        SelectId::Pdf => "pdf".to_string(),
        SelectId::Notes => "notes".to_string(),
        SelectId::AddSource => "add-source".to_string(),
        SelectId::Settings => "settings".to_string(),
        SelectId::Source(label) => format!("source:{label}"),
    }
}

fn parse_select_id(raw: &str) -> Option<SelectId> {
    match raw {
        "all-books" => Some(SelectId::AllBooks),
        "reading" => Some(SelectId::Reading),
        "want" => Some(SelectId::Want),
        "done" => Some(SelectId::Done),
        "pdf" => Some(SelectId::Pdf),
        "notes" => Some(SelectId::Notes),
        "add-source" => Some(SelectId::AddSource),
        "settings" => Some(SelectId::Settings),
        other => other
            .strip_prefix("source:")
            .filter(|label| !label.is_empty())
            .map(|label| SelectId::Source(label.to_string())),
    }
}

fn sidebar_shown(current: crate::form::Form) -> bool {
    matches!(
        current,
        crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Shown,
            ..
        }
    )
}

fn chat_shown(current: crate::form::Form) -> bool {
    matches!(
        current,
        crate::form::Form::Full {
            chat: crate::form::Presence::Shown,
            ..
        }
    )
}

/// Registers Library section semantic controls on the active `AgentRegistry`.
pub fn register_agent_controls(
    registry: &nsh_ui_sdk::AgentRegistry,
    handles: &crate::agent_bridge::BridgeHandles,
) {
    use std::collections::BTreeMap;

    use nsh_core::prelude::untracked;
    use nsh_ui_sdk::{
        register_control, use_input_parts, use_switch_parts, use_tabs_parts, with_agent_scope,
        ActionOutcome, AgentItem, AgentScope, ComponentDescriptor, InputPartsConfig,
        RovingOrientation, SwitchPartsConfig, TabsPartsConfig,
    };
    use serde_json::{json, Value};

    with_agent_scope(AgentScope::section("Library"), || {
        let selected = handles.shell_selected;
        let library = handles.shell_library;
        let home_shown_tabs = handles.home_shown;
        let home_shown_search = handles.home_shown;
        let home_shown_chat = handles.home_shown;
        let _ = use_tabs_parts(
            TabsPartsConfig::new(
                "library-section",
                "Library Section",
                vec![
                    AgentItem::new("all-books", "全部书籍"),
                    AgentItem::new("reading", "正在读"),
                    AgentItem::new("want", "想读"),
                    AgentItem::new("done", "已读完"),
                    AgentItem::new("pdf", "PDF"),
                    AgentItem::new("notes", "高亮与笔记"),
                    AgentItem::new("settings", "设置"),
                ],
                move || {
                    untracked(|| selected.try_get())
                        .map(|cur| select_id_value(&cur))
                        .unwrap_or_else(|| "all-books".to_string())
                },
                move |raw| {
                    let next = parse_select_id(raw)
                        .ok_or_else(|| format!("unknown library section: {raw}"))?;
                    if !selected.try_set(next) {
                        return Err("section signal disposed".to_string());
                    }
                    if let Some(home_shown) = home_shown_tabs {
                        let _ = home_shown.try_set(false);
                    }
                    Ok(())
                },
            )
            .orientation(RovingOrientation::Vertical)
            .closed(true)
            .reveals(true)
            .items_fn(move || {
                let mut items = vec![
                    AgentItem::new("all-books", "全部书籍"),
                    AgentItem::new("reading", "正在读"),
                    AgentItem::new("want", "想读"),
                    AgentItem::new("done", "已读完"),
                    AgentItem::new("pdf", "PDF"),
                    AgentItem::new("notes", "高亮与笔记"),
                    AgentItem::new("settings", "设置"),
                ];
                if let Some(lib) = untracked(|| library.try_get()) {
                    items.extend(
                        lib.sources
                            .into_iter()
                            .map(|s| AgentItem::new(format!("source:{}", s.label), s.label)),
                    );
                }
                items
            })
            .extra_state_fn(move || {
                untracked(|| selected.try_get())
                    .map(|cur| {
                        BTreeMap::from([(
                            "title".to_string(),
                            json!(crate::form::selected_title(&cur)),
                        )])
                    })
                    .unwrap_or_default()
            }),
        );

        let query = handles.search_query;
        let lib_search = handles.shell_library;
        let _ = use_input_parts(
            InputPartsConfig::search(
                "library-search",
                "Library Search",
                move || untracked(|| query.try_get()).unwrap_or_default(),
                move |next| {
                    if !query.try_set(next.to_string()) {
                        return Err("search signal disposed".to_string());
                    }
                    if !next.is_empty() {
                        if let Some(home_shown) = home_shown_search {
                            let _ = home_shown.try_set(false);
                        }
                    }
                    Ok(())
                },
            )
            .extra_state_fn(move || {
                let needle = untracked(|| query.try_get()).unwrap_or_default();
                untracked(|| lib_search.try_get())
                    .map(|lib| {
                        BTreeMap::from([(
                            "matchingBooks".to_string(),
                            json!(searched(lib, &needle).book_count),
                        )])
                    })
                    .unwrap_or_default()
            }),
        );

        let lib_books = handles.shell_library;
        let lib_text = handles.shell_library;
        let lib_state = handles.shell_library;
        let q_books = handles.search_query;
        let q_text = handles.search_query;
        let q_state = handles.search_query;
        let visit_sig = handles.visit;
        let visit_scroll = handles.visit;
        let handles_open = handles.clone();
        let reg_open = registry.clone();
        register_control(
            ComponentDescriptor::new("list")
                .id("library-books")
                .label("Shelf Books")
                .auto_observe(true)
                .items_fn(move || {
                    let Some(lib) = untracked(|| lib_books.try_get()) else {
                        return Vec::new();
                    };
                    let needle = untracked(|| q_books.try_get()).unwrap_or_default();
                    searched(lib, &needle)
                        .covers
                        .into_iter()
                        .map(|card| match card.open_path {
                            Some(path) => AgentItem::new(path, card.title),
                            None => AgentItem::with_disabled(card.title.clone(), card.title, true),
                        })
                        .collect()
                })
                .text_fn(move || {
                    let Some(lib) = untracked(|| lib_text.try_get()) else {
                        return Vec::new();
                    };
                    let needle = untracked(|| q_text.try_get()).unwrap_or_default();
                    searched(lib, &needle)
                        .continue_reading
                        .into_iter()
                        .map(|c| {
                            if c.position.is_empty() {
                                c.title
                            } else {
                                format!("{} ({})", c.title, c.position)
                            }
                        })
                        .collect()
                })
                .state_fn(move || {
                    let mut map = BTreeMap::new();
                    if let Some(lib) = untracked(|| lib_state.try_get()) {
                        let needle = untracked(|| q_state.try_get()).unwrap_or_default();
                        let f = searched(lib, &needle);
                        map.insert("count".to_string(), json!(f.book_count));
                        map.insert("empty".to_string(), json!(f.empty));
                        map.insert(
                            "continueReadingCount".to_string(),
                            json!(f.continue_reading.len()),
                        );
                    }
                    if let Some(v) = untracked(|| visit_sig.try_get()) {
                        map.insert(
                            "surface".to_string(),
                            json!(crate::agent_bridge::surface_name(v.surface)),
                        );
                    }
                    map.insert("scroll".to_string(), json!(crate::form::shelf_scroll()));
                    map
                })
                .action("open", move |args: &[Value]| {
                    let Some(target) = args.first().and_then(Value::as_str) else {
                        return ActionOutcome::Error("missing book path or title".to_string());
                    };
                    let Some(lib) = untracked(|| handles_open.shell_library.try_get()) else {
                        return ActionOutcome::Error("library unavailable".to_string());
                    };
                    let needle =
                        untracked(|| handles_open.search_query.try_get()).unwrap_or_default();
                    let filtered = searched(lib.clone(), &needle);
                    let path = filtered
                        .covers
                        .iter()
                        .chain(lib.covers.iter())
                        .chain(lib.continue_reading.iter())
                        .find_map(|c| {
                            let p = c.open_path.as_deref()?;
                            (p == target
                                || c.title.eq_ignore_ascii_case(target)
                                || c.title == target)
                                .then(|| p.to_string())
                        })
                        .ok_or_else(|| format!("book not found on shelf: {target}"));
                    match path {
                        Ok(p) => {
                            crate::agent_bridge::open_shelf_book(
                                &handles_open,
                                &reg_open,
                                &p,
                                true,
                            );
                            ActionOutcome::Ok
                        }
                        Err(e) => ActionOutcome::Error(e),
                    }
                })
                .action("scroll", move |args: &[Value]| {
                    let delta = match args.first() {
                        None => 220.0,
                        Some(v) => match v.as_f64() {
                            Some(n) if n.is_finite() => n,
                            _ => {
                                return ActionOutcome::Error(
                                    "scroll delta must be a finite number".to_string(),
                                );
                            }
                        },
                    };
                    if let Some(v) = untracked(|| visit_scroll.try_get()) {
                        if v.surface != crate::visit::Surface::Library {
                            return ActionOutcome::Error("shelf is not active".to_string());
                        }
                    }
                    crate::form::nudge_shelf(delta as f32);
                    ActionOutcome::Ok
                }),
        );

        let sf1 = handles.shell_form;
        let sf2 = handles.shell_form;
        let sf3 = handles.shell_form;
        let _ = use_switch_parts(
            SwitchPartsConfig::new(
                "library-sidebar",
                "Sidebar",
                move || untracked(|| sf1.try_get()).is_some_and(sidebar_shown),
                move |desired| {
                    let cur = untracked(|| sf2.try_get())
                        .ok_or_else(|| "form signal disposed".to_string())?;
                    if !matches!(cur, crate::form::Form::PageAndPanel { .. }) {
                        return Err("Sidebar requires an open book".into());
                    }
                    if sidebar_shown(cur) != desired {
                        sf2.try_set(crate::form::step(cur, crate::form::Command::ToggleSidebar));
                    }
                    Ok(())
                },
            )
            .disabled_fn(move || {
                untracked(|| sf3.try_get())
                    .map(|c| !matches!(c, crate::form::Form::PageAndPanel { .. }))
                    .unwrap_or(true)
            }),
        );

        let cf1 = handles.shell_form;
        let cf2 = handles.shell_form;
        let cf3 = handles.shell_form;
        let _ = use_switch_parts(
            SwitchPartsConfig::new(
                "library-chat",
                "Library Chat Panel",
                move || untracked(|| cf1.try_get()).is_some_and(chat_shown),
                move |desired| {
                    let cur = untracked(|| cf2.try_get())
                        .ok_or_else(|| "form signal disposed".to_string())?;
                    if !matches!(cur, crate::form::Form::Full { .. }) {
                        return Err("chat panel requires Full shell form".to_string());
                    }
                    if chat_shown(cur) != desired {
                        cf2.try_set(crate::form::step(cur, crate::form::Command::TogglePanel));
                    }
                    if desired {
                        if let Some(home_shown) = home_shown_chat {
                            let _ = home_shown.try_set(false);
                        }
                    }
                    Ok(())
                },
            )
            .disabled_fn(move || {
                untracked(|| cf3.try_get())
                    .map(|c| !matches!(c, crate::form::Form::Full { .. }))
                    .unwrap_or(true)
            }),
        );
    });
}

use crate::sources::cloud::Unavailable;

pub fn project(catalog: &Catalog, selected: SelectId, history: &[ReadingRecord]) -> LibraryIn {
    let mut history_map: std::collections::HashMap<&str, &ReadingRecord> =
        std::collections::HashMap::with_capacity(history.len());
    for row in history {
        history_map.entry(row.path.as_str()).or_insert(row);
    }
    let lookup = |book: &Book| -> Option<&ReadingRecord> {
        let cmd = book.open_command()?;
        let path = cmd.path().as_path();
        if let Some(s) = path.to_str() {
            history_map.get(s).copied()
        } else {
            let owned = path.display().to_string();
            history_map.get(owned.as_str()).copied()
        }
    };
    let mut paths = std::collections::HashSet::with_capacity(catalog.books().len());
    let ready: Vec<&Book> = catalog
        .books()
        .iter()
        .filter(|book| book.is_cloud() || book_path(book).is_some_and(|path| paths.insert(path)))
        .collect();
    let counts = LibraryCounts {
        all: ready.len() as u32,
        reading: ready
            .iter()
            .filter(|book| lookup(book).is_some_and(|row| !finished(book, row)))
            .count() as u32,
        want: 0,
        done: ready
            .iter()
            .filter(|book| lookup(book).is_some_and(|row| finished(book, row)))
            .count() as u32,
        pdf: ready.iter().filter(|book| book.is_pdf()).count() as u32,
        notes: 0,
    };
    let mut sources: Vec<SourceIn> = Vec::new();
    for book in catalog.books() {
        let label = book.source().label().to_string();
        let ready_book = book.is_cloud() || book.open_command().is_some();
        if let Some(row) = sources.iter_mut().find(|row| row.label == label) {
            if ready_book {
                row.count += 1;
            }
        } else {
            sources.push(SourceIn {
                label,
                count: u32::from(ready_book),
            });
        }
    }
    sources.sort_by(|left, right| {
        source_rank(&left.label)
            .cmp(&source_rank(&right.label))
            .then_with(|| left.label.cmp(&right.label))
    });
    paths.clear();
    let mut shown: Vec<&Book> = catalog
        .books()
        .iter()
        .filter(|book| shown_in(book, &selected, lookup(book)))
        .filter(|book| book_path(book).is_none_or(|path| paths.insert(path)))
        .collect();
    shown.sort_by_cached_key(|book| {
        let opened = lookup(book)
            .map(|row| row.opened_at)
            .unwrap_or_else(|| form_rank(book.title()).unwrap_or(0));
        (
            std::cmp::Reverse(opened),
            book.is_cloud(),
            book.title().to_string(),
        )
    });
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|stamp| stamp.as_millis() as i64)
        .unwrap_or(0);
    let zone = NSTimeZone::localTimeZone();
    let covers = shown
        .iter()
        .map(|book| card_with(book, lookup(book), now, &zone))
        .collect::<Vec<_>>();
    let continue_reading = covers
        .iter()
        .zip(&shown)
        .filter(|(_, book)| matches_selection(book, &SelectId::Reading, lookup(book)))
        .map(|(card, _)| card)
        .cloned()
        .collect();
    let ready_shown = shown
        .iter()
        .filter(|book| book.is_cloud() || book.open_command().is_some())
        .count() as u32;
    LibraryIn {
        jackets: false,
        empty: catalog.books().is_empty(),
        book_count: ready_shown,
        counts,
        sources,
        selected,
        continue_reading,
        covers,
        lists: Vec::new(),
        chat: Vec::new(),
        notice: catalog.notice(),
    }
}

pub(crate) fn searched(mut library: LibraryIn, query: &str) -> LibraryIn {
    let needle = query.trim();
    if needle.is_empty() || library.selected == SelectId::Notes {
        return library;
    }
    let needle = needle.to_lowercase();
    library.covers.retain(|card| title_or_author(card, &needle));
    library
        .continue_reading
        .retain(|card| title_or_author(card, &needle));
    library.book_count = library
        .covers
        .iter()
        .filter(|card| {
            card.open_path.is_some() || matches!(card.unavailable, Some(Unavailable::Cloud(_)))
        })
        .count() as u32;
    library
}

fn title_or_author(card: &CoverCard, needle: &str) -> bool {
    card.title.to_lowercase().contains(needle) || card.author.to_lowercase().contains(needle)
}

fn source_rank(label: &str) -> u8 {
    match label {
        "Apple Books" => 0,
        "calibre" => 1,
        _ => 2,
    }
}

fn shown_in(book: &Book, selected: &SelectId, record: Option<&ReadingRecord>) -> bool {
    if book.is_cloud() || book.open_command().is_some() {
        return matches_selection(book, selected, record);
    }
    matches!(
        selected,
        SelectId::Source(label) if book.source().label() == label
    )
}

fn matches_selection(book: &Book, selected: &SelectId, record: Option<&ReadingRecord>) -> bool {
    match selected {
        SelectId::AllBooks => true,
        SelectId::Pdf => book.is_pdf(),
        SelectId::Reading => record.is_some_and(|row| !finished(book, row)),
        SelectId::Done => record.is_some_and(|row| finished(book, row)),
        SelectId::Source(label) => book.source().label() == label,
        SelectId::Notes => true,
        SelectId::Want | SelectId::AddSource | SelectId::Settings => false,
    }
}

fn finished(book: &Book, record: &ReadingRecord) -> bool {
    record.finished
        || book
            .open_command()
            .is_some_and(|cmd| cmd.kind() == OpenKind::Pdf)
            && record
                .total
                .is_some_and(|total| total > 0 && record.page >= total)
}

fn opened_key(book: &Book, history: &[ReadingRecord]) -> i64 {
    if let Some(row) = record_for(book, history) {
        return row.opened_at;
    }
    form_rank(book.title()).unwrap_or(0)
}

fn form_rank(title: &str) -> Option<i64> {
    if !crate::scopes::form_fixture_enabled() {
        return None;
    }
    const ORDER: [&str; 9] = [
        "Moby-Dick",
        "朝花夕拾",
        "呐喊",
        "Walden",
        "红楼梦",
        "Middlemarch",
        "围城",
        "Meditations",
        "人间词话",
    ];
    ORDER
        .iter()
        .position(|name| *name == title)
        .map(|index| 800 - index as i64)
}

fn record_for<'a>(book: &Book, history: &'a [ReadingRecord]) -> Option<&'a ReadingRecord> {
    let path = book_path(book)?;
    history.iter().find(|row| row.path == path)
}

fn book_path(book: &Book) -> Option<String> {
    Some(book.open_command()?.path().as_path().display().to_string())
}

fn card_with(
    book: &Book,
    record: Option<&ReadingRecord>,
    now: i64,
    zone: &NSTimeZone,
) -> CoverCard {
    let pdf = book.is_pdf();
    let plate_rgb = book.cover().and_then(read_plate_color);
    CoverCard {
        title: book.title().to_string(),
        author: book.author().unwrap_or("").to_string(),
        dimensions: book.cover().and_then(|file| file.dimensions()),
        cover: book.cover().map(|file| file.as_path().to_path_buf()),
        open_path: book_path(book),
        pdf,
        // Prefer stored whole-book progress; fall back to PDF/marked page ratio.
        percent: record.and_then(|row| row.progress).or_else(|| {
            record
                .filter(|row| pdf || row.mark.is_some())
                .and_then(percent)
        }),
        read_count: record
            .map(|row| {
                if row.finished {
                    row.read_count.max(1)
                } else {
                    row.read_count
                }
            })
            .unwrap_or(0),
        page: record.map(|row| row.page),
        position: position_line(record, pdf),
        opened: opened_line_with(record, now, zone),
        plate: plate_rgb.is_some() || book.cover().is_none(),
        plate_rgb,
        unavailable: if book.is_cloud() {
            Some(Unavailable::Cloud(
                book.can_download().then(|| book.id().clone()),
            ))
        } else {
            book.unavailable_label().map(Unavailable::from)
        },
    }
}

fn read_plate_color(cover: &spike_library::CoverFile) -> Option<u32> {
    // Only the generated form library uses private PNG markers.
    // Avoid reading every real cover on each library projection.
    if !crate::scopes::form_fixture_enabled() {
        return None;
    }
    let bytes = std::fs::read(cover.as_path()).ok()?;
    plate_color(&bytes)
}

fn position_line(record: Option<&ReadingRecord>, pdf: bool) -> String {
    let Some(record) = record else {
        return String::new();
    };
    if let Some(mark) = record.mark.as_deref().filter(|text| !text.is_empty()) {
        return mark.to_string();
    }
    match record.total {
        Some(total) if total > 0 && !pdf => format!("本章第 {} / {total} 页", record.page),
        Some(total) if total > 0 => format!("第 {} / {total} 页", record.page),
        _ => format!("第 {} 页", record.page),
    }
}

fn opened_line_with(record: Option<&ReadingRecord>, now: i64, zone: &NSTimeZone) -> String {
    let Some(record) = record else {
        return String::new();
    };
    if let Some(label) = record
        .opened_label
        .as_deref()
        .filter(|text| !text.is_empty())
    {
        return label.to_string();
    }
    if record.opened_at < 1_000_000_000_000 {
        return String::new();
    }
    local_opened_line(record.opened_at, now, zone)
}

fn local_opened_line(opened: i64, now: i64, zone: &NSTimeZone) -> String {
    if opened > now || now <= 0 {
        return String::new();
    }
    // Offsets can differ across a daylight-saving boundary.
    let local_seconds = |ms: i64| {
        let instant = NSDate::dateWithTimeIntervalSince1970(ms as f64 / 1000.0);
        ms.div_euclid(1000) + zone.secondsFromGMTForDate(&instant) as i64
    };
    let local = local_seconds(opened);
    let opened_day = local.div_euclid(86_400);
    let today = local_seconds(now).div_euclid(86_400);
    if opened_day == today {
        let secs = local.rem_euclid(86_400);
        return format!("今天 {:02}:{:02}", secs / 3600, (secs % 3600) / 60);
    }
    if opened_day + 1 == today {
        return "昨天".into();
    }
    if today - opened_day < 7 {
        const DAYS: [&str; 7] = ["周四", "周五", "周六", "周日", "周一", "周二", "周三"];
        return DAYS[opened_day.rem_euclid(7) as usize].into();
    }
    String::new()
}

pub fn stamp_form(catalog: &Catalog) {
    if !crate::scopes::form_fixture_enabled() {
        return;
    }
    let path = crate::settings::path();
    const READS: [(&str, u32, u32, i64, &str, &str); 3] = [
        (
            "Pride and Prejudice",
            37,
            100,
            1_200,
            "第 3 章 · 舞会",
            "今天 17:42",
        ),
        ("三体", 62, 100, 1_100, "第 2 部 · 黑暗森林", "昨天"),
        (
            "The Art of Computer Programming",
            124,
            672,
            1_000,
            "第 124 / 672 页",
            "周一",
        ),
    ];
    for (title, page, total, opened_at, mark, label) in READS {
        let Some(book) = catalog.books().iter().find(|book| book.title() == title) else {
            continue;
        };
        let Some(command) = book.open_command() else {
            continue;
        };
        let book_path = command.path().as_path().display().to_string();
        let _ = crate::settings::record_marked(
            &path,
            &book_path,
            page,
            Some(total),
            opened_at,
            mark,
            label,
        );
    }
    let _ = crate::settings::store_form_chrome(
        &path,
        &[
            crate::settings::StoredList {
                label: "2026 年想读完".into(),
                count: 4,
                color: 0x00E0_773A,
            },
            crate::settings::StoredList {
                label: "鲁迅全集".into(),
                count: 2,
                color: 0x005B_8DEF,
            },
            crate::settings::StoredList {
                label: "英文经典".into(),
                count: 5,
                color: 0x007D_8C6A,
            },
        ],
        &[
            crate::settings::StoredChat {
                kind: "time".into(),
                text: "今天 17:40".into(),
            },
            crate::settings::StoredChat {
                kind: "user".into(),
                text: "把鲁迅的书归到一个书单里".into(),
            },
            crate::settings::StoredChat {
                kind: "assistant".into(),
                text: "好了，新建了书单「鲁迅全集」，放进了《呐喊》《朝花夕拾》两本。以后从 calibre 导入的鲁迅作品也会自动归进去。".into(),
            },
            crate::settings::StoredChat {
                kind: "time".into(),
                text: "18:02".into(),
            },
            crate::settings::StoredChat {
                kind: "user".into(),
                text: "帮我总结一下《傲慢与偏见》第三章".into(),
            },
            crate::settings::StoredChat {
                kind: "assistant".into(),
                text: "第三章是梅里顿的舞会，也是全书矛盾的起点。".into(),
            },
            crate::settings::StoredChat {
                kind: "chips".into(),
                text: "跳到第三章\n存为笔记\n第四章讲什么？".into(),
            },
        ],
    );
}

fn percent(record: &ReadingRecord) -> Option<u8> {
    let total = record.total?;
    if total == 0 || record.page == 0 {
        return None;
    }
    Some(((u64::from(record.page) * 100) / u64::from(total)).min(100) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::record_open;
    use spike_library::{fixture, open, Home, Scope};
    use std::path::PathBuf;

    fn scope(root: PathBuf, support: PathBuf) -> Scope {
        Scope {
            support,
            override_root: Some(root),
            remembered: None,
            home: Home::Closed,
        }
    }

    #[test]
    fn chapter_ends_stay_in_continue_reading_but_finished_pdfs_leave() {
        let apple = std::env::temp_dir().join(format!("spike-shelf-apple-{}", std::process::id()));
        let calibre =
            std::env::temp_dir().join(format!("spike-shelf-calibre-{}", std::process::id()));
        let support =
            std::env::temp_dir().join(format!("spike-shelf-support-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&apple);
        let _ = std::fs::remove_dir_all(&calibre);
        let _ = std::fs::remove_dir_all(&support);
        fixture::write_apple(&apple);
        fixture::write_calibre(&calibre);
        let apple_catalog = open(scope(apple.clone(), support.clone()));
        let calibre_catalog = open(scope(calibre.clone(), support.clone()));
        let union = apple_catalog.admit(spike_library::SourceName::Calibre, calibre_catalog);
        let essay = union
            .books()
            .iter()
            .find(|book| book.title() == "Plain Essay")
            .unwrap();
        let guide = union
            .books()
            .iter()
            .find(|book| book.title() == "Field Guide")
            .unwrap();
        let settings = support.join("settings.json");
        record_open(
            &settings,
            &essay
                .open_command()
                .unwrap()
                .path()
                .as_path()
                .display()
                .to_string(),
            3,
            None,
            10,
        )
        .unwrap();
        record_open(
            &settings,
            &guide
                .open_command()
                .unwrap()
                .path()
                .as_path()
                .display()
                .to_string(),
            1,
            Some(1),
            20,
        )
        .unwrap();
        let history = crate::settings::load_history(&settings);
        let shelf = project(&union, SelectId::AllBooks, &history);
        assert_eq!(shelf.counts.all, 5);
        let cloud = searched(shelf.clone(), "Cloud Copy");
        assert_eq!(cloud.book_count, 1);
        assert!(matches!(
            cloud.covers[0].unavailable,
            Some(Unavailable::Cloud(Some(_)))
        ));
        assert!(cloud.covers[0].open_path.is_none());
        assert_eq!(shelf.counts.pdf, 1);
        assert_eq!(shelf.sources.len(), 2);
        assert_eq!(shelf.sources[0].label, "Apple Books");
        assert_eq!(shelf.sources[0].count, 4);
        assert_eq!(shelf.sources[1].label, "calibre");
        assert_eq!(shelf.continue_reading.len(), 1);
        assert_eq!(shelf.continue_reading[0].title, "Plain Essay");
        assert_eq!(shelf.continue_reading[0].percent, None);
        assert_eq!(shelf.continue_reading[0].page, Some(3));
        let mut chapter_end = history.clone();
        let row = chapter_end.iter_mut().find(|row| row.page == 3).unwrap();
        row.total = Some(3);
        let at_end = project(&union, SelectId::AllBooks, &chapter_end);
        assert_eq!((at_end.counts.done, at_end.counts.reading), (1, 1));
        assert_eq!(at_end.continue_reading.len(), 1);
        assert_eq!(at_end.continue_reading[0].position, "本章第 3 / 3 页");
        assert_eq!(at_end.continue_reading[0].percent, None);
        let pdf = project(&union, SelectId::Pdf, &history);
        assert_eq!(pdf.book_count, pdf.counts.pdf);
        assert_eq!(pdf.covers.len(), 1);
        assert_eq!(pdf.covers[0].title, "Field Guide");
        let reading = project(&union, SelectId::Reading, &history);
        assert_eq!(reading.covers.len(), 1);
        assert_eq!(reading.covers[0].title, "Plain Essay");
        assert_eq!(reading.counts.reading, 1);
        let done = project(&union, SelectId::Done, &history);
        assert_eq!(done.covers.len(), 1);
        assert_eq!(done.covers[0].title, "Field Guide");
        let _ = std::fs::remove_dir_all(&apple);
        let _ = std::fs::remove_dir_all(&calibre);
        let _ = std::fs::remove_dir_all(&support);
    }

    #[test]
    fn a_store_only_apple_source_stays_listed_at_zero() {
        let dir = std::env::temp_dir().join(format!("spike-shelf-store-{}", std::process::id()));
        let support =
            std::env::temp_dir().join(format!("spike-shelf-store-support-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&support);
        fixture::write_store_only(&dir);
        let catalog = open(scope(dir.clone(), support.clone()));
        let shelf = project(&catalog, SelectId::Source("Apple Books".to_string()), &[]);
        assert_eq!(shelf.sources.len(), 1);
        assert_eq!(shelf.sources[0].label, "Apple Books");
        assert_eq!(shelf.sources[0].count, 0);
        assert_eq!(shelf.book_count, 0);
        assert_eq!(shelf.covers.len(), 1);
        assert_eq!(shelf.covers[0].title, "Store Sample");
        assert_eq!(
            shelf.covers[0].unavailable,
            Some(Unavailable::from("Store"))
        );
        assert!(shelf.covers[0].open_path.is_none());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&support);
    }

    #[test]
    fn continue_reading_uses_the_local_calendar_at_midnight() {
        let east = NSTimeZone::timeZoneForSecondsFromGMT(8 * 3600);
        let west = NSTimeZone::timeZoneForSecondsFromGMT(-8 * 3600);
        let midnight = 1_797_004_800_000;
        let now = midnight + 60_000;
        assert_eq!(local_opened_line(midnight, now, &east), "今天 00:00");
        assert_eq!(local_opened_line(midnight - 60_000, now, &east), "昨天");
        assert_eq!(
            local_opened_line(midnight - 60_000, now, &west),
            "今天 07:59"
        );
        assert!(local_opened_line(now + 1, now, &east).is_empty());
    }

    #[test]
    fn a_title_or_author_query_filters_the_shelf_and_clears() {
        let root = std::env::temp_dir().join(format!("spike-shelf-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let libs = fixture::write_form(&root);
        let support = root.join("support");
        let apple = open(scope(libs.apple.clone(), support.clone()));
        let calibre = open(scope(libs.calibre.clone(), support.clone()));
        let catalog = apple.admit(spike_library::SourceName::Calibre, calibre);
        let zhao = catalog
            .books()
            .iter()
            .find(|book| book.title() == "朝花夕拾")
            .unwrap();
        let zhao_path = zhao
            .open_command()
            .unwrap()
            .path()
            .as_path()
            .display()
            .to_string();
        let settings = support.join("settings.json");
        record_open(&settings, &zhao_path, 4, Some(10), 50).unwrap();
        let history = crate::settings::load_history(&settings);
        let all = project(&catalog, SelectId::AllBooks, &history);
        let open_of = |shelf: &LibraryIn, title: &str| {
            shelf
                .covers
                .iter()
                .find(|card| card.title == title)
                .unwrap()
                .open_path
                .clone()
        };
        assert_eq!(crate::form::SEARCH_PLACEHOLDER, "搜索书名、作者");
        assert!(all.covers.len() > 4);
        assert_eq!(searched(all.clone(), "   "), all);

        let pride = searched(all.clone(), "pRiDe");
        assert_eq!(pride.covers.len(), 1);
        assert_eq!(pride.covers[0].title, "Pride and Prejudice");
        assert_eq!(
            pride.covers[0].open_path.as_deref(),
            open_of(&all, "Pride and Prejudice").as_deref()
        );
        assert_eq!(pride.book_count, 1);
        assert_eq!(pride.counts, all.counts);
        assert!(pride.continue_reading.is_empty());

        let austen = searched(all.clone(), "AUSTEN");
        assert_eq!(austen.covers.len(), 1);
        assert_eq!(austen.covers[0].title, "Pride and Prejudice");

        let lu = searched(all.clone(), "鲁迅");
        assert_eq!(lu.covers.len(), 2);
        assert!(lu.covers.iter().any(|card| card.title == "朝花夕拾"));
        assert!(lu.covers.iter().any(|card| card.title == "呐喊"));
        assert_eq!(lu.book_count, 2);
        assert_eq!(lu.continue_reading.len(), 1);
        assert_eq!(lu.continue_reading[0].title, "朝花夕拾");
        assert_eq!(
            lu.continue_reading[0].open_path.as_deref(),
            Some(zhao_path.as_str())
        );
        assert_eq!(
            open_of(&lu, "朝花夕拾").as_deref(),
            Some(zhao_path.as_str())
        );

        let ci = searched(all.clone(), "慈欣");
        assert_eq!(ci.covers.len(), 1);
        assert_eq!(ci.covers[0].title, "三体");
        assert_eq!(ci.covers[0].author, "刘慈欣");

        let cao = searched(all.clone(), "曹雪芹");
        assert!(cao.covers.iter().any(|card| card.title == "红楼梦"));
        assert!(cao.continue_reading.is_empty());
        assert_eq!(
            open_of(&cao, "红楼梦").as_deref(),
            open_of(&all, "红楼梦").as_deref()
        );

        let spaced = searched(all.clone(), "  朝花  ");
        assert_eq!(spaced.covers.len(), 1);
        assert_eq!(spaced.covers[0].title, "朝花夕拾");

        let miss = searched(all.clone(), "没有这本书");
        assert!(miss.covers.is_empty());
        assert!(miss.continue_reading.is_empty());
        assert_eq!(miss.book_count, 0);
        assert!(!miss.empty);
        assert_eq!(miss.sources, all.sources);
        assert_eq!(miss.counts, all.counts);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn nudge_shelf_advances_and_clamps_programmatic_scroll() {
        crate::form::restore_shelf_scroll(0.0);
        assert_eq!(crate::form::shelf_scroll(), 0.0);
        crate::form::nudge_shelf(220.0);
        assert!((crate::form::shelf_scroll() - 220.0).abs() < 0.01);
        crate::form::nudge_shelf(-500.0);
        assert_eq!(crate::form::shelf_scroll(), 0.0);
    }
}
