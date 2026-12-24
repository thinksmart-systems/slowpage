#![allow(
    dead_code,
    deprecated,
    irrefutable_let_patterns,
    private_interfaces,
    unreachable_patterns,
    unused_unsafe,
    clippy::borrow_deref_ref,
    clippy::clone_on_copy,
    clippy::cloned_ref_to_slice_refs,
    clippy::derivable_impls,
    clippy::field_reassign_with_default,
    clippy::items_after_test_module,
    clippy::let_unit_value,
    clippy::manual_div_ceil,
    clippy::manual_is_multiple_of,
    clippy::question_mark,
    clippy::redundant_closure,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::unnecessary_cast,
    reason = "existing shell and fixture warnings; keep workspace correctness lints active"
)]

pub mod agent_bridge;
pub mod agent_presence;
mod alan;
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "Core Graphics bitmap adapter")]
mod bitmap;
mod bold_word;
mod books;
mod breaks;
mod card_ease;
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "AppKit window and toolbar adapter")]
mod chrome;
#[cfg(not(target_os = "macos"))]
#[path = "chrome_linux.rs"]
mod chrome;
pub mod control_ipc;
mod cover_move;
mod ease;
mod form;
mod hover_warmup;
mod icons;
mod launch;
mod layout;
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "AppKit material host adapter")]
mod material;
#[cfg(not(target_os = "macos"))]
#[path = "material_linux.rs"]
mod material;
mod menus;
mod onboarding;
mod platform_chrome;
mod platform_sys;
mod reading;
mod scroll_fade;
mod settings;
mod shelf;
mod shelf_pass;
mod sources;
use sources::{stream_import, Imports};
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "AppKit reader view adapter")]
mod stage;
#[cfg(not(target_os = "macos"))]
#[path = "stage_linux.rs"]
mod stage;
mod tokens;
mod typeset_page;
mod verify_session;
mod visit;
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "WebKit view and delegate adapter")]
mod web;
#[cfg(not(target_os = "macos"))]
#[path = "web_linux.rs"]
mod web;

use std::path::{Path, PathBuf};

use nsh_base::text_view::text_view;
use nsh_core::desktop::{MenuRole, WindowAttributes};
use nsh_core::element::desktop::{set_application_menu, MenuItem};
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::platform::Os;
use nsh_core::prelude::*;

/// Control-Command-I. `cmd` stays Command in the menu parser and in the key parser.
const IMMERSIVE_KEY: &str = "ctrl+cmd+i";
use serde_json::json;
use spike_library::{Catalog, Home, Scope, SourceName};

pub use books::in_app_bundle;
pub use chrome::raise_census_display;
use launch::product_shell;
pub use material::prove_material_host;
pub use stage::register;
pub use web::mark_process_start;

mod scopes;
use scopes::{apple_scope, calibre_scope, empty_catalog, env_path_or, root_scope};
// Native readers record history in State::open_at only after the document opens.
// The manual-clock tree has no native stage to acknowledge a validated fixture.
fn record_simulated_open(path: &str, page: u32) {
    if nsh_core::time::manual() && ready_book(path) {
        let file = settings::path();
        let _ = settings::record_open(&file, path, page, None, next_opened_at(&file));
    }
}

pub(crate) fn next_opened_at(path: &Path) -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|stamp| stamp.as_millis() as i64)
        .unwrap_or(0);
    let latest = settings::load_history(path)
        .into_iter()
        .map(|row| row.opened_at)
        .max()
        .unwrap_or(0);
    if now > latest {
        now
    } else {
        latest.saturating_add(1)
    }
}

fn attach_pdf_covers(mut catalog: Catalog) -> Catalog {
    let support = settings::support_dir();
    catalog.resolve_pdf_covers(&support, |path| {
        let bytes = std::fs::read(path).ok()?;
        spike_pdf::first_page_png(&bytes).ok()
    });
    catalog
}

/// Returns `false` while an Agent action is executing so native OS dialogs
/// (`NSOpenPanel` / `NSWorkspace::openURL`) never steal focus or block headless runs.
pub(crate) fn should_open_native_dialog() -> bool {
    !nsh_ui_sdk::is_agent_action_in_progress()
}

fn apply_chosen(owner: Owner, catalog: &Signal<Catalog>, imports: &Imports) {
    if !should_open_native_dialog() {
        tracing::info!("suppressing native folder OpenDialog during agent action");
        return;
    }
    // NSH callbacks run on its engine thread. Let the platform present the panel.
    let catalog = *catalog;
    let imports = imports.clone();
    owner.run(|| {
        spawn(async move {
            let Ok(Some(paths)) = pick_paths(OpenDialog::folders()).await else {
                return;
            };
            if let Some(folder) = paths.into_iter().next() {
                let source = SourceName::Folder(folder.display().to_string());
                stream_import(owner, catalog, imports, root_scope(folder), source);
            }
        });
    });
}

pub fn initial_window_size() -> (i32, i32) {
    if product_shell() {
        chrome::shell_opening_size()
    } else {
        chrome::opening_size()
    }
}

fn shelf_launch() -> bool {
    product_shell()
        && (in_app_bundle()
            || env_path_or("SLOWPAGE_LIBRARY", "SUPERREADER_LIBRARY").is_some()
            || env_path_or("SLOWPAGE_CALIBRE", "SUPERREADER_CALIBRE").is_some()
            || onboarding::preview().is_some())
}

#[native_module("spike-shell")]
fn install(registry: &mut Registry) {
    registry.register::<SpikeApp>();
}

fn set_if_changed<T: PartialEq + 'static>(sig: Signal<T>, next: T) {
    if sig.with_untracked(|cur| *cur != next) {
        sig.set(next);
    }
}

fn set_str_if_changed(sig: Signal<String>, next: &str) {
    if sig.with_untracked(|cur| cur != next) {
        sig.set(next.to_string());
    }
}

fn settings_file_stamp(path: &std::path::Path) -> Option<(std::time::SystemTime, u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len(), meta.ino()))
}

#[component]
pub fn SpikeApp() -> impl IntoElement {
    // The run_app host never shows. This window is the one on screen.
    let (width, height) = initial_window_size();
    nsh_core::element::desktop::window()
        .id("main")
        .title("Slowpage")
        .default_size(size(px(width as f32), px(height as f32)))
        .attributes(main_window_attributes())
        .content(shell_root)
}

fn main_window_attributes() -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.title_bar = Some(tokens::title_bar());
    #[cfg(target_os = "macos")]
    {
        attributes.transparent = Some(true);
    }
    if product_shell() {
        attributes.min_size = Some(Some(crate::tokens::window_min()));
    }
    attributes
}

mod shell_root;
use shell_root::shell_root;

fn deliver(arrival: &Signal<(u64, String)>, path: &Path) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let text = path.display().to_string();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    arrival.set((seq, text));
}

fn listen_for_opens(arrival: Signal<(u64, String)>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    spawn(async move {
        // Cold and warm opens must both establish the reading visit before
        // mounting the document. Otherwise the stage paints behind shelf chrome.
        if let Some(path) = launch::launch_file() {
            deliver(&arrival, path);
        }
        loop {
            for path in next_open_files().await {
                deliver(&arrival, &path);
            }
        }
    });
}

pub(crate) fn ready_book(path: &str) -> bool {
    let Some(book) = books::parse_book(path) else {
        return false;
    };
    if !books::can_open(path) {
        return false;
    }
    if book.kind == books::BookKind::Epub && Path::new(&book.path).is_dir() {
        return true;
    }
    let mut file = match std::fs::File::open(&book.path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    use std::io::Read;
    let mut buf = [0_u8; 4];
    let n = file.read(&mut buf).unwrap_or(0);
    visit::prefix_is_book(book.kind == books::BookKind::Pdf, &buf[..n])
}

fn receive_file(
    visit: &Signal<visit::Visit>,
    form: &Signal<form::Form>,
    notice: &Signal<String>,
    stage: &ElementRef,
    title: &Signal<String>,
    variant: &Signal<String>,
    history: &Signal<Vec<settings::ReadingRecord>>,
    body_on: &Signal<bool>,
    shelf_on: &Signal<bool>,
    path: &str,
) {
    let page = settings::resume_page(&settings::path(), path);
    let open = visit::file_open(ready_book(path), path, page);
    let visit::FileOpen::Read { path, page } = &open else {
        notice.set(visit::OPEN_REFUSAL.to_string());
        return;
    };
    notice.set(String::new());
    shelf_pass::note_shelf(form.get());
    form::show_reading(form);
    shelf_pass::intend_reading(path, None);
    let mut current = visit.get();
    if current.surface == visit::Surface::Library {
        current.scroll = form::shelf_scroll();
    }
    if let Some(name) = Path::new(path).file_stem().and_then(|stem| stem.to_str()) {
        title.set(name.to_string());
    }
    variant.set(String::new());
    record_simulated_open(path, *page);
    commit_visit(visit, visit::apply_file_open(&current, &open));
    match visit::stage_open(&open, stage.node().is_some()) {
        visit::StageOpen::Command => stage.command("open", json!(path)),
        visit::StageOpen::Queue => crate::launch::accept_path(Path::new(path)),
        visit::StageOpen::None => {}
    }
    history.set(settings::load_history(&settings::path()));
    note_shelf_flags(visit, body_on, shelf_on);
}

pub(crate) fn note_shelf_flags(
    visit: &Signal<visit::Visit>,
    body_on: &Signal<bool>,
    shelf_on: &Signal<bool>,
) {
    let reading = visit.get().surface == visit::Surface::Reading;
    let body = shelf_pass::reading_mounted(reading);
    if body_on.get() != body {
        body_on.set(body);
    }
    let layer = shelf_pass::show_shelf_layer();
    if shelf_on.get() != layer {
        shelf_on.set(layer);
    }
}

fn turn_page(
    stage: &ElementRef,
    visit: &Signal<visit::Visit>,
    column: &Signal<spike_library::column::Column>,
    shell: bool,
    forward: bool,
) {
    let delta = visit::page_key_delta(shell, visit.get().surface, forward);
    if delta != 0 {
        column.set(spike_library::column::release_landing(&column.get()));
        stage.command("page", json!({"delta": delta, "intent": "key"}));
    }
}

pub(crate) fn commit_visit(slot: &Signal<visit::Visit>, next: visit::Visit) {
    visit::publish_surface(next.surface);
    slot.set(next);
}

fn apply_leave(
    visit: &Signal<visit::Visit>,
    form: &Signal<form::Form>,
    note: &Signal<spike_library::margin::MarginInk>,
    key: visit::LeaveKey,
    stage: &impl form::StageCommand,
) -> Option<bool> {
    let immersion = if form::book_stays_for_escape(form.get()) {
        visit::Immersion::On
    } else {
        visit::Immersion::Off
    };
    match visit::leave_key(key, visit::Focus::Idle, immersion, visit.get().surface) {
        visit::KeyEffect::LeaveBook => {
            let released = spike_library::margin::release_composition(&note.get());
            if released != note.get() {
                note.set(released);
            }
            let next = visit::leave_to_library(&visit.get());
            form::restore_shelf_scroll(next.scroll);
            shelf_pass::intend_shelf();
            form::show_shelf(form);
            stage.redraw();
            commit_visit(visit, next);
            None
        }
        visit::KeyEffect::StayOnBook => {
            let reading = visit.get().surface == visit::Surface::Reading;
            form::apply_immersive(form, reading, true, stage)
        }
        visit::KeyEffect::None => None,
    }
}

pub(crate) fn cover_title(library: &form::LibraryIn, path: &str) -> Option<String> {
    library
        .continue_reading
        .iter()
        .chain(library.covers.iter())
        .find(|card| card.open_path.as_deref() == Some(path))
        .map(|card| card.title.clone())
}

fn choose_book(arrival: Signal<(u64, String)>) {
    if !should_open_native_dialog() {
        tracing::info!("suppressing native book OpenDialog during agent action");
        return;
    }
    spawn(pick_book(arrival));
}

async fn pick_book(arrival: Signal<(u64, String)>) {
    if !should_open_native_dialog() {
        tracing::info!("suppressing native book OpenDialog during agent action");
        return;
    }
    let dialog = OpenDialog::files().filter(FileFilter::new("Books", ["epub", "pdf"]));
    if let Ok(Some(paths)) = pick_paths(dialog).await {
        if let Some(path) = paths.into_iter().find_map(|path| {
            let text = path.display().to_string();
            books::parse_book(&text).map(|_| text)
        }) {
            deliver(&arrival, Path::new(&path));
        }
    }
}

#[cfg(test)]
mod launch_tests;
