//! Layout and frame JSON serialization for verify sessions and hit-testing.

use super::*;

pub(super) fn write_layout(placed: &Placement, library: &LibraryIn, list: bool) {
    if !crate::verify_session::ipc_enabled() {
        return;
    }
    let CardBox::Placed { rect, .. } = placed.card;
    let card = serde_json::json!([rect.x, rect.y, rect.w, rect.h]);
    let sidebar = placed.sidebar.map(|rect| rect.w).unwrap_or(0.0);
    let chat = placed.chat.map(|rect| rect.w).unwrap_or(0.0);
    let body = serde_json::json!({ "sidebar_w": sidebar, "chat_w": chat, "card": card, "gray": placed.gray });
    let path = crate::verify_session::ipc_path("shell-layout.json");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, body.to_string());
    write_frames(placed, library, list);
}

pub(super) fn text_width(label: &str, size: f32) -> f32 {
    label
        .chars()
        .map(|ch| if ch.is_ascii() { size * 0.56 } else { size })
        .sum()
}

fn layout_node(
    id: &str,
    kind: &str,
    frame: [f32; 4],
    intrinsic: [f32; 2],
    container: [f32; 4],
    ellipsis: bool,
    label: &str,
    scroll_child: bool,
) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "kind": kind,
        "frame": frame,
        "intrinsic": intrinsic,
        "container": container,
        "ellipsis": ellipsis,
        "label": label,
        "scroll_child": scroll_child,
    })
}

pub(super) fn layout_nodes(placed: &Placement, library: &LibraryIn) -> Vec<serde_json::Value> {
    let CardBox::Placed { rect, .. } = placed.card else {
        return Vec::new();
    };
    let window_w = if let Some(chat) = placed.chat {
        (chat.x + chat.w) as f32
    } else {
        (rect.x + rect.w) as f32
    };
    let window_h = (rect.y + rect.h) as f32;
    let window = [0.0_f32, 0.0, window_w, window_h];
    let content_w = crate::tokens::card_content_width(rect.w as f32);
    let origin_x = rect.x as f32 + crate::tokens::shelf_pad(rect.w as f32);
    let content = [origin_x, rect.y as f32, content_w, rect.h as f32];
    let mut nodes = vec![layout_node(
        "card",
        "container",
        [rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32],
        [rect.w as f32, rect.h as f32],
        window,
        false,
        "",
        false,
    )];
    let chrome = crate::tokens::chrome_row(placed.chrome);
    if let Some(chat) = placed.chat {
        nodes.push(layout_node(
            "chat",
            "container",
            [chat.x as f32, chat.y as f32, chat.w as f32, chat.h as f32],
            [chat.w as f32, chat.h as f32],
            window,
            false,
            "",
            false,
        ));
        push_chat_boxes(&mut nodes, chat, library);
    }
    let grid = gallery::grid_for_view(content_w, library.jackets);
    let row_w = spike_library::row_width(grid);
    let header_y = rect.y as f32 + chrome.toolbar_h;
    let y = header_y + crate::tokens::shelf_heading_pad(rect.h as f32) + crate::tokens::TITLE_ROW_H;
    let scroll_top = y;
    let scroll_bottom = rect.y as f32 + rect.h as f32;
    if scroll_bottom > scroll_top && !library.covers.is_empty() {
        note_shelf_hit([origin_x, scroll_top, content_w, scroll_bottom - scroll_top]);
    } else {
        note_shelf_hit([0.0; 4]);
    }
    let (grid_covers, _) = painted_covers(rect, placed.chrome, library);
    let row_h = grid.cover_h + grid.caption_h;
    let row_top = grid_covers.first().map(|cover| cover.y as f32).unwrap_or(y);
    nodes.push(layout_node(
        "shelf.row",
        "container",
        [origin_x, row_top, row_w, row_h],
        [row_w, row_h],
        content,
        false,
        "",
        false,
    ));
    for index in 0..grid.columns.min(library.covers.len() as u32) {
        let painted = grid_covers[index as usize];
        let x = painted.x as f32;
        let y = painted.y as f32;
        let frame = [x, y, painted.w as f32, painted.h as f32];
        let card = library.covers.get(index as usize);
        let title = card.map(|item| item.title.as_str()).unwrap_or("");
        let mut cover = layout_node(
            &format!("cover.{index}"),
            "cover",
            frame,
            [grid.cover_w, grid.cover_h],
            content,
            false,
            title,
            false,
        );
        if card.is_some_and(coverless) {
            let color = card
                .map(painted_plate_color)
                .unwrap_or_else(|| fallback_color(title));
            cover["plate"] = serde_json::json!(true);
            cover["plate_rgb"] = serde_json::json!(format!("{:06X}", color & 0x00FF_FFFF));
            nodes.push(cover);
            let (title_size, author_size) = plate_type_size(grid.cover_h);
            let title_h = plate_line_box(title_size);
            let author_h = plate_line_box(author_size);
            let text_w = (grid.cover_w - crate::tokens::COVER_LABEL_PX * 2.0).max(0.0);
            let block = title_h + crate::tokens::SHELF_META_GAP + author_h;
            let text_x = x + crate::tokens::COVER_LABEL_PX;
            let text_y = y + (grid.cover_h - block) / 2.0;
            let author = card.map(|item| item.author.as_str()).unwrap_or("");
            nodes.push(layout_node(
                &format!("cover.{index}.type.title"),
                "text",
                [text_x, text_y, text_w, title_h],
                [text_width(title, title_size), title_h],
                frame,
                true,
                title,
                false,
            ));
            nodes.push(layout_node(
                &format!("cover.{index}.type.author"),
                "text",
                [
                    text_x,
                    text_y + title_h + crate::tokens::SHELF_META_GAP,
                    text_w,
                    author_h,
                ],
                [text_width(author, author_size), author_h],
                frame,
                true,
                author,
                false,
            ));
        } else {
            nodes.push(cover);
        }
        if library.jackets {
            continue;
        }
        nodes.push(layout_node(
            &format!("cover.{index}.title"),
            "text",
            [x, y + grid.cover_h, grid.cover_w, grid.caption_h],
            [
                text_width(title, crate::tokens::SHELF_TITLE_SIZE),
                crate::tokens::SHELF_TITLE_SIZE,
            ],
            [x, y + grid.cover_h, grid.cover_w, grid.caption_h],
            true,
            title,
            true,
        ));
    }
    push_chrome_boxes(
        &mut nodes,
        placed,
        rect,
        content,
        origin_x,
        content_w,
        header_y,
        library.book_count,
    );
    nodes
}

fn push_chat_boxes(nodes: &mut Vec<serde_json::Value>, chat: Rect, library: &LibraryIn) {
    let chat_box = [chat.x as f32, chat.y as f32, chat.w as f32, chat.h as f32];
    let head_h = crate::tokens::CHAT_HEAD_H;
    let head = [chat.x as f32, chat.y as f32, chat.w as f32, head_h];
    nodes.push(layout_node(
        "chat.head",
        "container",
        head,
        [chat.w as f32, head_h],
        chat_box,
        false,
        "",
        false,
    ));
    let avatar = crate::tokens::AVATAR;
    let row_top = chat.y as f32;
    nodes.push(layout_node(
        "chat.avatar",
        "chrome",
        [
            chat.x as f32 + crate::tokens::CHAT_PAD_X,
            row_top + crate::tokens::chrome_top(avatar),
            avatar,
            avatar,
        ],
        [avatar, avatar],
        head,
        false,
        "slowpage",
        false,
    ));
    let name_line = crate::tokens::ALAN_SIZE * 1.2;
    let name_y = row_top + crate::tokens::chrome_top(name_line);
    let name_x = chat.x as f32 + crate::tokens::CHAT_PAD_X + avatar + crate::tokens::CHAT_HEAD_GAP;
    nodes.push(layout_node(
        "chat.name",
        "text",
        [
            name_x,
            name_y,
            text_width("Alan", crate::tokens::ALAN_SIZE),
            name_line,
        ],
        [text_width("Alan", crate::tokens::ALAN_SIZE), name_line],
        head,
        true,
        "Alan",
        false,
    ));
    let sub_line = crate::tokens::SUB_SIZE * 1.2;
    nodes.push(layout_node(
        "chat.sub",
        "text",
        [
            name_x + text_width("Alan", crate::tokens::ALAN_SIZE) + crate::tokens::NAME_GAP,
            name_y + name_line - sub_line,
            text_width("阅读对话", crate::tokens::SUB_SIZE),
            sub_line,
        ],
        [text_width("阅读对话", crate::tokens::SUB_SIZE), sub_line],
        head,
        true,
        "阅读对话",
        false,
    ));
    let button = crate::tokens::TOGGLE_SIZE;
    let cluster = button * 2.0 + crate::tokens::TOOL_CLUSTER_GAP;
    let cluster_x = chat.x as f32 + chat.w as f32 - crate::tokens::CHAT_PAD_X - cluster;
    let button_y = row_top + crate::tokens::chrome_top(button);
    nodes.push(layout_node(
        "chat.new",
        "chrome",
        [cluster_x, button_y, button, button],
        [button, button],
        head,
        false,
        "新对话",
        false,
    ));
    nodes.push(layout_node(
        "chat.panel",
        "chrome",
        [
            cluster_x + button + crate::tokens::TOOL_CLUSTER_GAP,
            button_y,
            button,
            button,
        ],
        [button, button],
        head,
        false,
        "对话",
        false,
    ));
    push_composer(nodes, chat, library);
}

pub(super) fn scope_chip_width(title: &str) -> f32 {
    crate::tokens::SCOPE_PX * 2.0
        + crate::tokens::SOURCE_GLYPH
        + crate::tokens::SCOPE_GAP
        + text_width(title, crate::tokens::SUB_SIZE)
}

pub(super) fn chip_limit(chat_w: f32) -> f32 {
    let inner = chat_w - crate::tokens::COMPOSER_INSET * 2.0 - crate::tokens::COMPOSER_PAD * 2.0;
    (inner
        - crate::tokens::ATTACH_ICON
        - crate::tokens::COMPOSER_ROW_GAP
        - crate::tokens::COMPOSER_CONTROL
        - crate::tokens::COMPOSER_ROW_GAP)
        .max(0.0)
}

fn push_composer(nodes: &mut Vec<serde_json::Value>, chat: Rect, library: &LibraryIn) {
    let inset = crate::tokens::COMPOSER_INSET;
    let pad = crate::tokens::COMPOSER_PAD;
    let control = crate::tokens::COMPOSER_CONTROL;
    let line = crate::tokens::BODY_SIZE * 1.2;
    let composer_h = pad + line + crate::tokens::COMPOSER_ROW_MT + control + pad;
    let composer_w = (chat.w as f32 - inset * 2.0).max(0.0);
    let composer_x = chat.x as f32 + inset;
    let composer_y = chat.y as f32 + chat.h as f32 - inset - composer_h;
    let composer = [composer_x, composer_y, composer_w, composer_h];
    let chat_box = [chat.x as f32, chat.y as f32, chat.w as f32, chat.h as f32];
    nodes.push(layout_node(
        "composer",
        "container",
        composer,
        [composer_w, composer_h],
        chat_box,
        false,
        "问 Alan…",
        false,
    ));
    let placeholder = "问 Alan…";
    nodes.push(layout_node(
        "composer.placeholder",
        "text",
        [
            composer_x + pad,
            composer_y + pad,
            text_width(placeholder, crate::tokens::BODY_SIZE),
            line,
        ],
        [text_width(placeholder, crate::tokens::BODY_SIZE), line],
        composer,
        true,
        placeholder,
        false,
    ));
    let row_y = composer_y + pad + line + crate::tokens::COMPOSER_ROW_MT;
    nodes.push(layout_node(
        "composer.attach",
        "chrome",
        [composer_x + pad, row_y, crate::tokens::ATTACH_ICON, control],
        [crate::tokens::ATTACH_ICON, control],
        composer,
        false,
        "附件",
        false,
    ));
    let book = library
        .continue_reading
        .first()
        .map(|card| card.title.as_str())
        .unwrap_or("");
    let send_x = composer_x + composer_w - pad - control;
    if !book.is_empty() {
        let natural = scope_chip_width(book);
        let width = natural.min(chip_limit(chat.w as f32));
        nodes.push(layout_node(
            "composer.chip",
            "button",
            [
                composer_x + pad + crate::tokens::ATTACH_ICON + crate::tokens::COMPOSER_ROW_GAP,
                row_y,
                width,
                control,
            ],
            [natural, control],
            composer,
            natural > width,
            book,
            false,
        ));
    }
    nodes.push(layout_node(
        "composer.send",
        "chrome",
        [send_x, row_y, control, control],
        [control, control],
        composer,
        false,
        "发送",
        false,
    ));
}

fn push_chrome_boxes(
    nodes: &mut Vec<serde_json::Value>,
    placed: &Placement,
    rect: Rect,
    content: [f32; 4],
    origin_x: f32,
    content_w: f32,
    header_y: f32,
    book_count: u32,
) {
    let card = [rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32];
    let chrome = crate::tokens::chrome_row(placed.chrome);
    let toolbar_h = chrome.toolbar_h;
    let toolbar = [rect.x as f32, rect.y as f32, rect.w as f32, toolbar_h];
    nodes.push(layout_node(
        "toolbar",
        "container",
        toolbar,
        [rect.w as f32, toolbar_h],
        card,
        false,
        "",
        false,
    ));
    let sort_w = gallery::OPEN_W;
    let view_w = crate::tokens::SEG_PAD * 2.0 + crate::tokens::SEG_BTN_W * gallery::MODE_COUNT;
    let view_h = crate::tokens::SEG_BTN_H + crate::tokens::SEG_PAD * 2.0;
    let view_x = rect.x as f32 + rect.w as f32 - library::VIEW_TRAILING - view_w;
    nodes.push(layout_node(
        "toolbar.actions",
        "chrome",
        [
            (rect.x + rect.w) as f32 - library::TRAILING - library::ACTION_W,
            rect.y as f32 + (toolbar_h - library::ACTION_H) / 2.,
            library::ACTION_W,
            library::ACTION_H,
        ],
        [library::ACTION_W, library::ACTION_H],
        toolbar,
        false,
        "更多",
        false,
    ));
    nodes.push(layout_node(
        "toolbar.view",
        "chrome",
        [
            view_x,
            rect.y as f32 + (toolbar_h - view_h) / 2.0,
            view_w,
            view_h,
        ],
        [view_w, view_h],
        toolbar,
        false,
        "网格",
        false,
    ));
    let header = [
        origin_x,
        header_y + crate::tokens::shelf_heading_pad(rect.h as f32),
        content_w,
        crate::tokens::TITLE_ROW_H,
    ];
    nodes.push(layout_node(
        "shelf.header",
        "container",
        header,
        [content_w, crate::tokens::TITLE_ROW_H],
        content,
        false,
        "",
        false,
    ));
    let selected = placed
        .rows
        .iter()
        .find(|row| row.selected)
        .map(|row| row.id.clone())
        .unwrap_or(SelectId::AllBooks);
    let title = if selected == SelectId::AllBooks {
        "书库".to_owned()
    } else {
        selected_title(&selected)
    };
    let title_h = library::title_size(rect.w as f32);
    let count = format!("{book_count:02}");
    let count_h = 15.;
    nodes.push(layout_node(
        "shelf.sort",
        "control",
        [
            origin_x + content_w - sort_w,
            header[1] + title_h * 0.875 - crate::tokens::TOOL_H / 2.,
            sort_w,
            crate::tokens::TOOL_H,
        ],
        [sort_w, crate::tokens::TOOL_H],
        header,
        false,
        "最近阅读",
        false,
    ));
    let count_w = text_width(&count, count_h);
    let title_w =
        text_width(&title, title_h).min((content_w - count_w - crate::tokens::TITLE_GAP).max(0.0));
    let title_y = header[1] + title_h * 0.125;
    nodes.push(layout_node(
        "shelf.header.title",
        "text",
        [origin_x, title_y, title_w, title_h],
        [text_width(&title, title_h), title_h],
        header,
        true,
        &title,
        false,
    ));
    nodes.push(layout_node(
        "shelf.header.count",
        "text",
        [
            origin_x + title_w + crate::tokens::TITLE_GAP,
            title_y,
            count_w,
            count_h,
        ],
        [count_w, count_h],
        header,
        false,
        &count,
        false,
    ));
}

fn traffic_nodes(window_w: f32, window_h: f32) -> Vec<serde_json::Value> {
    let Ok(text) = std::fs::read_to_string(crate::verify_session::ipc_path("chrome.json")) else {
        return Vec::new();
    };
    let Ok(body) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let height = body
        .get("window_h")
        .and_then(serde_json::Value::as_f64)
        .map(|value| value as f32)
        .unwrap_or(window_h);
    let chrome_w = body
        .get("window_w")
        .and_then(serde_json::Value::as_f64)
        .map(|value| value as f32)
        .unwrap_or(window_w);
    if (chrome_w - window_w).abs() > 1.0 || (height - window_h).abs() > 1.0 {
        return Vec::new();
    }
    // Hidden buttons are not on screen. Their frames may still sit in the
    // title-bar band after a hover, and exporting them would overlap the toggle.
    if body
        .get("lights_visible")
        .and_then(serde_json::Value::as_bool)
        != Some(true)
    {
        return Vec::new();
    }
    let mut nodes = Vec::new();
    for (id, key) in [
        ("traffic.close", "close"),
        ("traffic.miniaturize", "miniaturize"),
        ("traffic.zoom", "zoom"),
    ] {
        let Some(frame) = body.get(key) else {
            continue;
        };
        let Some(node) = light_node(id, frame, window_w, height) else {
            continue;
        };
        nodes.push(node);
    }
    nodes
}

fn light_node(
    id: &str,
    frame: &serde_json::Value,
    window_w: f32,
    window_h: f32,
) -> Option<serde_json::Value> {
    let x = frame.get("x")?.as_f64()? as f32;
    let y_up = frame.get("y")?.as_f64()? as f32;
    let w = frame.get("w")?.as_f64()? as f32;
    let h = frame.get("h")?.as_f64()? as f32;
    if w < 1.0 || h < 1.0 {
        return None;
    }
    let y = window_h - (y_up + h);
    Some(layout_node(
        id,
        "traffic",
        [x, y, w, h],
        [w, h],
        [0.0, 0.0, window_w, window_h],
        false,
        "",
        false,
    ))
}

fn write_frames(placed: &Placement, library: &LibraryIn, list: bool) {
    let CardBox::Placed { rect, .. } = placed.card else {
        return;
    };
    let window_w = if let Some(chat) = placed.chat {
        chat.x + chat.w
    } else {
        rect.x + rect.w
    };
    let window_h = rect.y + rect.h;
    let mut nodes = layout_nodes(placed, library);
    if list {
        nodes.retain(|node| {
            !node["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("cover.") || id == "shelf.row")
        });
        let (x, y) = content_origin(rect, placed.chrome);
        let width = crate::tokens::card_content_width(rect.w as f32);
        for (i, card) in library.covers.iter().enumerate() {
            let frame = [
                x as f32,
                y as f32 + i as f32 * gallery::ROW_H,
                width,
                gallery::ROW_H,
            ];
            nodes.push(layout_node(
                &format!("list.{i}"),
                "book",
                frame,
                [width, gallery::ROW_H],
                frame,
                true,
                &card.title,
                false,
            ));
        }
    }
    nodes.extend(traffic_nodes(window_w as f32, window_h as f32));
    let body = serde_json::json!({
        "window": [window_w, window_h],
        "chrome_center": crate::tokens::chrome_center(),
        "inset": if placed.face==CardFace::Page {INSET} else {0.},
        "sidebar_pad_x": crate::tokens::SIDE_PAD_X,
        "card_pad_x": crate::tokens::shelf_pad(rect.w as f32),
        "chat_pad_x": crate::tokens::CHAT_PAD_X,
        "window_corner": crate::tokens::WINDOW_CORNER,
        "composer_inset": crate::tokens::COMPOSER_INSET,
        "composer_pad": crate::tokens::COMPOSER_PAD,
        "lights": placed.chrome.lights && placed.chrome.bar > 8.0,
        "traffic_bar": placed.chrome.bar,
        "content_top": placed.chrome.top,
        "pid": std::process::id(),
        "nodes": nodes,
    });
    crate::stage::trace_resize("layout-json", window_w, window_h, true);
    let path = crate::verify_session::ipc_path("layout.json");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, body.to_string());
}
