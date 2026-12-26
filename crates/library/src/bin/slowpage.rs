//! Thin headless JSON CLI (`slowpage`) for library, TOC, and annotation workflows.

#![deny(clippy::unwrap_used)]

use std::io::{BufReader, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::Serialize;
use serde_json::{json, Value};
use spike_library::margin::{NewNote, Notes};
use spike_library::slowpage_fs::socket::serve_stdio;
use spike_library::slowpage_fs::{
    populate_blocks, BookEntry, EpubBlockProvider, SearchScope, SlowpageApListener, SlowpageFs,
    DEFAULT_AP_SOCKET_NAME,
};
use spike_library::{Home, Notice, Scope};

const MAX_NOTE_BODY_BYTES: usize = 65_536;

#[derive(Debug)]
struct CliError {
    code: &'static str,
    message: String,
    remediation: Option<&'static str>,
}

impl CliError {
    fn new(
        code: &'static str,
        message: impl Into<String>,
        remediation: Option<&'static str>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            remediation,
        }
    }
}

#[derive(Serialize)]
struct TocRow {
    index: usize,
    title: String,
    depth: usize,
    href: String,
    fragment: String,
    offset: Option<u32>,
}

struct GlobalOpts {
    pretty: bool,
    support_dir: PathBuf,
    support_explicit: bool,
    library_dir: Option<PathBuf>,
}

fn env_nonempty(key: &str) -> Option<PathBuf> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn default_support_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    #[cfg(target_os = "macos")]
    {
        PathBuf::from(home).join("Library/Application Support/app.slowpage.reader")
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(xdg) = env_nonempty("XDG_DATA_HOME") {
            xdg.join("slowpage")
        } else {
            PathBuf::from(home).join(".local/share/slowpage")
        }
    }
}

fn usage_text() -> &'static str {
    "Usage: slowpage [--pretty] [--support-dir <dir>] [--library <dir>] <command>

Commands:
  library list
  library show <book_id>
  book toc <book_id>
  notes list <book_id>
  notes add <book_id> --body <text> [--page <n>] [--author <name>] [--passage <text>] [--spine <href>]
  fs-serve [--stdio | --socket <path>]

Environment:
  SLOWPAGE_SUPPORT_DIR       Support directory override
  ALAN_FILESERVER_DATA_DIR   Alan fileserver data directory fallback
  SUPERREADER_SUPPORT_DIR    Legacy support directory fallback
  SLOWPAGE_LIBRARY_DIR       Optional library root (Calibre, Apple Books, or folder of EPUB/PDFs)"
}

fn emit_json(value: &Value, pretty: bool) {
    let rendered = if pretty {
        serde_json::to_string_pretty(value)
    } else {
        serde_json::to_string(value)
    };
    if let Ok(line) = rendered {
        println!("{line}");
    }
}

fn emit_error(err: &CliError, pretty: bool) {
    let mut obj = serde_json::Map::new();
    obj.insert("ok".to_string(), json!(false));
    obj.insert("error_code".to_string(), json!(err.code));
    obj.insert("error".to_string(), json!(err.message));
    if let Some(rem) = err.remediation {
        obj.insert("remediation".to_string(), json!(rem));
    }
    emit_json(&Value::Object(obj), pretty);
}

fn parse_globals(raw: &[String]) -> Result<(GlobalOpts, Vec<String>), CliError> {
    let mut pretty = std::io::stdout().is_terminal();
    let mut cli_support: Option<PathBuf> = None;
    let mut cli_library: Option<PathBuf> = None;
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--pretty" => {
                pretty = true;
                i += 1;
            }
            "--compact" => {
                pretty = false;
                i += 1;
            }
            "--support-dir" => {
                let Some(val) = raw.get(i + 1) else {
                    return Err(CliError::new(
                        "INVALID_ARGUMENT",
                        "--support-dir requires a directory path",
                        Some("Pass --support-dir <path>."),
                    ));
                };
                cli_support = Some(PathBuf::from(val));
                i += 2;
            }
            "--library" => {
                let Some(val) = raw.get(i + 1) else {
                    return Err(CliError::new(
                        "INVALID_ARGUMENT",
                        "--library requires a directory path",
                        Some("Pass --library <path>."),
                    ));
                };
                cli_library = Some(PathBuf::from(val));
                i += 2;
            }
            _ => break,
        }
    }
    let rest = raw[i..].to_vec();
    let env_support = env_nonempty("SLOWPAGE_SUPPORT_DIR")
        .or_else(|| env_nonempty("ALAN_FILESERVER_DATA_DIR"))
        .or_else(|| env_nonempty("SUPERREADER_SUPPORT_DIR"));
    let support_explicit = cli_support.is_some() || env_support.is_some();
    let support_dir = cli_support
        .or(env_support)
        .unwrap_or_else(default_support_dir);
    let library_dir = cli_library.or_else(|| env_nonempty("SLOWPAGE_LIBRARY_DIR"));
    Ok((
        GlobalOpts {
            pretty,
            support_dir,
            support_explicit,
            library_dir,
        },
        rest,
    ))
}

fn settings_library_folder(support_dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(support_dir.join("settings.json")).ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    let folder = json
        .get("libraryFolder")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let path = PathBuf::from(folder);
    path.is_dir().then_some(path)
}

fn load_books_with_scratch(
    opts: &GlobalOpts,
    scratch_support: Option<&Path>,
) -> Result<Vec<BookEntry>, CliError> {
    if let Some(ref dir) = opts.library_dir {
        if !dir.is_dir() {
            return Err(CliError::new(
                "INVALID_ARGUMENT",
                format!("library directory does not exist: {}", dir.display()),
                Some("Pass an existing directory to --library / SLOWPAGE_LIBRARY_DIR."),
            ));
        }
    }
    let override_root = opts
        .library_dir
        .clone()
        .or_else(|| {
            let local = opts.support_dir.join("library");
            local.is_dir().then_some(local)
        })
        .or_else(|| settings_library_folder(&opts.support_dir))
        .map(|root| std::fs::canonicalize(&root).unwrap_or(root));
    let home = if opts.support_explicit || override_root.is_some() {
        Home::Closed
    } else {
        std::env::var("HOME")
            .ok()
            .filter(|h| !h.is_empty())
            .map(|h| Home::Open(PathBuf::from(h)))
            .unwrap_or(Home::Closed)
    };
    let catalog = spike_library::open(Scope {
        support: scratch_support
            .map(Path::to_path_buf)
            .unwrap_or_else(|| opts.support_dir.clone()),
        override_root,
        remembered: None,
        home,
    });
    if let Some(notice) = catalog.notice() {
        match notice {
            Notice::Empty | Notice::NoLibrary => {}
            Notice::PermissionDenied => {
                return Err(CliError::new(
                    "STORAGE_ERROR",
                    "library access denied",
                    Some("Grant read access to the library or pass --library <dir>."),
                ));
            }
            Notice::CopyFailed => {
                return Err(CliError::new(
                    "STORAGE_ERROR",
                    "failed to snapshot library database into support directory",
                    Some("Check write permissions on SLOWPAGE_SUPPORT_DIR."),
                ));
            }
            Notice::Unreadable => {
                return Err(CliError::new(
                    "STORAGE_ERROR",
                    "library database could not be read",
                    Some("Verify the library metadata.db / SQLite catalog is intact."),
                ));
            }
            Notice::NotALibrary => {
                return Err(CliError::new(
                    "INVALID_ARGUMENT",
                    "configured library directory is not a readable library",
                    Some("Pass a Calibre, Apple Books, or EPUB/PDF directory to --library."),
                ));
            }
        }
    }
    Ok(BookEntry::from_catalog(&catalog))
}

fn load_books(opts: &GlobalOpts) -> Result<Vec<BookEntry>, CliError> {
    load_books_with_scratch(opts, None)
}

fn grant_env_forces_read_only(support_dir: &Path, raw_json: Option<&str>) -> bool {
    let Some(raw) = raw_json.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let Ok(entries) = serde_json::from_str::<Vec<Value>>(raw) else {
        return false;
    };
    let target = std::fs::canonicalize(support_dir).unwrap_or_else(|_| support_dir.to_path_buf());
    let mut best: Option<(usize, bool)> = None;
    for entry in entries {
        let Some(path_str) = entry.get("path").and_then(Value::as_str) else {
            continue;
        };
        let Some(access) = entry.get("access").and_then(Value::as_str) else {
            continue;
        };
        let grant_path =
            std::fs::canonicalize(path_str).unwrap_or_else(|_| PathBuf::from(path_str));
        if target.starts_with(&grant_path) {
            let depth = grant_path.components().count();
            let is_ro =
                access.eq_ignore_ascii_case("ro") || access.eq_ignore_ascii_case("read_only");
            if best.is_none_or(|(best_depth, _)| depth >= best_depth) {
                best = Some((depth, is_ro));
            }
        }
    }
    best.is_some_and(|(_, is_ro)| is_ro)
}

fn load_books_for_fs_serve(opts: &GlobalOpts, read_only: bool) -> Vec<BookEntry> {
    if !read_only {
        if let Ok(books) = load_books(opts) {
            return books;
        }
    }
    // Use an ephemeral scratch directory under `$TMPDIR` so Calibre/Apple Books
    // snapshots never attempt writes into a read-only support dir.
    let scratch = std::env::temp_dir().join(format!(
        "slowpage-cli-catalog-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    let created = std::fs::create_dir_all(&scratch).is_ok();
    let books = if created {
        load_books_with_scratch(opts, Some(&scratch)).unwrap_or_default()
    } else {
        Vec::new()
    };
    if created {
        let _ = std::fs::remove_dir_all(&scratch);
    }
    books
}

fn find_book<'a>(books: &'a [BookEntry], book_id: &str) -> Result<&'a BookEntry, CliError> {
    books
        .iter()
        .find(|b| b.id == book_id || b.notes_key == book_id)
        .ok_or_else(|| {
            CliError::new(
                "BOOK_NOT_FOUND",
                format!("book not found in library: {book_id}"),
                Some("Run 'slowpage library list' to inspect available book IDs."),
            )
        })
}

fn notes_db(opts: &GlobalOpts) -> PathBuf {
    opts.support_dir.join("annotations.sqlite")
}

fn run_command(opts: &GlobalOpts, args: &[String]) -> Result<Value, CliError> {
    let slices: Vec<&str> = args.iter().map(String::as_str).collect();
    match slices.as_slice() {
        ["library", "list"] => {
            let books = load_books(opts)?;
            Ok(json!({
                "ok": true,
                "support_dir": opts.support_dir.to_string_lossy(),
                "count": books.len(),
                "books": books,
            }))
        }
        ["library", "show", book_id] => {
            let books = load_books(opts)?;
            let book = find_book(&books, book_id)?;
            let db = notes_db(opts);
            let annotation_count = if db.is_file() {
                Notes::open(&db)
                    .and_then(|s| s.list_book(&book.notes_key))
                    .map(|rows| rows.len())
                    .map_err(|e| CliError::new("STORAGE_ERROR", e, None))?
            } else {
                0
            };
            Ok(json!({
                "ok": true,
                "book": book,
                "annotation_count": annotation_count,
            }))
        }
        ["book", "toc", book_id] => {
            let books = load_books(opts)?;
            let book = find_book(&books, book_id)?;
            let entries: Vec<TocRow> = if book.kind.as_deref() == Some("epub") {
                let path = Path::new(&book.notes_key);
                spike_epub::reading_index(path)
                    .map(|idx| {
                        spike_epub::contents(path, &idx.spine)
                            .into_iter()
                            .enumerate()
                            .map(|(index, sec)| TocRow {
                                index,
                                title: sec.title,
                                depth: sec.depth,
                                href: sec.href,
                                fragment: sec.fragment,
                                offset: sec.offset,
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            Ok(json!({
                "ok": true,
                "book_id": book.id,
                "count": entries.len(),
                "entries": entries,
            }))
        }
        ["notes", "list", book_id] => {
            let books = load_books(opts)?;
            let book = find_book(&books, book_id)?;
            let db = notes_db(opts);
            let stored = if db.is_file() {
                Notes::open(&db)
                    .and_then(|s| s.list_book(&book.notes_key))
                    .map_err(|e| CliError::new("STORAGE_ERROR", e, None))?
            } else {
                Vec::new()
            };
            let rows: Vec<Value> = stored
                .iter()
                .map(|n| {
                    json!({
                        "id": n.id,
                        "page": n.page,
                        "spine": n.spine,
                        "start": n.start,
                        "end": n.end,
                        "passage": n.passage,
                        "body": n.body,
                        "author": n.author,
                        "reply_count": n.replies.len(),
                        "replies": n.replies,
                    })
                })
                .collect();
            Ok(json!({
                "ok": true,
                "book_id": book.id,
                "count": rows.len(),
                "notes": rows,
            }))
        }
        ["notes", "add", book_id, rest @ ..] => run_notes_add(opts, book_id, rest),
        [] => Err(CliError::new(
            "INVALID_ARGUMENT",
            "missing subcommand",
            Some("Run 'slowpage --help' for usage."),
        )),
        _ => Err(CliError::new(
            "UNKNOWN_COMMAND",
            format!("unknown command: {}", slices.join(" ")),
            Some("Run 'slowpage --help' for supported commands."),
        )),
    }
}

fn run_notes_add(opts: &GlobalOpts, book_id: &str, flags: &[&str]) -> Result<Value, CliError> {
    let mut body: Option<String> = None;
    let mut page: u32 = 1;
    let mut author = "@agent".to_string();
    let mut passage = String::new();
    let mut spine = String::new();
    let mut i = 0;
    while i < flags.len() {
        let take_val = |flag: &str, idx: usize| -> Result<&str, CliError> {
            flags.get(idx + 1).copied().ok_or_else(|| {
                CliError::new(
                    "INVALID_ARGUMENT",
                    format!("{flag} requires a value"),
                    Some("Run 'slowpage --help' for usage."),
                )
            })
        };
        match flags[i] {
            "--body" => {
                body = Some(take_val("--body", i)?.to_string());
                i += 2;
            }
            "--page" => {
                let raw = take_val("--page", i)?;
                page = raw.parse::<u32>().ok().filter(|&n| n >= 1).ok_or_else(|| {
                    CliError::new(
                        "INVALID_PAGE",
                        format!("invalid --page value: {raw}"),
                        Some("Pass a positive integer >= 1 for --page."),
                    )
                })?;
                i += 2;
            }
            "--author" => {
                let val = take_val("--author", i)?.trim();
                if val.is_empty() || val.len() > 64 {
                    return Err(CliError::new(
                        "INVALID_ARGUMENT",
                        "--author must be 1..=64 bytes",
                        None,
                    ));
                }
                author = val.to_string();
                i += 2;
            }
            "--passage" => {
                passage = take_val("--passage", i)?.to_string();
                i += 2;
            }
            "--spine" => {
                spine = take_val("--spine", i)?.to_string();
                i += 2;
            }
            other => {
                return Err(CliError::new(
                    "INVALID_ARGUMENT",
                    format!("unknown flag for notes add: {other}"),
                    Some("Supported flags: --body, --page, --author, --passage, --spine."),
                ));
            }
        }
    }
    let body_raw = body.ok_or_else(|| {
        CliError::new(
            "EMPTY_NOTE_BODY",
            "notes add requires --body <text>",
            Some("Pass --body <non-empty text>."),
        )
    })?;
    let trimmed = body_raw.trim();
    if trimmed.is_empty() {
        return Err(CliError::new(
            "EMPTY_NOTE_BODY",
            "note body must not be empty",
            Some("Pass non-empty text to --body."),
        ));
    }
    if trimmed.len() > MAX_NOTE_BODY_BYTES {
        return Err(CliError::new(
            "NOTE_BODY_TOO_LARGE",
            format!("note body exceeds {MAX_NOTE_BODY_BYTES} byte limit"),
            None,
        ));
    }
    let books = load_books(opts)?;
    let book = find_book(&books, book_id)?;
    if !book.ready {
        return Err(CliError::new(
            "INVALID_ARGUMENT",
            format!("book is not locally available/ready for notes: {}", book.id),
            Some("Download or make the book locally available before adding notes."),
        ));
    }
    if let Err(e) = std::fs::create_dir_all(&opts.support_dir) {
        return Err(CliError::new("STORAGE_ERROR", e.to_string(), None));
    }
    let store =
        Notes::open(&notes_db(opts)).map_err(|e| CliError::new("STORAGE_ERROR", e, None))?;
    let note_id = store
        .insert(&NewNote {
            book: book.notes_key.clone(),
            page,
            spine,
            start: 0,
            end: 0,
            passage,
            body: trimmed.to_string(),
            author: author.clone(),
            quads: Vec::new(),
            text_right: 0.0,
        })
        .map_err(|e| CliError::new("STORAGE_ERROR", e, None))?;
    Ok(json!({
        "ok": true,
        "book_id": book.id,
        "note_id": note_id,
        "page": page,
        "author": author,
    }))
}

fn run_fs_serve(opts: &GlobalOpts, flags: &[String]) -> Result<(), CliError> {
    let mut use_stdio = false;
    let mut force_read_only = false;
    let mut socket_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < flags.len() {
        match flags[i].as_str() {
            "--stdio" => {
                use_stdio = true;
                i += 1;
            }
            "--read-only" => {
                force_read_only = true;
                i += 1;
            }
            "--socket" => {
                let Some(val) = flags.get(i + 1) else {
                    return Err(CliError::new(
                        "INVALID_ARGUMENT",
                        "--socket requires a socket path",
                        Some("Pass --socket <path> or --stdio."),
                    ));
                };
                socket_path = Some(PathBuf::from(val));
                i += 2;
            }
            other => {
                return Err(CliError::new(
                    "INVALID_ARGUMENT",
                    format!("unknown flag for fs-serve: {other}"),
                    Some("Supported flags: --stdio, --socket <path>, --read-only."),
                ));
            }
        }
    }
    if use_stdio && socket_path.is_some() {
        return Err(CliError::new(
            "INVALID_ARGUMENT",
            "cannot combine --stdio and --socket",
            Some("Choose either --stdio or --socket <path>."),
        ));
    }
    if !use_stdio && socket_path.is_none() {
        use_stdio = true;
    }

    let grant_ro = grant_env_forces_read_only(
        &opts.support_dir,
        std::env::var("ALAN_FILESERVER_GRANT_DIRS_JSON")
            .ok()
            .as_deref(),
    );
    let read_only = force_read_only || grant_ro;
    let fs = if read_only {
        SlowpageFs::open_read_only_in_support_dir(&opts.support_dir)
    } else {
        SlowpageFs::open_in_support_dir(&opts.support_dir)
    }
    .map_err(|err| CliError::new("STORAGE_ERROR", err, None))?;
    // Best-effort catalog load so offline notes remain readable even if library
    // media is absent or ungranted in a confined sandbox.
    let books = load_books_for_fs_serve(opts, read_only || fs.is_read_only());
    let _ = fs.set_books(books.clone());
    let _ = fs.set_search_scope(SearchScope::AllLibrary);
    let provider = EpubBlockProvider;
    let _ = populate_blocks(&fs, &books, &[&provider]);

    if use_stdio {
        let stdin = std::io::stdin();
        let stdout = std::io::stdout();
        let mut reader = BufReader::new(stdin.lock());
        let mut writer = stdout.lock();
        serve_stdio(&mut reader, &mut writer, fs)
            .map_err(|err| CliError::new("TRANSPORT_ERROR", err.to_string(), None))
    } else {
        let sock = socket_path
            .unwrap_or_else(|| opts.support_dir.join("run").join(DEFAULT_AP_SOCKET_NAME));
        let listener = SlowpageApListener::bind(&sock, fs)
            .map_err(|err| CliError::new("TRANSPORT_ERROR", err.to_string(), None))?;
        let handle = listener
            .spawn()
            .map_err(|err| CliError::new("TRANSPORT_ERROR", err.to_string(), None))?;
        // Block until stdin closes so supervisors (or interactive users) control lifecycle cleanly.
        let mut buf = [0u8; 64];
        let stdin = std::io::stdin();
        let mut lock = stdin.lock();
        loop {
            match std::io::Read::read(&mut lock, &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
        handle.shutdown();
        Ok(())
    }
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if matches!(
        raw.first().map(String::as_str),
        Some("--help" | "-h" | "help")
    ) {
        println!("{}", usage_text());
        return ExitCode::SUCCESS;
    }
    let default_pretty = std::io::stdout().is_terminal();
    let (opts, args) = match parse_globals(&raw) {
        Ok(parsed) => parsed,
        Err(err) => {
            emit_error(&err, default_pretty);
            return ExitCode::FAILURE;
        }
    };
    if args.first().map(String::as_str) == Some("fs-serve") {
        return match run_fs_serve(&opts, &args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("slowpage fs-serve error [{}]: {}", err.code, err.message);
                ExitCode::FAILURE
            }
        };
    }
    match run_command(&opts, &args) {
        Ok(val) => {
            emit_json(&val, opts.pretty);
            ExitCode::SUCCESS
        }
        Err(err) => {
            emit_error(&err, opts.pretty);
            ExitCode::FAILURE
        }
    }
}
