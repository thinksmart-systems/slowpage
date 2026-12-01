//! Writes a user_version 28 library. The catalog statements live in
//! `calibre_schema` and are ours. Folder names use the same ASCII readings
//! Calibre's default Unihan table produces.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::functions::{Aggregate, Context, FunctionFlags};
use rusqlite::{params, Connection, OptionalExtension};

use crate::calibre_schema::{self, CATALOG_OBJECTS, USER_VERSION};

const PLACEHOLDER_EPUB: &[u8] = b"PK\x03\x04fixture";

#[derive(Debug)]
pub(crate) enum WriteError {
    AlreadyExists,
    WrongVersion,
    MissingBook(i64),
    DestinationExists,
    BadFormat,
    Io(std::io::Error),
    Sql(rusqlite::Error),
}

impl From<std::io::Error> for WriteError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<rusqlite::Error> for WriteError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sql(value)
    }
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyExists => write!(f, "metadata.db already exists"),
            Self::WrongVersion => {
                write!(
                    f,
                    "metadata.db is not a fixture library this writer can open"
                )
            }
            Self::MissingBook(id) => write!(f, "book {id} is not in the library"),
            Self::DestinationExists => write!(f, "the book folder already exists"),
            Self::BadFormat => write!(f, "format must be ASCII letters and digits"),
            Self::Io(err) => write!(f, "{err}"),
            Self::Sql(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for WriteError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Sql(err) => Some(err),
            Self::AlreadyExists
            | Self::WrongVersion
            | Self::MissingBook(_)
            | Self::DestinationExists
            | Self::BadFormat => None,
        }
    }
}

#[derive(Debug)]
pub(crate) struct BookFile {
    pub format: String,
    pub bytes: Vec<u8>,
}

pub(crate) struct BookDraft {
    pub title: String,
    pub authors: Vec<String>,
    /// Copied into the book folder when set. When unset, a placeholder EPUB is
    /// written only for a library this process just created.
    pub file: Option<BookFile>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct StoredBook {
    pub id: i64,
    pub title: String,
    pub title_sort: String,
    pub authors: Vec<String>,
    pub author_sort: String,
    pub uuid: String,
    pub relative_path: String,
}

pub(crate) struct LibraryWriter {
    root: PathBuf,
    conn: Connection,
    created_here: bool,
}

impl LibraryWriter {
    pub fn create(root: &Path) -> Result<Self, WriteError> {
        fs::create_dir_all(root)?;
        let db_path = root.join("metadata.db");
        if db_path.exists() {
            return Err(WriteError::AlreadyExists);
        }
        let conn = Connection::open(&db_path)?;
        register_sql_functions(&conn)?;
        conn.execute_batch(&calibre_schema::schema_sql())?;
        Ok(Self {
            root: root.to_path_buf(),
            conn,
            created_here: true,
        })
    }

    pub fn open(root: &Path) -> Result<Self, WriteError> {
        let db_path = root.join("metadata.db");
        if !db_path.is_file() {
            return Err(WriteError::WrongVersion);
        }
        {
            let conn =
                Connection::open_with_flags(&db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
            if version != USER_VERSION || !catalog_present(&conn)? {
                return Err(WriteError::WrongVersion);
            }
        }
        let conn = Connection::open(&db_path)?;
        register_sql_functions(&conn)?;
        Ok(Self {
            root: root.to_path_buf(),
            conn,
            created_here: false,
        })
    }

    pub fn add(&mut self, draft: &BookDraft) -> Result<StoredBook, WriteError> {
        let first = first_author_name(&draft.authors);
        let author_sort = authors_sort(&draft.authors);
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO books (title) VALUES (?1)",
            params![draft.title],
        )?;
        let id = tx.last_insert_rowid();
        let relative_path = book_relative_path(&first, &draft.title, id);
        let book_dir = self.root.join(path_buf_from_db(&relative_path));
        if book_dir.exists() {
            return Err(WriteError::DestinationExists);
        }
        tx.execute(
            "UPDATE books SET path = ?1, author_sort = ?2 WHERE id = ?3",
            params![relative_path, author_sort, id],
        )?;
        let author_ids = link_authors(&tx, &draft.authors)?;
        for author_id in author_ids {
            tx.execute(
                "INSERT INTO books_authors_link (book, author) VALUES (?1, ?2)",
                params![id, author_id],
            )?;
        }
        let stem = format_stem(&draft.title, &first);
        let format_file = format_to_write(draft, self.created_here)?;
        if let Some((label, _ext, bytes)) = &format_file {
            tx.execute(
                "INSERT INTO data (book, format, name, uncompressed_size) VALUES (?1, ?2, ?3, ?4)",
                params![id, label, stem, bytes.len() as i64],
            )?;
        }
        tx.execute(
            "INSERT OR IGNORE INTO metadata_dirtied (book) VALUES (?1)",
            params![id],
        )?;
        let stored = load_stored(&tx, id)?;
        if let Err(err) = write_book_files(&book_dir, &stem, format_file.as_ref(), &stored) {
            let _ = fs::remove_dir_all(&book_dir);
            return Err(err);
        }
        if let Err(err) = tx.commit() {
            let _ = fs::remove_dir_all(&book_dir);
            return Err(err.into());
        }
        Ok(stored)
    }

    pub fn edit(&mut self, id: i64, draft: &BookDraft) -> Result<StoredBook, WriteError> {
        let existing = match load_stored(&self.conn, id) {
            Ok(book) => book,
            Err(_) => return Err(WriteError::MissingBook(id)),
        };
        let first = first_author_name(&draft.authors);
        let author_sort = authors_sort(&draft.authors);
        let new_path = book_relative_path(&first, &draft.title, id);
        let new_stem = format_stem(&draft.title, &first);
        let old_dir = self.root.join(path_buf_from_db(&existing.relative_path));
        let new_dir = self.root.join(path_buf_from_db(&new_path));
        if new_path != existing.relative_path && new_dir.exists() {
            return Err(WriteError::DestinationExists);
        }

        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE books SET title = ?1, author_sort = ?2 WHERE id = ?3",
            params![draft.title, author_sort, id],
        )?;
        tx.execute(
            "DELETE FROM books_authors_link WHERE book = ?1",
            params![id],
        )?;
        let author_ids = link_authors(&tx, &draft.authors)?;
        for author_id in author_ids {
            tx.execute(
                "INSERT INTO books_authors_link (book, author) VALUES (?1, ?2)",
                params![id, author_id],
            )?;
        }
        tx.execute(
            "INSERT OR IGNORE INTO metadata_dirtied (book) VALUES (?1)",
            params![id],
        )?;
        let mut format_stmt = tx.prepare("SELECT format, name FROM data WHERE book = ?1")?;
        let formats: Vec<(String, String)> = format_stmt
            .query_map(params![id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(format_stmt);
        if !formats.is_empty() {
            tx.execute(
                "UPDATE data SET name = ?1 WHERE book = ?2",
                params![new_stem, id],
            )?;
        }
        tx.execute(
            "UPDATE books SET path = ?1 WHERE id = ?2",
            params![new_path, id],
        )?;
        tx.execute(
            "DELETE FROM authors WHERE id NOT IN (SELECT author FROM books_authors_link)",
            [],
        )?;
        let stored = load_stored(&tx, id)?;
        let old_opf = fs::read(old_dir.join("metadata.opf")).ok();
        if let Err(err) = place_edited_files(
            &old_dir,
            &new_dir,
            new_path != existing.relative_path,
            &formats,
            &new_stem,
            &stored,
        ) {
            restore_edit(&old_dir, &new_dir, &formats, &new_stem, old_opf.as_deref());
            return Err(err);
        }
        if let Err(err) = tx.commit() {
            restore_edit(&old_dir, &new_dir, &formats, &new_stem, old_opf.as_deref());
            return Err(err.into());
        }
        if new_path != existing.relative_path {
            remove_empty_dir(old_dir.parent(), &self.root);
        }
        Ok(stored)
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }
}

fn load_stored(conn: &Connection, id: i64) -> Result<StoredBook, WriteError> {
    let (title, title_sort, author_sort, relative_path, uuid): (
        String,
        String,
        String,
        String,
        String,
    ) = conn.query_row(
        "SELECT title, sort, author_sort, path, uuid FROM books WHERE id = ?1",
        params![id],
        |row| {
            Ok((
                row.get(0)?,
                row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                row.get(3)?,
                row.get::<_, Option<String>>(4)?.unwrap_or_default(),
            ))
        },
    )?;
    let mut stmt = conn.prepare(
        "SELECT authors.name FROM authors
         INNER JOIN books_authors_link ON books_authors_link.author = authors.id
         WHERE books_authors_link.book = ?1
         ORDER BY books_authors_link.id",
    )?;
    let authors = stmt
        .query_map(params![id], |row| {
            let stored: String = row.get(0)?;
            Ok(stored.replace('|', ","))
        })?
        .collect::<Result<Vec<String>, _>>()?;
    Ok(StoredBook {
        id,
        title,
        title_sort,
        authors,
        author_sort,
        uuid,
        relative_path,
    })
}

fn catalog_present(conn: &Connection) -> Result<bool, WriteError> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master")?;
    let names: Vec<String> = stmt
        .query_map([], |row| row.get(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(CATALOG_OBJECTS
        .iter()
        .all(|required| names.iter().any(|name| name == required)))
}

fn link_authors(conn: &Connection, authors: &[String]) -> Result<Vec<i64>, WriteError> {
    if authors.is_empty() {
        return Ok(vec![author_id(conn, "Unknown")?]);
    }
    let mut ids = Vec::new();
    for name in authors {
        let id = author_id(conn, name)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

fn author_id(conn: &Connection, name: &str) -> Result<i64, WriteError> {
    let trimmed = name.trim();
    let display = if trimmed.is_empty() {
        "Unknown"
    } else {
        trimmed
    };
    let stored = display.replace(',', "|");
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM authors WHERE name = ?1",
            params![stored],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let sort = author_sort_name(display);
    conn.execute(
        "INSERT INTO authors (name, sort) VALUES (?1, ?2)",
        params![stored, sort],
    )?;
    Ok(conn.last_insert_rowid())
}

fn format_to_write(
    draft: &BookDraft,
    created_here: bool,
) -> Result<Option<(String, String, Vec<u8>)>, WriteError> {
    if let Some(file) = &draft.file {
        let (label, ext) = format_label(&file.format)?;
        return Ok(Some((label, ext, file.bytes.clone())));
    }
    if created_here {
        return Ok(Some((
            "EPUB".to_string(),
            "epub".to_string(),
            PLACEHOLDER_EPUB.to_vec(),
        )));
    }
    Ok(None)
}

fn format_label(format: &str) -> Result<(String, String), WriteError> {
    let label = format.trim().to_ascii_uppercase();
    if label.is_empty() || !label.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        return Err(WriteError::BadFormat);
    }
    Ok((label.clone(), label.to_ascii_lowercase()))
}

fn register_sql_functions(conn: &Connection) -> Result<(), WriteError> {
    conn.create_scalar_function(
        "title_sort",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let title: String = ctx.get(0)?;
            Ok(title_sort_impl(&title))
        },
    )?;
    conn.create_scalar_function("uuid4", 0, FunctionFlags::SQLITE_UTF8, |_| {
        Ok(uuid::Uuid::new_v4().hyphenated().to_string())
    })?;
    conn.create_scalar_function(
        "books_list_filter",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |_| Ok(1_i64),
    )?;
    for (name, args, kind) in [
        ("concat", 1, ConcatKind::Plain),
        ("sortconcat", 2, ConcatKind::Sorted),
        ("sortconcat_bar", 2, ConcatKind::Bar),
        ("sortconcat_amper", 2, ConcatKind::Amper),
        ("identifiers_concat", 2, ConcatKind::Identifiers),
    ] {
        conn.create_aggregate_function(
            name,
            args,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            ConcatFn { kind },
        )?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum ConcatKind {
    Plain,
    Sorted,
    Bar,
    Amper,
    Identifiers,
}

struct ConcatFn {
    kind: ConcatKind,
}

impl Aggregate<Vec<(i64, String)>, Option<String>> for ConcatFn {
    fn init(&self, _: &mut Context<'_>) -> rusqlite::Result<Vec<(i64, String)>> {
        Ok(Vec::new())
    }

    fn step(&self, ctx: &mut Context<'_>, acc: &mut Vec<(i64, String)>) -> rusqlite::Result<()> {
        let item = match self.kind {
            ConcatKind::Plain => (0, ctx.get::<String>(0)?),
            ConcatKind::Identifiers => (
                0,
                format!("{}:{}", ctx.get::<String>(0)?, ctx.get::<String>(1)?),
            ),
            ConcatKind::Sorted | ConcatKind::Bar | ConcatKind::Amper => {
                (ctx.get::<i64>(0)?, ctx.get::<String>(1)?)
            }
        };
        acc.push(item);
        Ok(())
    }

    fn finalize(
        &self,
        _: &mut Context<'_>,
        acc: Option<Vec<(i64, String)>>,
    ) -> rusqlite::Result<Option<String>> {
        let Some(mut items) = acc.filter(|items| !items.is_empty()) else {
            return Ok(None);
        };
        if matches!(
            self.kind,
            ConcatKind::Sorted | ConcatKind::Bar | ConcatKind::Amper
        ) {
            items.sort_by_key(|item| item.0);
        }
        let sep = match self.kind {
            ConcatKind::Bar => "|",
            ConcatKind::Amper => "&",
            ConcatKind::Plain | ConcatKind::Sorted | ConcatKind::Identifiers => ",",
        };
        Ok(Some(
            items
                .into_iter()
                .map(|(_, value)| value)
                .collect::<Vec<_>>()
                .join(sep),
        ))
    }
}

pub(crate) fn title_sort_impl(title: &str) -> String {
    let mut title = strip_wrapping_quotes(title.trim());
    let articles = ["A ", "The ", "An "];
    let lower = title.to_ascii_lowercase();
    for article in articles {
        if lower.starts_with(&article.to_ascii_lowercase()) {
            let rest = strip_wrapping_quotes(title[article.len()..].trim_start());
            title = format!("{rest}, {}", title[..article.len()].trim_end());
            break;
        }
    }
    title.trim().to_string()
}

fn strip_wrapping_quotes(value: &str) -> String {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let closers: &[char] = match first {
        '"' => &['"'],
        '\'' => &['\''],
        '“' | '”' | '„' => &['“', '”'],
        '‘' | '’' | '‚' => &['‘', '’'],
        '«' | '»' => &['«', '»'],
        '《' => &['》'],
        '〈' => &['〉'],
        '「' => &['」'],
        '『' => &['』'],
        '‹' => &['›'],
        '›' => &['‹'],
        _ => return value.to_string(),
    };
    let rest: String = chars.collect();
    let mut end = rest.chars();
    if end.next_back().is_some_and(|last| closers.contains(&last)) {
        rest.chars().take(rest.chars().count() - 1).collect()
    } else {
        rest
    }
}

pub(crate) fn author_sort_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let without_brackets = strip_bracketed(trimmed);
    let scanned = without_brackets.trim();
    if scanned.contains(',') || scanned.split_whitespace().count() < 2 {
        return trimmed.to_string();
    }
    let tokens: Vec<&str> = scanned.split_whitespace().collect();
    if tokens
        .iter()
        .any(|token| AUTHOR_COPYWORDS.contains(&token.to_ascii_lowercase().as_str()))
    {
        return trimmed.to_string();
    }
    let mut first = 0;
    while first < tokens.len() && is_author_word(tokens[first], AUTHOR_PREFIXES) {
        first += 1;
    }
    if first == tokens.len() {
        return trimmed.to_string();
    }
    let mut last = tokens.len() - 1;
    while last >= first && is_author_word(tokens[last], AUTHOR_SUFFIXES) {
        if last == 0 {
            break;
        }
        last -= 1;
    }
    if last < first {
        return trimmed.to_string();
    }
    let mut parts = Vec::new();
    parts.push(tokens[last].to_string());
    parts.extend(tokens[first..last].iter().map(|token| (*token).to_string()));
    let suffix = tokens[last + 1..].join(" ");
    let name_tokens = parts.len();
    if !suffix.is_empty() {
        parts.push(suffix);
    }
    if name_tokens > 1 {
        parts[0].push(',');
    }
    parts.join(" ")
}

fn authors_sort(authors: &[String]) -> String {
    let names: Vec<String> = if authors.iter().any(|name| !name.trim().is_empty()) {
        authors
            .iter()
            .filter(|name| !name.trim().is_empty())
            .map(|name| author_sort_name(name))
            .collect()
    } else {
        vec![author_sort_name("Unknown")]
    };
    names.join(" & ")
}

fn strip_bracketed(input: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for ch in input.chars() {
        match ch {
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

fn is_author_word(token: &str, words: &[&str]) -> bool {
    let lower = token.to_ascii_lowercase();
    words.contains(&lower.as_str())
}

const AUTHOR_PREFIXES: &[&str] = &[
    "mr", "mr.", "mrs", "mrs.", "ms", "ms.", "dr", "dr.", "prof", "prof.",
];
const AUTHOR_SUFFIXES: &[&str] = &[
    "jr", "jr.", "sr", "sr.", "inc", "inc.", "ph.d", "ph.d.", "phd", "phd.", "md", "md.", "m.d",
    "m.d.", "i", "i.", "ii", "ii.", "iii", "iii.", "iv", "iv.", "junior", "junior.", "senior",
    "senior.",
];
const AUTHOR_COPYWORDS: &[&str] = &[
    "agency",
    "corporation",
    "company",
    "co.",
    "council",
    "committee",
    "inc.",
    "institute",
    "national",
    "society",
    "club",
    "team",
    "software",
    "games",
    "entertainment",
    "media",
    "studios",
];

/// ASCII folder and file component. Unidecode, then the filename character
/// rules: `朝花夕拾` is `Zhao Hua Xi Shi`.
pub(crate) fn ascii_library_name(input: &str) -> String {
    sanitize_file_name(&unidecode::unidecode(input).replace('?', "_"))
}

fn sanitize_file_name(name: &str) -> String {
    let mut one = String::new();
    for ch in name.chars() {
        if ch.is_whitespace() {
            one.push(' ');
        } else if (ch as u32) < 32
            || matches!(
                ch,
                '\\' | '|' | '?' | '*' | '<' | '"' | ':' | '>' | '+' | '/'
            )
        {
            one.push('_');
        } else {
            one.push(ch);
        }
    }
    let one = one.trim().to_string();
    let (base, ext) = split_filename_ext(&one);
    let mut base = if base.chars().all(|ch| ch == '.') && !base.is_empty() {
        "_".to_string()
    } else {
        base.replace("..", "_")
    };
    if base.is_empty() && !ext.is_empty() {
        base = "_".to_string();
    }
    let mut one = base + &ext;
    if one.ends_with(['.', ' ']) {
        one.pop();
        one.push('_');
    }
    if one.starts_with('.') {
        one.replace_range(..1, "_");
    }
    if one.is_empty() {
        "Unknown".to_string()
    } else {
        one
    }
}

fn split_filename_ext(name: &str) -> (String, String) {
    match name.rfind('.') {
        Some(pos) if pos > 0 => (name[..pos].to_string(), name[pos..].to_string()),
        _ => (name.to_string(), String::new()),
    }
}

fn first_author_name(authors: &[String]) -> String {
    authors
        .first()
        .filter(|name| !name.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| "Unknown".to_string())
}

fn book_relative_path(first_author: &str, title: &str, id: i64) -> String {
    let id_part = format!(" ({id})");
    let room = path_limit() - id_part.len() / 2 - 2;
    let mut author = truncate_component(&ascii_library_name(first_author), room, 255);
    author = author.trim_end_matches([' ', '.']).to_string();
    if author.is_empty() {
        author = "Unknown".to_string();
    }
    if windows_reserved(&author) {
        author.push('w');
    }
    let mut title = truncate_component(
        &ascii_library_name(title.trim_start()),
        room,
        255usize.saturating_sub(id_part.len()),
    );
    title = title.trim_end().to_string();
    if title.is_empty() {
        title = "Unknown".to_string();
    }
    format!("{author}/{title}{id_part}")
}

fn format_stem(title: &str, first_author: &str) -> String {
    let ext_room = 14;
    let room = if cfg!(windows) {
        path_limit() - ext_room / 2 - 2
    } else {
        (path_limit() - ext_room - 2) / 2
    };
    let byte_room = (255usize.saturating_sub(ext_room + 3)) / 2;
    let mut title = truncate_component(&ascii_library_name(title.trim_start()), room, byte_room);
    title = title.trim_end().to_string();
    if title.is_empty() {
        title = "Unknown".to_string();
    }
    let author = truncate_component(&ascii_library_name(first_author), room, byte_room);
    let mut name = format!("{title} - {author}");
    while name.ends_with('.') {
        name.pop();
    }
    if name.is_empty() {
        "Unknown".to_string()
    } else {
        name
    }
}

fn path_limit() -> usize {
    if cfg!(windows) {
        40
    } else {
        100
    }
}

fn truncate_component(value: &str, chars: usize, bytes: usize) -> String {
    let mut count = chars;
    for (index, ch) in value.char_indices() {
        if count == 0 {
            return value[..index].to_string();
        }
        count -= 1;
        if index + ch.len_utf8() > bytes {
            return value[..index].to_string();
        }
    }
    value.to_string()
}

fn windows_reserved(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

fn remove_empty_dir(dir: Option<&Path>, root: &Path) {
    let Some(dir) = dir else {
        return;
    };
    if dir == root {
        return;
    }
    let empty = fs::read_dir(dir)
        .ok()
        .is_some_and(|mut entries| entries.next().is_none());
    if empty {
        let _ = fs::remove_dir(dir);
    }
}

fn path_buf_from_db(path: &str) -> PathBuf {
    PathBuf::from(path.replace('/', std::path::MAIN_SEPARATOR_STR))
}

fn xml_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

fn write_metadata_opf(dir: &Path, book: &StoredBook) -> Result<(), WriteError> {
    let mut creators = String::new();
    for author in &book.authors {
        let author_sort = author_sort_name(author);
        creators.push_str(&format!(
            "    <dc:creator opf:file-as=\"{}\" opf:role=\"aut\">{}</dc:creator>\n",
            xml_escape(&author_sort),
            xml_escape(author),
        ));
    }
    if book.authors.is_empty() {
        creators.push_str(
            "    <dc:creator opf:file-as=\"Unknown\" opf:role=\"aut\">Unknown</dc:creator>\n",
        );
    }
    let body = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package version="2.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="uuid_id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:identifier opf:scheme="calibre" id="calibre_id">{id}</dc:identifier>
    <dc:identifier opf:scheme="uuid" id="uuid_id">{uuid}</dc:identifier>
    <dc:title>{title}</dc:title>
{creators}    <meta name="calibre:title_sort" content="{title_sort}"/>
  </metadata>
</package>
"#,
        id = book.id,
        uuid = xml_escape(&book.uuid),
        title = xml_escape(&book.title),
        title_sort = xml_escape(&book.title_sort),
    );
    let dest = dir.join("metadata.opf");
    let tmp = dir.join("metadata.opf.part");
    if let Err(err) = fs::write(&tmp, body) {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    if let Err(err) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

fn write_book_files(
    dir: &Path,
    stem: &str,
    format_file: Option<&(String, String, Vec<u8>)>,
    book: &StoredBook,
) -> Result<(), WriteError> {
    fs::create_dir_all(dir)?;
    if let Some((_, ext, bytes)) = format_file {
        fs::write(dir.join(format!("{stem}.{ext}")), bytes)?;
    }
    write_metadata_opf(dir, book)
}

fn place_edited_files(
    old_dir: &Path,
    new_dir: &Path,
    path_changed: bool,
    formats: &[(String, String)],
    new_stem: &str,
    book: &StoredBook,
) -> Result<(), WriteError> {
    if path_changed {
        if let Some(parent) = new_dir.parent() {
            fs::create_dir_all(parent)?;
        }
        if old_dir.is_dir() {
            fs::rename(old_dir, new_dir)?;
        } else {
            fs::create_dir_all(new_dir)?;
        }
    }
    let book_dir = if path_changed { new_dir } else { old_dir };
    for (format, old_name) in formats {
        if old_name == new_stem {
            continue;
        }
        let ext = format.to_ascii_lowercase();
        let old_file = book_dir.join(format!("{old_name}.{ext}"));
        let new_file = book_dir.join(format!("{new_stem}.{ext}"));
        if old_file.is_file() {
            fs::rename(&old_file, &new_file)?;
        }
    }
    write_metadata_opf(book_dir, book)
}

fn restore_edit(
    old_dir: &Path,
    new_dir: &Path,
    formats: &[(String, String)],
    new_stem: &str,
    old_opf: Option<&[u8]>,
) {
    let book_dir = if new_dir.is_dir() && new_dir != old_dir {
        new_dir
    } else {
        old_dir
    };
    for (format, old_name) in formats {
        if old_name == new_stem {
            continue;
        }
        let ext = format.to_ascii_lowercase();
        let renamed = book_dir.join(format!("{new_stem}.{ext}"));
        let original = book_dir.join(format!("{old_name}.{ext}"));
        if renamed.is_file() && !original.is_file() {
            let _ = fs::rename(&renamed, &original);
        }
    }
    if new_dir.is_dir() && new_dir != old_dir && !old_dir.exists() {
        let _ = fs::rename(new_dir, old_dir);
    }
    if let Some(bytes) = old_opf {
        if old_dir.is_dir() {
            let _ = fs::write(old_dir.join("metadata.opf"), bytes);
        }
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn title_sort_moves_english_articles() {
        assert_eq!(
            title_sort_impl("The Lord of the Rings"),
            "Lord of the Rings, The"
        );
        assert_eq!(title_sort_impl("An Example"), "Example, An");
        assert_eq!(title_sort_impl("A Day"), "Day, A");
        assert_eq!(title_sort_impl("三体"), "三体");
    }

    #[test]
    fn ascii_library_names_match_the_unihan_readings() {
        assert_eq!(ascii_library_name("朝花夕拾"), "Zhao Hua Xi Shi");
        assert_eq!(ascii_library_name("三体"), "San Ti");
        assert_eq!(ascii_library_name("刘慈欣"), "Liu Ci Xin");
        assert_eq!(ascii_library_name("鲁迅"), "Lu Xun");
        assert_eq!(ascii_library_name("Pelé"), "Pele");
        assert_eq!(ascii_library_name("Москва"), "Moskva");
    }
}
