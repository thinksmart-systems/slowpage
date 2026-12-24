use super::*;

fn check_for_updates() {
    // The helper must outlive the reader when the user confirms a restart.
    let helper = std::env::current_exe().ok().and_then(|path| {
        let contents = path.parent()?.parent()?;
        (contents.file_name()? == "Contents").then(|| contents.join("Helpers/SlowpageUpdate"))
    });
    std::thread::spawn(move || {
        if let Some(path) = helper {
            if std::process::Command::new(path)
                .status()
                .is_ok_and(|s| s.success())
            {
                return;
            }
        }
        let _ = std::process::Command::new("/usr/bin/open")
            .arg("https://github.com/thinksmart-systems/slowpage/releases")
            .status();
    });
}

pub(super) fn reading_menu(
    controls: layout::Controls,
    stage: ElementRef,
    current: &str,
    bold: bool,
    needs_folder: bool,
    choose_library: impl Fn() + Clone + 'static,
    on_trim: impl Fn(String) + Clone + 'static,
    on_bold: impl Fn() + Clone + 'static,
    on_open: impl Fn() + Clone + 'static,
    immersive: bool,
    on_immersive: impl Fn() + Clone + 'static,
) -> Vec<MenuItem> {
    let mut menus = Vec::new();
    if os() == Os::MacOs {
        menus.push(MenuItem::submenu(
            "Slowpage",
            [
                MenuItem::role(MenuRole::About),
                MenuItem::new("检查更新…").on_select(check_for_updates),
                MenuItem::separator(),
                MenuItem::role(MenuRole::Hide),
                MenuItem::role(MenuRole::HideOthers),
                MenuItem::separator(),
                MenuItem::role(MenuRole::Quit),
            ],
        ));
    }
    let mut file_items = vec![MenuItem::new("Open…").shortcut("mod+o").on_select(on_open)];
    if needs_folder {
        file_items.push(MenuItem::new("Choose Library Folder").on_select(choose_library));
    }
    menus.push(MenuItem::submenu("File", file_items));
    menus.push(MenuItem::submenu(
        "Edit",
        [
            MenuItem::role(MenuRole::Undo),
            MenuItem::role(MenuRole::Redo),
            MenuItem::separator(),
            MenuItem::role(MenuRole::Cut),
            MenuItem::role(MenuRole::Copy),
            MenuItem::role(MenuRole::Paste),
            MenuItem::role(MenuRole::SelectAll),
        ],
    ));
    menus.push(MenuItem::submenu(
        "Window",
        [
            MenuItem::role(MenuRole::Minimize),
            MenuItem::role(MenuRole::Zoom),
            MenuItem::role(MenuRole::ToggleFullScreen),
            MenuItem::separator(),
            MenuItem::role(MenuRole::Close),
        ],
    ));
    let mut view_items = vec![
        MenuItem::new("Immersive Reading")
            .shortcut(IMMERSIVE_KEY)
            .checked(immersive)
            .on_select(on_immersive),
        MenuItem::separator(),
    ];
    if let Some(selected) = controls.pdf_mode.get() {
        for (mode, label) in layout::pdf::FITS {
            let stage = stage.clone();
            view_items.push(
                MenuItem::new(label)
                    .checked(mode == selected)
                    .on_select(move || controls.choose_pdf(mode, &stage)),
            );
        }
    } else {
        let prefs = controls.prefs.get();
        for (mode, label) in layout::MODES {
            let stage = stage.clone();
            view_items.push(
                MenuItem::new(label)
                    .checked(prefs.mode == mode)
                    .on_select(move || {
                        controls.apply(layout::Preferences { mode, ..prefs }, &stage)
                    }),
            );
        }
        view_items.push(MenuItem::separator());
        for item in reading::TRIMS {
            let id = item.id.to_string();
            let on_trim = on_trim.clone();
            view_items.push(
                MenuItem::new(item.label)
                    .checked(current == item.id)
                    .on_select(move || on_trim(id.clone())),
            );
        }
        view_items.push(MenuItem::separator());
        view_items.push(
            MenuItem::new(bold_word::menu_label())
                .checked(bold)
                .on_select(move || on_bold()),
        );
    }
    let caret_on = controls.reading_caret.get();
    view_items.push(MenuItem::separator());
    view_items.push(
        MenuItem::new("阅读光标")
            .checked(caret_on)
            .on_select(move || {
                let next = !controls.reading_caret.get_untracked();
                controls.reading_caret.set(next);
                stage.command("reading-caret", serde_json::json!(next));
            }),
    );
    menus.push(MenuItem::submenu("View", view_items));
    menus
}
