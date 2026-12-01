//! Catalog a version-28 library must contain.
//!
//! `CATALOG_OBJECTS` is the name list observed in Calibre
//! `resources/metadata_sqlite.sql` at `f714ec93`. The statements in this file
//! are written here. They keep those names, the columns, and the effects a
//! writer needs: title sort and uuid on insert, a page row, cascade deletes,
//! annotation FTS, and an abort when a parent is missing or still linked.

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
    for (name, columns, extras) in tables() {
        sql.push_str(&create_table(name, &columns, &extras));
    }
    sql.push_str(&fts_table(
        "annotations_fts",
        "unicode61 remove_diacritics 2",
    ));
    sql.push_str(&fts_table(
        "annotations_fts_stemmed",
        "porter unicode61 remove_diacritics 2",
    ));
    sql.push_str(&fts_triggers());
    sql.push_str(&meta_view());
    sql.push_str(&facet_views());
    for (name, table, expression) in indexes() {
        sql.push_str(&format!(
            "CREATE INDEX IF NOT EXISTS {name} ON {table} ({expression} ASC);\n"
        ));
    }
    sql.push_str(&parent_guards());
    sql.push_str(&book_effects());
    sql.push_str(&format!(
        "PRAGMA application_id = {APPLICATION_ID};\nPRAGMA user_version = {USER_VERSION};\n"
    ));
    sql
}

fn create_table(name: &str, columns: &[&str], extras: &[&str]) -> String {
    let mut lines: Vec<&str> = columns.to_vec();
    let mut uniques = Vec::new();
    for extra in extras {
        if let Some(rest) = extra.strip_prefix("CONSTRAINT ") {
            if let Some((index_name, columns)) = rest.split_once(" UNIQUE ") {
                uniques.push(format!(
                    "CREATE UNIQUE INDEX {index_name} ON {name} {columns};\n"
                ));
                continue;
            }
        }
        lines.push(extra);
    }
    let mut sql = format!("CREATE TABLE {name} (\n  {}\n);\n", lines.join(",\n  "));
    for unique in uniques {
        sql.push_str(&unique);
    }
    sql
}

fn tables() -> Vec<(&'static str, Vec<&'static str>, Vec<&'static str>)> {
    vec![
        (
            "authors",
            vec![
                "id INTEGER PRIMARY KEY",
                "name TEXT NOT NULL COLLATE NOCASE",
                "sort TEXT COLLATE NOCASE",
                "link TEXT NOT NULL DEFAULT ('')",
            ],
            vec!["CONSTRAINT authors_one_name UNIQUE (name)"],
        ),
        (
            "books",
            vec![
                "id INTEGER PRIMARY KEY AUTOINCREMENT",
                "title TEXT COLLATE NOCASE DEFAULT ('Unknown')",
                "sort TEXT COLLATE NOCASE",
                "timestamp TIMESTAMP DEFAULT (CURRENT_TIMESTAMP)",
                "pubdate TIMESTAMP DEFAULT (CURRENT_TIMESTAMP)",
                "series_index REAL DEFAULT (1.0)",
                "author_sort TEXT COLLATE NOCASE",
                "path TEXT DEFAULT ('')",
                "uuid TEXT",
                "has_cover BOOL DEFAULT (0)",
                "last_modified TIMESTAMP DEFAULT ('2000-01-01 00:00:00+00:00')",
            ],
            vec![
                "CHECK (title IS NOT NULL)",
                "CHECK (series_index IS NOT NULL)",
                "CHECK (path IS NOT NULL)",
                "CHECK (last_modified IS NOT NULL)",
            ],
        ),
        (
            "books_authors_link",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL",
                "author INTEGER NOT NULL",
            ],
            vec!["CONSTRAINT books_authors_once UNIQUE (book, author)"],
        ),
        (
            "books_languages_link",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL",
                "lang_code INTEGER NOT NULL",
                "item_order INTEGER NOT NULL DEFAULT (0)",
            ],
            vec!["CONSTRAINT books_languages_once UNIQUE (book, lang_code)"],
        ),
        (
            "books_plugin_data",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL",
                "name TEXT NOT NULL",
                "val TEXT NOT NULL",
            ],
            vec!["CONSTRAINT plugin_data_once UNIQUE (book, name)"],
        ),
        (
            "books_publishers_link",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL",
                "publisher INTEGER NOT NULL",
            ],
            vec!["CONSTRAINT one_publisher_per_book UNIQUE (book)"],
        ),
        (
            "books_ratings_link",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL",
                "rating INTEGER NOT NULL",
            ],
            vec!["CONSTRAINT books_ratings_once UNIQUE (book, rating)"],
        ),
        (
            "books_series_link",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL",
                "series INTEGER NOT NULL",
            ],
            vec!["CONSTRAINT one_series_per_book UNIQUE (book)"],
        ),
        (
            "books_pages_link",
            vec![
                "book INTEGER PRIMARY KEY REFERENCES books (id) ON DELETE CASCADE",
                "pages INTEGER NOT NULL DEFAULT (0)",
                "algorithm INTEGER NOT NULL DEFAULT (0)",
                "format TEXT NOT NULL COLLATE NOCASE DEFAULT ('')",
                "format_size INTEGER NOT NULL DEFAULT (0)",
                "timestamp TIMESTAMP DEFAULT (CURRENT_TIMESTAMP)",
                "needs_scan INTEGER NOT NULL DEFAULT (0)",
            ],
            vec![
                "CONSTRAINT pages_scan_is_flag CHECK (needs_scan = 0 OR needs_scan = 1)",
            ],
        ),
        (
            "book_storage",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL REFERENCES books (id) ON DELETE CASCADE",
                "format TEXT NOT NULL COLLATE NOCASE",
                "user_type TEXT NOT NULL",
                "user TEXT NOT NULL",
                "timestamp REAL NOT NULL",
                "data TEXT NOT NULL DEFAULT ('{}')",
            ],
            vec![
                "CONSTRAINT storage_once UNIQUE (book, format, user_type, user)",
            ],
        ),
        (
            "books_tags_link",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL",
                "tag INTEGER NOT NULL",
            ],
            vec!["CONSTRAINT books_tags_once UNIQUE (book, tag)"],
        ),
        (
            "comments",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL",
                "text TEXT NOT NULL COLLATE NOCASE",
            ],
            vec!["CONSTRAINT one_comment_per_book UNIQUE (book)"],
        ),
        (
            "conversion_options",
            vec![
                "id INTEGER PRIMARY KEY",
                "format TEXT NOT NULL COLLATE NOCASE",
                "book INTEGER",
                "data BLOB NOT NULL",
            ],
            vec!["CONSTRAINT conversion_once UNIQUE (format, book)"],
        ),
        (
            "custom_columns",
            vec![
                "id INTEGER PRIMARY KEY AUTOINCREMENT",
                "label TEXT NOT NULL",
                "name TEXT NOT NULL",
                "datatype TEXT NOT NULL",
                "mark_for_delete BOOL NOT NULL DEFAULT (0)",
                "editable BOOL NOT NULL DEFAULT (1)",
                "display TEXT NOT NULL DEFAULT ('{}')",
                "is_multiple BOOL NOT NULL DEFAULT (0)",
                "normalized BOOL NOT NULL",
            ],
            vec!["CONSTRAINT custom_column_one_label UNIQUE (label)"],
        ),
        (
            "data",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL",
                "format TEXT NOT NULL COLLATE NOCASE",
                "uncompressed_size INTEGER NOT NULL",
                "name TEXT NOT NULL",
            ],
            vec!["CONSTRAINT one_format_per_book UNIQUE (book, format)"],
        ),
        (
            "feeds",
            vec![
                "id INTEGER PRIMARY KEY",
                "title TEXT NOT NULL",
                "script TEXT NOT NULL",
            ],
            vec!["CONSTRAINT one_feed_title UNIQUE (title)"],
        ),
        (
            "identifiers",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL",
                "type TEXT NOT NULL COLLATE NOCASE DEFAULT ('isbn')",
                "val TEXT NOT NULL COLLATE NOCASE",
            ],
            vec!["CONSTRAINT one_identifier_type UNIQUE (book, type)"],
        ),
        (
            "languages",
            vec![
                "id INTEGER PRIMARY KEY",
                "lang_code TEXT NOT NULL COLLATE NOCASE",
                "link TEXT NOT NULL DEFAULT ('')",
            ],
            vec!["CONSTRAINT one_language_code UNIQUE (lang_code)"],
        ),
        (
            "library_id",
            vec!["id INTEGER PRIMARY KEY", "uuid TEXT NOT NULL"],
            vec!["CONSTRAINT one_library_uuid UNIQUE (uuid)"],
        ),
        (
            "metadata_dirtied",
            vec!["id INTEGER PRIMARY KEY", "book INTEGER NOT NULL"],
            vec!["CONSTRAINT metadata_dirty_once UNIQUE (book)"],
        ),
        (
            "annotations_dirtied",
            vec!["id INTEGER PRIMARY KEY", "book INTEGER NOT NULL"],
            vec!["CONSTRAINT annotations_dirty_once UNIQUE (book)"],
        ),
        (
            "preferences",
            vec![
                "id INTEGER PRIMARY KEY",
                "key TEXT NOT NULL",
                "val TEXT NOT NULL",
            ],
            vec!["CONSTRAINT one_preference_key UNIQUE (key)"],
        ),
        (
            "publishers",
            vec![
                "id INTEGER PRIMARY KEY",
                "name TEXT NOT NULL COLLATE NOCASE",
                "sort TEXT COLLATE NOCASE",
                "link TEXT NOT NULL DEFAULT ('')",
            ],
            vec!["CONSTRAINT publishers_one_name UNIQUE (name)"],
        ),
        (
            "ratings",
            vec![
                "id INTEGER PRIMARY KEY",
                "rating INTEGER",
                "link TEXT NOT NULL DEFAULT ('')",
            ],
            vec![
                "CONSTRAINT rating_in_range CHECK (rating >= 0 AND rating <= 10)",
                "CONSTRAINT ratings_one_value UNIQUE (rating)",
            ],
        ),
        (
            "series",
            vec![
                "id INTEGER PRIMARY KEY",
                "name TEXT NOT NULL COLLATE NOCASE",
                "sort TEXT COLLATE NOCASE",
                "link TEXT NOT NULL DEFAULT ('')",
            ],
            vec!["CONSTRAINT series_one_name UNIQUE (name)"],
        ),
        (
            "tags",
            vec![
                "id INTEGER PRIMARY KEY",
                "name TEXT NOT NULL COLLATE NOCASE",
                "link TEXT NOT NULL DEFAULT ('')",
            ],
            vec!["CONSTRAINT tags_one_name UNIQUE (name)"],
        ),
        (
            "last_read_positions",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL",
                "format TEXT NOT NULL COLLATE NOCASE",
                "user TEXT NOT NULL",
                "device TEXT NOT NULL",
                "cfi TEXT NOT NULL",
                "epoch REAL NOT NULL",
                "pos_frac REAL NOT NULL DEFAULT (0)",
            ],
            vec!["CONSTRAINT one_read_position UNIQUE (user, device, book, format)"],
        ),
        (
            "annotations",
            vec![
                "id INTEGER PRIMARY KEY",
                "book INTEGER NOT NULL REFERENCES books (id) ON DELETE CASCADE",
                "format TEXT NOT NULL COLLATE NOCASE",
                "user_type TEXT NOT NULL",
                "user TEXT NOT NULL",
                "timestamp REAL NOT NULL",
                "annot_id TEXT NOT NULL",
                "annot_type TEXT NOT NULL",
                "annot_data TEXT NOT NULL",
                "searchable_text TEXT NOT NULL DEFAULT ('')",
            ],
            vec![
                "CONSTRAINT one_annotation UNIQUE (book, user_type, user, format, annot_type, annot_id)",
            ],
        ),
    ]
}

fn fts_table(name: &str, tokenize: &str) -> String {
    format!(
        "CREATE VIRTUAL TABLE {name} USING fts5(
  tokenize = '{tokenize}',
  content_rowid = 'id',
  content = 'annotations',
  searchable_text
);\n"
    )
}

fn fts_triggers() -> String {
    format!(
        "{insert}\n{delete}\n{update}\n",
        insert = fts_after(
            "annotations_fts_insert_trg",
            "AFTER INSERT ON annotations",
            &format!(
                "{}\n{}",
                fts_upsert("annotations_fts", "NEW"),
                fts_upsert("annotations_fts_stemmed", "NEW")
            ),
        ),
        delete = fts_after(
            "annotations_fts_delete_trg",
            "AFTER DELETE ON annotations",
            &format!(
                "{}\n{}",
                fts_remove("annotations_fts", "OLD"),
                fts_remove("annotations_fts_stemmed", "OLD")
            ),
        ),
        update = fts_after(
            "annotations_fts_update_trg",
            "AFTER UPDATE ON annotations",
            &format!(
                "{}\n{}\n{}\n{}",
                fts_remove("annotations_fts", "OLD"),
                fts_upsert("annotations_fts", "NEW"),
                fts_remove("annotations_fts_stemmed", "OLD"),
                fts_upsert("annotations_fts_stemmed", "NEW"),
            ),
        ),
    )
}

fn fts_after(name: &str, when: &str, body: &str) -> String {
    format!("CREATE TRIGGER {name}\n{when}\nBEGIN\n{body}END;")
}

fn fts_upsert(table: &str, row: &str) -> String {
    format!(
        "  INSERT INTO {table} (searchable_text, rowid)
  SELECT {row}.searchable_text, {row}.id;\n"
    )
}

fn fts_remove(table: &str, row: &str) -> String {
    format!(
        "  INSERT INTO {table} ({table}, searchable_text, rowid)
  SELECT 'delete', {row}.searchable_text, {row}.id;\n"
    )
}

fn meta_view() -> String {
    "CREATE VIEW meta AS
SELECT
  book.id AS id,
  book.title AS title,
  (
    SELECT sortconcat(link.id, person.name)
    FROM authors AS person
    INNER JOIN books_authors_link AS link ON link.author = person.id
    WHERE link.book = book.id
  ) AS authors,
  (
    SELECT house.name
    FROM publishers AS house
    INNER JOIN books_publishers_link AS published ON published.publisher = house.id
    WHERE published.book = book.id
  ) AS publisher,
  (
    SELECT score.rating
    FROM ratings AS score
    INNER JOIN books_ratings_link AS rated ON rated.rating = score.id
    WHERE rated.book = book.id
    ORDER BY score.id
    LIMIT 1
  ) AS rating,
  book.timestamp AS timestamp,
  (
    SELECT MAX(stored.uncompressed_size)
    FROM data AS stored
    WHERE stored.book = book.id
  ) AS size,
  (
    SELECT concat(label.name)
    FROM tags AS label
    INNER JOIN books_tags_link AS tagged ON tagged.tag = label.id
    WHERE tagged.book = book.id
  ) AS tags,
  note.text AS comments,
  (
    SELECT named.name
    FROM series AS named
    INNER JOIN books_series_link AS member ON member.series = named.id
    WHERE member.book = book.id
  ) AS series,
  book.series_index AS series_index,
  book.sort AS sort,
  book.author_sort AS author_sort,
  (
    SELECT concat(stored.format)
    FROM data AS stored
    WHERE stored.book = book.id
  ) AS formats,
  book.path AS path,
  book.pubdate AS pubdate,
  book.uuid AS uuid
FROM books AS book
LEFT JOIN comments AS note ON note.book = book.id;
"
    .to_string()
}

fn facet_views() -> String {
    let specs = [
        (
            "tag_browser_authors",
            "authors",
            "name",
            "books_authors_link",
            "author",
            "facet.sort",
            false,
        ),
        (
            "tag_browser_filtered_authors",
            "authors",
            "name",
            "books_authors_link",
            "author",
            "facet.sort",
            true,
        ),
        (
            "tag_browser_publishers",
            "publishers",
            "name",
            "books_publishers_link",
            "publisher",
            "facet.name",
            false,
        ),
        (
            "tag_browser_filtered_publishers",
            "publishers",
            "name",
            "books_publishers_link",
            "publisher",
            "facet.name",
            true,
        ),
        (
            "tag_browser_ratings",
            "ratings",
            "rating",
            "books_ratings_link",
            "rating",
            "facet.rating",
            false,
        ),
        (
            "tag_browser_filtered_ratings",
            "ratings",
            "rating",
            "books_ratings_link",
            "rating",
            "facet.rating",
            true,
        ),
        (
            "tag_browser_series",
            "series",
            "name",
            "books_series_link",
            "series",
            "title_sort(facet.name)",
            false,
        ),
        (
            "tag_browser_filtered_series",
            "series",
            "name",
            "books_series_link",
            "series",
            "title_sort(facet.name)",
            true,
        ),
        (
            "tag_browser_tags",
            "tags",
            "name",
            "books_tags_link",
            "tag",
            "facet.name",
            false,
        ),
        (
            "tag_browser_filtered_tags",
            "tags",
            "name",
            "books_tags_link",
            "tag",
            "facet.name",
            true,
        ),
    ];
    specs
        .into_iter()
        .map(
            |(view, table, label, link_table, link_column, sort_sql, filtered)| {
                facet_view(
                    view,
                    table,
                    label,
                    link_table,
                    link_column,
                    sort_sql,
                    filtered,
                )
            },
        )
        .collect()
}

fn facet_view(
    view: &str,
    table: &str,
    label: &str,
    link_table: &str,
    link_column: &str,
    sort_sql: &str,
    filtered: bool,
) -> String {
    let counted = if filtered {
        " AND books_list_filter(link.book)"
    } else {
        ""
    };
    let averaged = if filtered {
        " AND books_list_filter(rated.book)"
    } else {
        ""
    };
    format!(
        "CREATE VIEW {view} AS
SELECT
  facet.id AS id,
  facet.{label} AS {label},
  (
    SELECT COUNT(*)
    FROM {link_table} AS link
    WHERE link.{link_column} = facet.id{counted}
  ) AS count,
  (
    SELECT AVG(score.rating)
    FROM {link_table} AS link
    INNER JOIN books_ratings_link AS rated ON rated.book = link.book
    INNER JOIN ratings AS score ON score.id = rated.rating
    WHERE link.{link_column} = facet.id
      AND score.rating > 0{averaged}
  ) AS avg_rating,
  {sort_sql} AS sort
FROM {table} AS facet;
"
    )
}

fn indexes() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("books_pages_link_pidx", "books_pages_link", "needs_scan"),
        ("authors_idx", "books", "author_sort COLLATE NOCASE"),
        ("books_authors_link_aidx", "books_authors_link", "author"),
        ("books_authors_link_bidx", "books_authors_link", "book"),
        ("books_idx", "books", "sort COLLATE NOCASE"),
        (
            "books_languages_link_aidx",
            "books_languages_link",
            "lang_code",
        ),
        ("books_languages_link_bidx", "books_languages_link", "book"),
        (
            "books_publishers_link_aidx",
            "books_publishers_link",
            "publisher",
        ),
        (
            "books_publishers_link_bidx",
            "books_publishers_link",
            "book",
        ),
        ("books_ratings_link_aidx", "books_ratings_link", "rating"),
        ("books_ratings_link_bidx", "books_ratings_link", "book"),
        ("books_series_link_aidx", "books_series_link", "series"),
        ("books_series_link_bidx", "books_series_link", "book"),
        ("books_tags_link_aidx", "books_tags_link", "tag"),
        ("books_tags_link_bidx", "books_tags_link", "book"),
        ("comments_idx", "comments", "book"),
        (
            "conversion_options_idx_a",
            "conversion_options",
            "format COLLATE NOCASE",
        ),
        ("conversion_options_idx_b", "conversion_options", "book"),
        ("custom_columns_idx", "custom_columns", "label"),
        ("data_idx", "data", "book"),
        ("lrp_idx", "last_read_positions", "book"),
        ("annot_idx", "annotations", "book"),
        ("formats_idx", "data", "format"),
        ("languages_idx", "languages", "lang_code COLLATE NOCASE"),
        ("publishers_idx", "publishers", "name COLLATE NOCASE"),
        ("series_idx", "series", "name COLLATE NOCASE"),
        ("tags_idx", "tags", "name COLLATE NOCASE"),
    ]
}

fn parent_guards() -> String {
    let mut sql = String::new();
    let book_children = [
        ("fkc_comments_insert", "BEFORE INSERT ON comments"),
        ("fkc_comments_update", "BEFORE UPDATE OF book ON comments"),
        ("fkc_data_insert", "BEFORE INSERT ON data"),
        ("fkc_data_update", "BEFORE UPDATE OF book ON data"),
        ("fkc_lrp_insert", "BEFORE INSERT ON last_read_positions"),
        (
            "fkc_lrp_update",
            "BEFORE UPDATE OF book ON last_read_positions",
        ),
        ("fkc_annot_insert", "BEFORE INSERT ON annotations"),
        ("fkc_annot_update", "BEFORE UPDATE OF book ON annotations"),
    ];
    for (name, event) in book_children {
        sql.push_str(&abort_unless(
            name,
            event,
            &[("book is not in this catalog", "books", "book")],
        ));
    }
    let still_linked = [
        (
            "fkc_delete_on_authors",
            "authors",
            "books_authors_link",
            "author",
            "author is still linked from a book",
        ),
        (
            "fkc_delete_on_languages",
            "languages",
            "books_languages_link",
            "lang_code",
            "language is still linked from a book",
        ),
        (
            "fkc_delete_on_publishers",
            "publishers",
            "books_publishers_link",
            "publisher",
            "publisher is still linked from a book",
        ),
        (
            "fkc_delete_on_series",
            "series",
            "books_series_link",
            "series",
            "series is still linked from a book",
        ),
        (
            "fkc_delete_on_tags",
            "tags",
            "books_tags_link",
            "tag",
            "tag is still linked from a book",
        ),
    ];
    for (name, table, link, column, message) in still_linked {
        sql.push_str(&format!(
            "CREATE TRIGGER {name}
BEFORE DELETE ON {table}
WHEN EXISTS (
  SELECT 1 FROM {link} AS link WHERE link.{column} = OLD.id
)
BEGIN
  SELECT RAISE(ABORT, '{message}');
END;
"
        ));
    }
    sql.push_str(&abort_unless(
        "fkc_delete_on_languages_link",
        "BEFORE INSERT ON books_languages_link",
        &[
            ("book is not in this catalog", "books", "book"),
            ("language is not in this catalog", "languages", "lang_code"),
        ],
    ));
    sql.push_str(&abort_unless(
        "fkc_update_books_languages_link_a",
        "BEFORE UPDATE OF book ON books_languages_link",
        &[("book is not in this catalog", "books", "book")],
    ));
    sql.push_str(&abort_unless(
        "fkc_update_books_languages_link_b",
        "BEFORE UPDATE OF lang_code ON books_languages_link",
        &[("language is not in this catalog", "languages", "lang_code")],
    ));
    let links = [
        (
            "authors",
            "books_authors_link",
            "author",
            "author is not in this catalog",
        ),
        (
            "publishers",
            "books_publishers_link",
            "publisher",
            "publisher is not in this catalog",
        ),
        (
            "ratings",
            "books_ratings_link",
            "rating",
            "rating is not in this catalog",
        ),
        (
            "series",
            "books_series_link",
            "series",
            "series is not in this catalog",
        ),
        (
            "tags",
            "books_tags_link",
            "tag",
            "tag is not in this catalog",
        ),
    ];
    for (parent, link, column, message) in links {
        let insert = format!("fkc_insert_{link}");
        let update_book = format!("fkc_update_{link}_a");
        let update_item = format!("fkc_update_{link}_b");
        sql.push_str(&abort_unless(
            &insert,
            &format!("BEFORE INSERT ON {link}"),
            &[
                ("book is not in this catalog", "books", "book"),
                (message, parent, column),
            ],
        ));
        sql.push_str(&abort_unless(
            &update_book,
            &format!("BEFORE UPDATE OF book ON {link}"),
            &[("book is not in this catalog", "books", "book")],
        ));
        sql.push_str(&abort_unless(
            &update_item,
            &format!("BEFORE UPDATE OF {column} ON {link}"),
            &[(message, parent, column)],
        ));
    }
    sql
}

fn abort_unless(name: &str, event: &str, checks: &[(&str, &str, &str)]) -> String {
    let mut body = String::new();
    for (message, parent, column) in checks {
        body.push_str(&format!(
            "  SELECT RAISE(ABORT, '{message}')
  WHERE NOT EXISTS (
    SELECT 1 FROM {parent} AS parent WHERE parent.id = NEW.{column}
  );
"
        ));
    }
    format!("CREATE TRIGGER {name}\n{event}\nBEGIN\n{body}END;\n")
}

fn book_effects() -> String {
    "CREATE TRIGGER books_pages_link_create_trigger
AFTER INSERT ON books
BEGIN
  INSERT INTO books_pages_link (book, pages, algorithm, format, format_size, needs_scan)
  SELECT NEW.id, 0, 0, '', 0, 0;
END;
CREATE TRIGGER books_delete_trg
AFTER DELETE ON books
BEGIN
  DELETE FROM identifiers WHERE identifiers.book = OLD.id;
  DELETE FROM books_plugin_data WHERE books_plugin_data.book = OLD.id;
  DELETE FROM conversion_options WHERE conversion_options.book = OLD.id;
  DELETE FROM comments WHERE comments.book = OLD.id;
  DELETE FROM annotations WHERE annotations.book = OLD.id;
  DELETE FROM last_read_positions WHERE last_read_positions.book = OLD.id;
  DELETE FROM data WHERE data.book = OLD.id;
  DELETE FROM books_languages_link WHERE books_languages_link.book = OLD.id;
  DELETE FROM books_tags_link WHERE books_tags_link.book = OLD.id;
  DELETE FROM books_series_link WHERE books_series_link.book = OLD.id;
  DELETE FROM books_ratings_link WHERE books_ratings_link.book = OLD.id;
  DELETE FROM books_publishers_link WHERE books_publishers_link.book = OLD.id;
  DELETE FROM books_authors_link WHERE books_authors_link.book = OLD.id;
END;
CREATE TRIGGER books_insert_trg
AFTER INSERT ON books
BEGIN
  UPDATE books
  SET uuid = uuid4(),
      sort = title_sort(books.title)
  WHERE books.id = NEW.id;
END;
CREATE TRIGGER books_update_trg
AFTER UPDATE OF title ON books
WHEN NEW.title IS NOT OLD.title
BEGIN
  UPDATE books
  SET sort = title_sort(books.title)
  WHERE books.id = NEW.id;
END;
CREATE TRIGGER series_insert_trg
AFTER INSERT ON series
BEGIN
  UPDATE series
  SET sort = title_sort(series.name)
  WHERE series.id = NEW.id;
END;
CREATE TRIGGER series_update_trg
AFTER UPDATE ON series
BEGIN
  UPDATE series
  SET sort = title_sort(series.name)
  WHERE series.id = NEW.id;
END;
"
    .to_string()
}
