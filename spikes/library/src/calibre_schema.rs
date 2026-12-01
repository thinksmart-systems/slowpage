//! user_version 28 catalog, written here from the objects observed in
//! Calibre `resources/metadata_sqlite.sql` at `f714ec93` and the writer in
//! dalibre `internal/calibre` at `e6f6f1ed`. This is not those files.

pub(crate) const USER_VERSION: i32 = 28;
pub(crate) const APPLICATION_ID: i32 = 0x6361_6c69;

pub(crate) const CATALOG_OBJECTS: &[&str] = &[
    "annotations",
    "annotations_dirtied",
    "annotations_fts",
    "annotations_fts_delete_trg",
    "annotations_fts_insert_trg",
    "annotations_fts_stemmed",
    "annotations_fts_update_trg",
    "annot_idx",
    "authors",
    "authors_idx",
    "book_storage",
    "books",
    "books_authors_link",
    "books_authors_link_aidx",
    "books_authors_link_bidx",
    "books_delete_trg",
    "books_idx",
    "books_insert_trg",
    "books_languages_link",
    "books_languages_link_aidx",
    "books_languages_link_bidx",
    "books_pages_link",
    "books_pages_link_create_trigger",
    "books_pages_link_pidx",
    "books_plugin_data",
    "books_publishers_link",
    "books_publishers_link_aidx",
    "books_publishers_link_bidx",
    "books_ratings_link",
    "books_ratings_link_aidx",
    "books_ratings_link_bidx",
    "books_series_link",
    "books_series_link_aidx",
    "books_series_link_bidx",
    "books_tags_link",
    "books_tags_link_aidx",
    "books_tags_link_bidx",
    "books_update_trg",
    "comments",
    "comments_idx",
    "conversion_options",
    "conversion_options_idx_a",
    "conversion_options_idx_b",
    "custom_columns",
    "custom_columns_idx",
    "data",
    "data_idx",
    "feeds",
    "fkc_annot_insert",
    "fkc_annot_update",
    "fkc_comments_insert",
    "fkc_comments_update",
    "fkc_data_insert",
    "fkc_data_update",
    "fkc_delete_on_authors",
    "fkc_delete_on_languages",
    "fkc_delete_on_languages_link",
    "fkc_delete_on_publishers",
    "fkc_delete_on_series",
    "fkc_delete_on_tags",
    "fkc_insert_books_authors_link",
    "fkc_insert_books_publishers_link",
    "fkc_insert_books_ratings_link",
    "fkc_insert_books_series_link",
    "fkc_insert_books_tags_link",
    "fkc_lrp_insert",
    "fkc_lrp_update",
    "fkc_update_books_authors_link_a",
    "fkc_update_books_authors_link_b",
    "fkc_update_books_languages_link_a",
    "fkc_update_books_languages_link_b",
    "fkc_update_books_publishers_link_a",
    "fkc_update_books_publishers_link_b",
    "fkc_update_books_ratings_link_a",
    "fkc_update_books_ratings_link_b",
    "fkc_update_books_series_link_a",
    "fkc_update_books_series_link_b",
    "fkc_update_books_tags_link_a",
    "fkc_update_books_tags_link_b",
    "formats_idx",
    "identifiers",
    "languages",
    "languages_idx",
    "last_read_positions",
    "library_id",
    "lrp_idx",
    "meta",
    "metadata_dirtied",
    "preferences",
    "publishers",
    "publishers_idx",
    "ratings",
    "series",
    "series_idx",
    "series_insert_trg",
    "series_update_trg",
    "tag_browser_authors",
    "tag_browser_filtered_authors",
    "tag_browser_filtered_publishers",
    "tag_browser_filtered_ratings",
    "tag_browser_filtered_series",
    "tag_browser_filtered_tags",
    "tag_browser_publishers",
    "tag_browser_ratings",
    "tag_browser_series",
    "tag_browser_tags",
    "tags",
    "tags_idx",
];

pub(crate) fn schema_sql() -> String {
    let mut sql = String::new();
    sql.push_str(TABLES);
    sql.push_str(VIRTUAL_AND_VIEWS);
    sql.push_str(INDEXES);
    sql.push_str(&foreign_keys());
    sql.push_str(BOOK_AND_SERIES_TRIGGERS);
    sql.push_str(&format!(
        "PRAGMA application_id = {APPLICATION_ID};\nPRAGMA user_version = {USER_VERSION};\n"
    ));
    sql
}

const TABLES: &str = "
CREATE TABLE authors (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL COLLATE NOCASE,
  sort TEXT COLLATE NOCASE,
  link TEXT NOT NULL DEFAULT '',
  UNIQUE (name)
);
CREATE TABLE books (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  title TEXT NOT NULL DEFAULT 'Unknown' COLLATE NOCASE,
  sort TEXT COLLATE NOCASE,
  timestamp TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  pubdate TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  series_index REAL NOT NULL DEFAULT 1.0,
  author_sort TEXT COLLATE NOCASE,
  path TEXT NOT NULL DEFAULT '',
  uuid TEXT,
  has_cover BOOL DEFAULT 0,
  last_modified TIMESTAMP NOT NULL DEFAULT '2000-01-01 00:00:00+00:00'
);
CREATE TABLE books_authors_link (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  author INTEGER NOT NULL,
  UNIQUE (book, author)
);
CREATE TABLE books_languages_link (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  lang_code INTEGER NOT NULL,
  item_order INTEGER NOT NULL DEFAULT 0,
  UNIQUE (book, lang_code)
);
CREATE TABLE books_plugin_data (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  name TEXT NOT NULL,
  val TEXT NOT NULL,
  UNIQUE (book, name)
);
CREATE TABLE books_publishers_link (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  publisher INTEGER NOT NULL,
  UNIQUE (book)
);
CREATE TABLE books_ratings_link (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  rating INTEGER NOT NULL,
  UNIQUE (book, rating)
);
CREATE TABLE books_series_link (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  series INTEGER NOT NULL,
  UNIQUE (book)
);
CREATE TABLE books_pages_link (
  book INTEGER PRIMARY KEY,
  pages INTEGER NOT NULL DEFAULT 0,
  algorithm INTEGER NOT NULL DEFAULT 0,
  format TEXT NOT NULL DEFAULT '' COLLATE NOCASE,
  format_size INTEGER NOT NULL DEFAULT 0,
  timestamp TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  needs_scan INTEGER NOT NULL DEFAULT 0 CHECK (needs_scan IN (0, 1)),
  FOREIGN KEY (book) REFERENCES books (id) ON DELETE CASCADE
);
CREATE TABLE book_storage (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  format TEXT NOT NULL COLLATE NOCASE,
  user_type TEXT NOT NULL,
  user TEXT NOT NULL,
  timestamp REAL NOT NULL,
  data TEXT NOT NULL DEFAULT '{}',
  UNIQUE (book, format, user_type, user),
  FOREIGN KEY (book) REFERENCES books (id) ON DELETE CASCADE
);
CREATE TABLE books_tags_link (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  tag INTEGER NOT NULL,
  UNIQUE (book, tag)
);
CREATE TABLE comments (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  text TEXT NOT NULL COLLATE NOCASE,
  UNIQUE (book)
);
CREATE TABLE conversion_options (
  id INTEGER PRIMARY KEY,
  format TEXT NOT NULL COLLATE NOCASE,
  book INTEGER,
  data BLOB NOT NULL,
  UNIQUE (format, book)
);
CREATE TABLE custom_columns (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  label TEXT NOT NULL,
  name TEXT NOT NULL,
  datatype TEXT NOT NULL,
  mark_for_delete BOOL NOT NULL DEFAULT 0,
  editable BOOL NOT NULL DEFAULT 1,
  display TEXT NOT NULL DEFAULT '{}',
  is_multiple BOOL NOT NULL DEFAULT 0,
  normalized BOOL NOT NULL,
  UNIQUE (label)
);
CREATE TABLE data (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  format TEXT NOT NULL COLLATE NOCASE,
  uncompressed_size INTEGER NOT NULL,
  name TEXT NOT NULL,
  UNIQUE (book, format)
);
CREATE TABLE feeds (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL,
  script TEXT NOT NULL,
  UNIQUE (title)
);
CREATE TABLE identifiers (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  type TEXT NOT NULL DEFAULT 'isbn' COLLATE NOCASE,
  val TEXT NOT NULL COLLATE NOCASE,
  UNIQUE (book, type)
);
CREATE TABLE languages (
  id INTEGER PRIMARY KEY,
  lang_code TEXT NOT NULL COLLATE NOCASE,
  link TEXT NOT NULL DEFAULT '',
  UNIQUE (lang_code)
);
CREATE TABLE library_id (
  id INTEGER PRIMARY KEY,
  uuid TEXT NOT NULL,
  UNIQUE (uuid)
);
CREATE TABLE metadata_dirtied (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  UNIQUE (book)
);
CREATE TABLE annotations_dirtied (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  UNIQUE (book)
);
CREATE TABLE preferences (
  id INTEGER PRIMARY KEY,
  key TEXT NOT NULL,
  val TEXT NOT NULL,
  UNIQUE (key)
);
CREATE TABLE publishers (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL COLLATE NOCASE,
  sort TEXT COLLATE NOCASE,
  link TEXT NOT NULL DEFAULT '',
  UNIQUE (name)
);
CREATE TABLE ratings (
  id INTEGER PRIMARY KEY,
  rating INTEGER CHECK (rating > -1 AND rating < 11),
  link TEXT NOT NULL DEFAULT '',
  UNIQUE (rating)
);
CREATE TABLE series (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL COLLATE NOCASE,
  sort TEXT COLLATE NOCASE,
  link TEXT NOT NULL DEFAULT '',
  UNIQUE (name)
);
CREATE TABLE tags (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL COLLATE NOCASE,
  link TEXT NOT NULL DEFAULT '',
  UNIQUE (name)
);
CREATE TABLE last_read_positions (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  format TEXT NOT NULL COLLATE NOCASE,
  user TEXT NOT NULL,
  device TEXT NOT NULL,
  cfi TEXT NOT NULL,
  epoch REAL NOT NULL,
  pos_frac REAL NOT NULL DEFAULT 0,
  UNIQUE (user, device, book, format)
);
CREATE TABLE annotations (
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  format TEXT NOT NULL COLLATE NOCASE,
  user_type TEXT NOT NULL,
  user TEXT NOT NULL,
  timestamp REAL NOT NULL,
  annot_id TEXT NOT NULL,
  annot_type TEXT NOT NULL,
  annot_data TEXT NOT NULL,
  searchable_text TEXT NOT NULL DEFAULT '',
  UNIQUE (book, user_type, user, format, annot_type, annot_id)
);
";

const VIRTUAL_AND_VIEWS: &str = "
CREATE VIRTUAL TABLE annotations_fts USING fts5(
  searchable_text,
  content = 'annotations',
  content_rowid = 'id',
  tokenize = 'unicode61 remove_diacritics 2'
);
CREATE VIRTUAL TABLE annotations_fts_stemmed USING fts5(
  searchable_text,
  content = 'annotations',
  content_rowid = 'id',
  tokenize = 'porter unicode61 remove_diacritics 2'
);
CREATE TRIGGER annotations_fts_insert_trg AFTER INSERT ON annotations
BEGIN
  INSERT INTO annotations_fts (rowid, searchable_text) VALUES (NEW.id, NEW.searchable_text);
  INSERT INTO annotations_fts_stemmed (rowid, searchable_text) VALUES (NEW.id, NEW.searchable_text);
END;
CREATE TRIGGER annotations_fts_delete_trg AFTER DELETE ON annotations
BEGIN
  INSERT INTO annotations_fts (annotations_fts, rowid, searchable_text)
  VALUES ('delete', OLD.id, OLD.searchable_text);
  INSERT INTO annotations_fts_stemmed (annotations_fts_stemmed, rowid, searchable_text)
  VALUES ('delete', OLD.id, OLD.searchable_text);
END;
CREATE TRIGGER annotations_fts_update_trg AFTER UPDATE ON annotations
BEGIN
  INSERT INTO annotations_fts (annotations_fts, rowid, searchable_text)
  VALUES ('delete', OLD.id, OLD.searchable_text);
  INSERT INTO annotations_fts (rowid, searchable_text) VALUES (NEW.id, NEW.searchable_text);
  INSERT INTO annotations_fts_stemmed (annotations_fts_stemmed, rowid, searchable_text)
  VALUES ('delete', OLD.id, OLD.searchable_text);
  INSERT INTO annotations_fts_stemmed (rowid, searchable_text) VALUES (NEW.id, NEW.searchable_text);
END;
CREATE VIEW meta AS
SELECT
  id,
  title,
  (SELECT sortconcat(bal.id, name) FROM books_authors_link AS bal
     JOIN authors ON author = authors.id WHERE book = books.id) AS authors,
  (SELECT name FROM publishers WHERE publishers.id IN
     (SELECT publisher FROM books_publishers_link WHERE book = books.id)) AS publisher,
  (SELECT rating FROM ratings WHERE ratings.id IN
     (SELECT rating FROM books_ratings_link WHERE book = books.id)) AS rating,
  timestamp,
  (SELECT MAX(uncompressed_size) FROM data WHERE book = books.id) AS size,
  (SELECT concat(name) FROM tags WHERE tags.id IN
     (SELECT tag FROM books_tags_link WHERE book = books.id)) AS tags,
  (SELECT text FROM comments WHERE book = books.id) AS comments,
  (SELECT name FROM series WHERE series.id IN
     (SELECT series FROM books_series_link WHERE book = books.id)) AS series,
  series_index,
  sort,
  author_sort,
  (SELECT concat(format) FROM data WHERE data.book = books.id) AS formats,
  path,
  pubdate,
  uuid
FROM books;
CREATE VIEW tag_browser_authors AS
SELECT id, name,
  (SELECT COUNT(id) FROM books_authors_link WHERE author = authors.id) AS count,
  (SELECT AVG(ratings.rating) FROM books_authors_link AS tl, books_ratings_link AS bl, ratings
     WHERE tl.author = authors.id AND bl.book = tl.book AND ratings.id = bl.rating
       AND ratings.rating <> 0) AS avg_rating,
  sort AS sort
FROM authors;
CREATE VIEW tag_browser_filtered_authors AS
SELECT id, name,
  (SELECT COUNT(books_authors_link.id) FROM books_authors_link
     WHERE author = authors.id AND books_list_filter(book)) AS count,
  (SELECT AVG(ratings.rating) FROM books_authors_link AS tl, books_ratings_link AS bl, ratings
     WHERE tl.author = authors.id AND bl.book = tl.book AND ratings.id = bl.rating
       AND ratings.rating <> 0 AND books_list_filter(bl.book)) AS avg_rating,
  sort AS sort
FROM authors;
CREATE VIEW tag_browser_publishers AS
SELECT id, name,
  (SELECT COUNT(id) FROM books_publishers_link WHERE publisher = publishers.id) AS count,
  (SELECT AVG(ratings.rating) FROM books_publishers_link AS tl, books_ratings_link AS bl, ratings
     WHERE tl.publisher = publishers.id AND bl.book = tl.book AND ratings.id = bl.rating
       AND ratings.rating <> 0) AS avg_rating,
  name AS sort
FROM publishers;
CREATE VIEW tag_browser_filtered_publishers AS
SELECT id, name,
  (SELECT COUNT(books_publishers_link.id) FROM books_publishers_link
     WHERE publisher = publishers.id AND books_list_filter(book)) AS count,
  (SELECT AVG(ratings.rating) FROM books_publishers_link AS tl, books_ratings_link AS bl, ratings
     WHERE tl.publisher = publishers.id AND bl.book = tl.book AND ratings.id = bl.rating
       AND ratings.rating <> 0 AND books_list_filter(bl.book)) AS avg_rating,
  name AS sort
FROM publishers;
CREATE VIEW tag_browser_ratings AS
SELECT id, rating,
  (SELECT COUNT(id) FROM books_ratings_link WHERE rating = ratings.id) AS count,
  (SELECT AVG(ratings.rating) FROM books_ratings_link AS tl, books_ratings_link AS bl, ratings
     WHERE tl.rating = ratings.id AND bl.book = tl.book AND ratings.id = bl.rating
       AND ratings.rating <> 0) AS avg_rating,
  rating AS sort
FROM ratings;
CREATE VIEW tag_browser_filtered_ratings AS
SELECT id, rating,
  (SELECT COUNT(books_ratings_link.id) FROM books_ratings_link
     WHERE rating = ratings.id AND books_list_filter(book)) AS count,
  (SELECT AVG(ratings.rating) FROM books_ratings_link AS tl, books_ratings_link AS bl, ratings
     WHERE tl.rating = ratings.id AND bl.book = tl.book AND ratings.id = bl.rating
       AND ratings.rating <> 0 AND books_list_filter(bl.book)) AS avg_rating,
  rating AS sort
FROM ratings;
CREATE VIEW tag_browser_series AS
SELECT id, name,
  (SELECT COUNT(id) FROM books_series_link WHERE series = series.id) AS count,
  (SELECT AVG(ratings.rating) FROM books_series_link AS tl, books_ratings_link AS bl, ratings
     WHERE tl.series = series.id AND bl.book = tl.book AND ratings.id = bl.rating
       AND ratings.rating <> 0) AS avg_rating,
  title_sort(name) AS sort
FROM series;
CREATE VIEW tag_browser_filtered_series AS
SELECT id, name,
  (SELECT COUNT(books_series_link.id) FROM books_series_link
     WHERE series = series.id AND books_list_filter(book)) AS count,
  (SELECT AVG(ratings.rating) FROM books_series_link AS tl, books_ratings_link AS bl, ratings
     WHERE tl.series = series.id AND bl.book = tl.book AND ratings.id = bl.rating
       AND ratings.rating <> 0 AND books_list_filter(bl.book)) AS avg_rating,
  title_sort(name) AS sort
FROM series;
CREATE VIEW tag_browser_tags AS
SELECT id, name,
  (SELECT COUNT(id) FROM books_tags_link WHERE tag = tags.id) AS count,
  (SELECT AVG(ratings.rating) FROM books_tags_link AS tl, books_ratings_link AS bl, ratings
     WHERE tl.tag = tags.id AND bl.book = tl.book AND ratings.id = bl.rating
       AND ratings.rating <> 0) AS avg_rating,
  name AS sort
FROM tags;
CREATE VIEW tag_browser_filtered_tags AS
SELECT id, name,
  (SELECT COUNT(books_tags_link.id) FROM books_tags_link
     WHERE tag = tags.id AND books_list_filter(book)) AS count,
  (SELECT AVG(ratings.rating) FROM books_tags_link AS tl, books_ratings_link AS bl, ratings
     WHERE tl.tag = tags.id AND bl.book = tl.book AND ratings.id = bl.rating
       AND ratings.rating <> 0 AND books_list_filter(bl.book)) AS avg_rating,
  name AS sort
FROM tags;
";

const INDEXES: &str = "
CREATE INDEX books_pages_link_pidx ON books_pages_link (needs_scan);
CREATE INDEX authors_idx ON books (author_sort COLLATE NOCASE);
CREATE INDEX books_authors_link_aidx ON books_authors_link (author);
CREATE INDEX books_authors_link_bidx ON books_authors_link (book);
CREATE INDEX books_idx ON books (sort COLLATE NOCASE);
CREATE INDEX books_languages_link_aidx ON books_languages_link (lang_code);
CREATE INDEX books_languages_link_bidx ON books_languages_link (book);
CREATE INDEX books_publishers_link_aidx ON books_publishers_link (publisher);
CREATE INDEX books_publishers_link_bidx ON books_publishers_link (book);
CREATE INDEX books_ratings_link_aidx ON books_ratings_link (rating);
CREATE INDEX books_ratings_link_bidx ON books_ratings_link (book);
CREATE INDEX books_series_link_aidx ON books_series_link (series);
CREATE INDEX books_series_link_bidx ON books_series_link (book);
CREATE INDEX books_tags_link_aidx ON books_tags_link (tag);
CREATE INDEX books_tags_link_bidx ON books_tags_link (book);
CREATE INDEX comments_idx ON comments (book);
CREATE INDEX conversion_options_idx_a ON conversion_options (format COLLATE NOCASE);
CREATE INDEX conversion_options_idx_b ON conversion_options (book);
CREATE INDEX custom_columns_idx ON custom_columns (label);
CREATE INDEX data_idx ON data (book);
CREATE INDEX lrp_idx ON last_read_positions (book);
CREATE INDEX annot_idx ON annotations (book);
CREATE INDEX formats_idx ON data (format);
CREATE INDEX languages_idx ON languages (lang_code COLLATE NOCASE);
CREATE INDEX publishers_idx ON publishers (name COLLATE NOCASE);
CREATE INDEX series_idx ON series (name COLLATE NOCASE);
CREATE INDEX tags_idx ON tags (name COLLATE NOCASE);
";

const BOOK_AND_SERIES_TRIGGERS: &str = "
CREATE TRIGGER books_pages_link_create_trigger AFTER INSERT ON books
BEGIN
  INSERT INTO books_pages_link (book) VALUES (NEW.id);
END;
CREATE TRIGGER books_delete_trg AFTER DELETE ON books
BEGIN
  DELETE FROM books_authors_link WHERE book = OLD.id;
  DELETE FROM books_publishers_link WHERE book = OLD.id;
  DELETE FROM books_ratings_link WHERE book = OLD.id;
  DELETE FROM books_series_link WHERE book = OLD.id;
  DELETE FROM books_tags_link WHERE book = OLD.id;
  DELETE FROM books_languages_link WHERE book = OLD.id;
  DELETE FROM data WHERE book = OLD.id;
  DELETE FROM last_read_positions WHERE book = OLD.id;
  DELETE FROM annotations WHERE book = OLD.id;
  DELETE FROM comments WHERE book = OLD.id;
  DELETE FROM conversion_options WHERE book = OLD.id;
  DELETE FROM books_plugin_data WHERE book = OLD.id;
  DELETE FROM identifiers WHERE book = OLD.id;
END;
CREATE TRIGGER books_insert_trg AFTER INSERT ON books
BEGIN
  UPDATE books SET sort = title_sort(NEW.title), uuid = uuid4() WHERE id = NEW.id;
END;
CREATE TRIGGER books_update_trg AFTER UPDATE ON books
BEGIN
  UPDATE books SET sort = title_sort(NEW.title)
   WHERE id = NEW.id AND OLD.title <> NEW.title;
END;
CREATE TRIGGER series_insert_trg AFTER INSERT ON series
BEGIN
  UPDATE series SET sort = title_sort(NEW.name) WHERE id = NEW.id;
END;
CREATE TRIGGER series_update_trg AFTER UPDATE ON series
BEGIN
  UPDATE series SET sort = title_sort(NEW.name) WHERE id = NEW.id;
END;
";

fn foreign_keys() -> String {
    let mut sql = String::new();
    let book_children = [
        ("fkc_comments_insert", "comments", "INSERT", ""),
        ("fkc_comments_update", "comments", "UPDATE OF book", ""),
        ("fkc_data_insert", "data", "INSERT", ""),
        ("fkc_data_update", "data", "UPDATE OF book", ""),
        ("fkc_lrp_insert", "last_read_positions", "INSERT", ""),
        (
            "fkc_lrp_update",
            "last_read_positions",
            "UPDATE OF book",
            "",
        ),
        ("fkc_annot_insert", "annotations", "INSERT", ""),
        ("fkc_annot_update", "annotations", "UPDATE OF book", ""),
    ];
    for (name, table, when, _) in book_children {
        sql.push_str(&abort_unless_book(name, table, when));
    }
    let referenced = [
        (
            "fkc_delete_on_authors",
            "authors",
            "books_authors_link",
            "author",
            "authors is still referenced",
        ),
        (
            "fkc_delete_on_languages",
            "languages",
            "books_languages_link",
            "lang_code",
            "language is still referenced",
        ),
        (
            "fkc_delete_on_publishers",
            "publishers",
            "books_publishers_link",
            "publisher",
            "publishers is still referenced",
        ),
        (
            "fkc_delete_on_series",
            "series",
            "books_series_link",
            "series",
            "series is still referenced",
        ),
        (
            "fkc_delete_on_tags",
            "tags",
            "books_tags_link",
            "tag",
            "tags is still referenced",
        ),
    ];
    for (name, table, link, column, message) in referenced {
        sql.push_str(&format!(
            "CREATE TRIGGER {name} BEFORE DELETE ON {table}
BEGIN
  SELECT CASE
    WHEN (SELECT COUNT(id) FROM {link} WHERE {column} = OLD.id) > 0
    THEN RAISE(ABORT, 'Foreign key violation: {message}')
  END;
END;
"
        ));
    }
    sql.push_str(
        "CREATE TRIGGER fkc_delete_on_languages_link BEFORE INSERT ON books_languages_link
BEGIN
  SELECT CASE
    WHEN (SELECT id FROM books WHERE id = NEW.book) IS NULL
    THEN RAISE(ABORT, 'Foreign key violation: book not in books')
    WHEN (SELECT id FROM languages WHERE id = NEW.lang_code) IS NULL
    THEN RAISE(ABORT, 'Foreign key violation: lang_code not in languages')
  END;
END;
",
    );
    sql.push_str(&abort_unless_book(
        "fkc_update_books_languages_link_a",
        "books_languages_link",
        "UPDATE OF book",
    ));
    sql.push_str(
        "CREATE TRIGGER fkc_update_books_languages_link_b
BEFORE UPDATE OF lang_code ON books_languages_link
BEGIN
  SELECT CASE
    WHEN (SELECT id FROM languages WHERE id = NEW.lang_code) IS NULL
    THEN RAISE(ABORT, 'Foreign key violation: lang_code not in languages')
  END;
END;
",
    );
    let links = [
        (
            "fkc_insert_books_authors_link",
            "books_authors_link",
            "author",
            "authors",
            "author not in authors",
        ),
        (
            "fkc_insert_books_publishers_link",
            "books_publishers_link",
            "publisher",
            "publishers",
            "publisher not in publishers",
        ),
        (
            "fkc_insert_books_ratings_link",
            "books_ratings_link",
            "rating",
            "ratings",
            "rating not in ratings",
        ),
        (
            "fkc_insert_books_series_link",
            "books_series_link",
            "series",
            "series",
            "series not in series",
        ),
        (
            "fkc_insert_books_tags_link",
            "books_tags_link",
            "tag",
            "tags",
            "tag not in tags",
        ),
    ];
    for (name, table, column, parent, message) in links {
        sql.push_str(&format!(
            "CREATE TRIGGER {name} BEFORE INSERT ON {table}
BEGIN
  SELECT CASE
    WHEN (SELECT id FROM books WHERE id = NEW.book) IS NULL
    THEN RAISE(ABORT, 'Foreign key violation: book not in books')
    WHEN (SELECT id FROM {parent} WHERE id = NEW.{column}) IS NULL
    THEN RAISE(ABORT, 'Foreign key violation: {message}')
  END;
END;
"
        ));
        let update_book = name.replace("fkc_insert_", "fkc_update_") + "_a";
        let update_item = name.replace("fkc_insert_", "fkc_update_") + "_b";
        sql.push_str(&abort_unless_book(&update_book, table, "UPDATE OF book"));
        sql.push_str(&format!(
            "CREATE TRIGGER {update_item} BEFORE UPDATE OF {column} ON {table}
BEGIN
  SELECT CASE
    WHEN (SELECT id FROM {parent} WHERE id = NEW.{column}) IS NULL
    THEN RAISE(ABORT, 'Foreign key violation: {message}')
  END;
END;
"
        ));
    }
    sql
}

fn abort_unless_book(name: &str, table: &str, when: &str) -> String {
    format!(
        "CREATE TRIGGER {name} BEFORE {when} ON {table}
BEGIN
  SELECT CASE
    WHEN (SELECT id FROM books WHERE id = NEW.book) IS NULL
    THEN RAISE(ABORT, 'Foreign key violation: book not in books')
  END;
END;
"
    )
}
