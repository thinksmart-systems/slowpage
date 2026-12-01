//! Writes a Slowpage fixture library. It is not a Calibre user_version 28 database.

use std::fs;
use std::path::{Path, PathBuf};

use pinyin::ToPinyin;
use rusqlite::{params, Connection, OptionalExtension};
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

const SCHEMA: &str = r"
CREATE TABLE books (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL DEFAULT 'Unknown',
  sort TEXT,
  author_sort TEXT,
  series_index REAL NOT NULL DEFAULT 1.0,
  path TEXT NOT NULL DEFAULT '',
  uuid TEXT,
  has_cover INTEGER NOT NULL DEFAULT 0,
  isbn TEXT,
  timestamp TEXT,
  pubdate TEXT,
  last_modified TEXT
);
CREATE TABLE authors (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  sort TEXT
);
CREATE TABLE books_authors_link (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  author INTEGER NOT NULL
);
CREATE TABLE data (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  format TEXT NOT NULL,
  uncompressed_size INTEGER NOT NULL DEFAULT 0,
  name TEXT NOT NULL
);
CREATE TABLE metadata_dirtied (
  book INTEGER PRIMARY KEY
);
CREATE TRIGGER books_insert_trg
AFTER INSERT ON books
FOR EACH ROW
WHEN NEW.sort IS NULL OR NEW.sort = '' OR NEW.uuid IS NULL OR NEW.uuid = ''
BEGIN
  UPDATE books
     SET sort = CASE
                  WHEN NEW.sort IS NULL OR NEW.sort = '' THEN title_sort(NEW.title)
                  ELSE NEW.sort
                END,
         uuid = CASE
                  WHEN NEW.uuid IS NULL OR NEW.uuid = '' THEN uuid4()
                  ELSE NEW.uuid
                END
   WHERE id = NEW.id;
END;
CREATE TRIGGER books_update_trg
AFTER UPDATE OF title ON books
FOR EACH ROW
WHEN OLD.title <> NEW.title
BEGIN
  UPDATE books SET sort = title_sort(NEW.title) WHERE id = NEW.id;
  INSERT OR IGNORE INTO metadata_dirtied (book) VALUES (NEW.id);
END;
";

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
        conn.execute_batch(SCHEMA)?;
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
            if version == 28 || !fixture_catalog(&conn)? {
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
        let author_sort = author_sort_name(&first);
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
        let author_sort = author_sort_name(&first);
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
        .query_map(params![id], |row| row.get(0))?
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

const FIXTURE_OBJECTS: &[&str] = &[
    "authors",
    "books",
    "books_authors_link",
    "books_insert_trg",
    "books_update_trg",
    "data",
    "metadata_dirtied",
];

fn fixture_catalog(conn: &Connection) -> Result<bool, WriteError> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master")?;
    let names: Vec<String> = stmt
        .query_map([], |row| row.get(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(FIXTURE_OBJECTS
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
    let name = if trimmed.is_empty() {
        "Unknown"
    } else {
        trimmed
    };
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM authors WHERE name = ?1",
            params![name],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let sort = author_sort_name(name);
    conn.execute(
        "INSERT INTO authors (name, sort) VALUES (?1, ?2)",
        params![name, sort],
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
        rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let title: String = ctx.get(0)?;
            Ok(title_sort_impl(&title))
        },
    )?;
    conn.create_scalar_function(
        "uuid4",
        0,
        rusqlite::functions::FunctionFlags::empty(),
        |_| Ok(uuid::Uuid::new_v4().hyphenated().to_string()),
    )?;
    Ok(())
}

pub(crate) fn title_sort_impl(title: &str) -> String {
    let trimmed = title.trim();
    let mut parts = trimmed.splitn(2, ' ');
    let first = match parts.next() {
        Some(value) => value,
        None => return trimmed.to_string(),
    };
    let rest = match parts.next() {
        Some(value) => value.trim(),
        None => return trimmed.to_string(),
    };
    if rest.is_empty() {
        return trimmed.to_string();
    }
    if first.eq_ignore_ascii_case("the")
        || first.eq_ignore_ascii_case("a")
        || first.eq_ignore_ascii_case("an")
    {
        format!("{rest}, {first}")
    } else {
        trimmed.to_string()
    }
}

pub(crate) fn author_sort_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return "Unknown".to_string();
    }
    if let Some(pos) = trimmed.rfind(' ') {
        let (left, right) = trimmed.split_at(pos);
        let left = left.trim();
        let right = right.trim();
        if !left.is_empty() && !right.is_empty() {
            return format!("{right}, {left}");
        }
    }
    trimmed.to_string()
}

/// ASCII for this writer's folders and files. pinyin 0.11's first reading, then NFKD.
/// Not Calibre's filename spelling.
pub(crate) fn ascii_library_name(input: &str) -> String {
    let mut raw = String::new();
    for ch in input.chars() {
        if let Some(py) = ch.to_pinyin() {
            let plain = py.plain();
            let mut chars = plain.chars();
            if let Some(first) = chars.next() {
                let mut syllable = first.to_uppercase().collect::<String>();
                syllable.extend(chars);
                raw.push_str(&syllable);
                raw.push(' ');
            }
        } else {
            for nfkd in ch.nfkd() {
                if !is_combining_mark(nfkd) {
                    raw.push(nfkd);
                }
            }
        }
    }
    finish_ascii_name(&raw)
}

fn finish_ascii_name(raw: &str) -> String {
    let collapsed = collapse_whitespace(raw);
    let trimmed = trim_dots_spaces(&collapsed);
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if !ch.is_ascii() {
            continue;
        }
        if ch.is_ascii_control()
            || matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let truncated: String = out.chars().take(40).collect();
    let trimmed = trim_dots_spaces(&truncated);
    if trimmed.is_empty() {
        "Unknown".to_string()
    } else {
        trimmed
    }
}

fn collapse_whitespace(input: &str) -> String {
    let mut out = String::new();
    let mut pending_space = false;
    for ch in input.chars() {
        if ch.is_whitespace() {
            pending_space = true;
        } else {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            out.push(ch);
        }
    }
    out
}

fn trim_dots_spaces(input: &str) -> String {
    input
        .trim_matches(|ch: char| ch.is_whitespace() || ch == '.')
        .to_string()
}

fn first_author_name(authors: &[String]) -> String {
    authors
        .first()
        .filter(|name| !name.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| "Unknown".to_string())
}

fn book_relative_path(first_author: &str, title: &str, id: i64) -> String {
    format!(
        "{}/{} ({id})",
        ascii_library_name(first_author),
        ascii_library_name(title),
    )
}

fn format_stem(title: &str, first_author: &str) -> String {
    format!(
        "{} - {}",
        ascii_library_name(title),
        ascii_library_name(first_author),
    )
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
    fn ascii_library_names_stay_ascii() {
        // pinyin 0.11's first reading plus NFKD. Not Calibre's filename spelling.
        assert_eq!(ascii_library_name("Pelé"), "Pele");
        assert_eq!(ascii_library_name("三体"), "San Ti");
        assert_eq!(ascii_library_name("Москва"), "Unknown");
    }
}
