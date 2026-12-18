use super::*;

fn temp_calibre_library() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "spike-calibre-write-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn uuid_is_lower_hyphenated(value: &str) -> bool {
    value.len() == 36
        && value.as_bytes().iter().filter(|&&b| b == b'-').count() == 4
        && value.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-')
}

fn draft(title: &str, author: &str) -> BookDraft {
    BookDraft {
        title: title.into(),
        authors: vec![author.into()],
        file: None,
    }
}

fn assert_ascii_folder(root: &Path, relative: &str) -> PathBuf {
    assert!(relative.is_ascii(), "{relative}");
    assert!(
        relative.contains(" ("),
        "folder name keeps the book id: {relative}"
    );
    let dir = root.join(relative);
    assert!(dir.is_dir(), "{}", dir.display());
    dir
}

fn file_with_extension(dir: &Path, ext: &str) -> PathBuf {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .find(|path| {
            path.extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value == ext)
        })
        .unwrap_or_else(|| panic!("no .{ext} in {}", dir.display()))
}

#[test]
fn calibre_writer_create_add_and_read_round_trip() {
    let root = temp_calibre_library();
    let writer = LibraryWriter::create(&root).unwrap();
    let version: i32 = writer
        .connection()
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, USER_VERSION);

    let mut writer = writer;
    let stored = writer.add(&draft("三体", "刘慈欣")).unwrap();
    assert_eq!(stored.relative_path, "Liu Ci Xin/San Ti (1)");
    assert_eq!(stored.title, "三体");
    assert_eq!(stored.title_sort, "三体");
    assert_eq!(stored.author_sort, "刘慈欣");
    assert_eq!(stored.authors, vec!["刘慈欣".to_string()]);
    assert!(uuid_is_lower_hyphenated(&stored.uuid));
    let book_dir = assert_ascii_folder(&root, &stored.relative_path);
    assert!(file_with_extension(&book_dir, "epub").is_file());
    let opf = fs::read_to_string(book_dir.join("metadata.opf")).unwrap();
    assert!(opf.contains("三体"));
    assert!(opf.contains("刘慈欣"));

    let insert_trg: String = writer
        .connection()
        .query_row(
            "SELECT sql FROM sqlite_master WHERE name = 'books_insert_trg'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(insert_trg.contains("title_sort"));
    assert!(insert_trg.contains("uuid4"));
    let update_trg: String = writer
        .connection()
        .query_row(
            "SELECT sql FROM sqlite_master WHERE name = 'books_update_trg'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(update_trg.contains("title_sort"));

    let db_path = root.join("metadata.db");
    let bare = Connection::open(&db_path).unwrap();
    let err = bare
        .execute("UPDATE books SET title = 'Changed' WHERE id = 1", [])
        .unwrap_err()
        .to_string();
    assert!(err.contains("title_sort"), "{err}");

    let author_name: String = writer
        .connection()
        .query_row(
            "SELECT name FROM authors WHERE name = '刘慈欣'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(author_name, "刘慈欣");

    let retitled = writer
        .edit(stored.id, &draft("朝花夕拾", "刘慈欣"))
        .unwrap();
    assert_eq!(retitled.relative_path, "Liu Ci Xin/Zhao Hua Xi Shi (1)");
    assert!(!book_dir.exists());
    let moved = assert_ascii_folder(&root, &retitled.relative_path);
    let opf = fs::read_to_string(moved.join("metadata.opf")).unwrap();
    assert!(opf.contains("朝花夕拾"));
    assert!(opf.contains("刘慈欣"));
    let dirty: i64 = writer
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM metadata_dirtied WHERE book = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(dirty, 1);
    let count: i64 = writer
        .connection()
        .query_row("SELECT COUNT(*) FROM books", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);

    let reauthored = writer.edit(1, &draft("朝花夕拾", "鲁迅")).unwrap();
    assert_eq!(reauthored.relative_path, "Lu Xun/Zhao Hua Xi Shi (1)");
    assert!(!moved.exists());
    let lu_xun = assert_ascii_folder(&root, &reauthored.relative_path);
    let opf = fs::read_to_string(lu_xun.join("metadata.opf")).unwrap();
    assert!(opf.contains("鲁迅"));
    assert!(opf.contains("朝花夕拾"));
    let books_count: i64 = writer
        .connection()
        .query_row("SELECT COUNT(*) FROM books", [], |row| row.get(0))
        .unwrap();
    assert_eq!(books_count, 1);
    let dirty_count: i64 = writer
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM metadata_dirtied WHERE book = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(dirty_count, 1);

    let support = temp_support();
    let first = open(scope_dir(root.clone(), support.clone()));
    let second = open(scope_dir(root.clone(), temp_support()));
    assert_eq!(first.books().len(), 1);
    assert_eq!(second.books().len(), 1);
    assert_eq!(first.books()[0].title(), "朝花夕拾");
    assert_eq!(first.books()[0].author(), Some("鲁迅"));
    assert_eq!(second.books()[0].title(), "朝花夕拾");
    assert_eq!(second.books()[0].author(), Some("鲁迅"));

    // Write identity is the Calibre book id; admit replaces a source rather than merging titles.
    let apple_dir = temp_fixture();
    let shelf = open(scope_dir(apple_dir, support.clone())).admit(SourceName::Calibre, first);
    let calibre_rows: Vec<_> = shelf
        .books()
        .iter()
        .filter(|book| book.title() == "朝花夕拾")
        .collect();
    assert_eq!(calibre_rows.len(), 1);

    writer
        .add(&draft("Another Title", "Sample Author"))
        .unwrap();
    let two = open(scope_dir(root.clone(), temp_support()));
    assert_eq!(two.books().len(), 2);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn calibre_writer_keeps_the_old_folder_when_the_new_one_exists() {
    let root = temp_calibre_library();
    let mut writer = LibraryWriter::create(&root).unwrap();
    let stored = writer.add(&draft("三体", "刘慈欣")).unwrap();
    // The directory this writer would use. Not Calibre's filename spelling.
    let blocker = root.join(format!(
        "{}/{} ({})",
        ascii_library_name("刘慈欣"),
        ascii_library_name("朝花夕拾"),
        stored.id
    ));
    fs::create_dir_all(&blocker).unwrap();
    let err = writer.edit(stored.id, &draft("朝花夕拾", "刘慈欣"));
    assert!(matches!(err, Err(WriteError::DestinationExists)));
    let (title, path): (String, String) = writer
        .connection()
        .query_row(
            "SELECT title, path FROM books WHERE id = ?1",
            rusqlite::params![stored.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(title, "三体");
    assert_eq!(path, stored.relative_path);
    let kept = root.join(&stored.relative_path);
    assert!(file_with_extension(&kept, "epub").is_file());
    let opf = fs::read_to_string(kept.join("metadata.opf")).unwrap();
    assert!(opf.contains("三体"));
    assert!(!opf.contains("朝花夕拾"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn calibre_writer_title_sort_articles_and_pele_ascii() {
    let root = temp_calibre_library();
    let mut writer = LibraryWriter::create(&root).unwrap();
    let rings = writer
        .add(&draft("The Lord of the Rings", "J. R. R. Tolkien"))
        .unwrap();
    let sort: String = writer
        .connection()
        .query_row(
            "SELECT sort FROM books WHERE id = ?1",
            rusqlite::params![rings.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(sort, "Lord of the Rings, The");

    let pele = writer.add(&draft("Pelé", "Author")).unwrap();
    assert!(pele.relative_path.contains("Pele"));
    assert!(pele.relative_path.is_ascii());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn calibre_writer_requires_the_version_28_catalog() {
    let root = temp_calibre_library();
    let db = root.join("metadata.db");
    fs::create_dir_all(&root).unwrap();
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch("PRAGMA user_version = 28;").unwrap();
    drop(conn);
    let before = fs::metadata(&db).unwrap().len();
    assert!(matches!(
        LibraryWriter::open(&root),
        Err(WriteError::WrongVersion)
    ));
    assert_eq!(fs::metadata(&db).unwrap().len(), before);

    let partial = temp_calibre_library();
    fs::create_dir_all(&partial).unwrap();
    let partial_db = partial.join("metadata.db");
    let partial_conn = Connection::open(&partial_db).unwrap();
    partial_conn
        .execute_batch(
            "CREATE TABLE books (id INTEGER PRIMARY KEY, title TEXT NOT NULL);
             CREATE TABLE authors (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
             PRAGMA user_version = 28;",
        )
        .unwrap();
    drop(partial_conn);
    let partial_len = fs::metadata(&partial_db).unwrap().len();
    assert!(matches!(
        LibraryWriter::open(&partial),
        Err(WriteError::WrongVersion)
    ));
    assert_eq!(fs::metadata(&partial_db).unwrap().len(), partial_len);
    let _ = fs::remove_dir_all(&partial);

    let _ = fs::remove_dir_all(&root);
    let writer = LibraryWriter::create(&root).unwrap();
    let version: i32 = writer
        .connection()
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, USER_VERSION);
    let application_id: i32 = writer
        .connection()
        .query_row("PRAGMA application_id", [], |row| row.get(0))
        .unwrap();
    assert_eq!(application_id, 0x6361_6c69);
    let mut stmt = writer
        .connection()
        .prepare("SELECT name FROM sqlite_master")
        .unwrap();
    let names: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    drop(stmt);
    for required in CATALOG_OBJECTS {
        assert!(
            names.iter().any(|name| name == required),
            "{required} missing from {names:?}"
        );
    }
    drop(writer);
    let opened = fs::metadata(&db).unwrap().len();
    LibraryWriter::open(&root).unwrap();
    assert_eq!(fs::metadata(&db).unwrap().len(), opened);
    assert!(matches!(
        LibraryWriter::create(&root),
        Err(WriteError::AlreadyExists)
    ));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn calibre_writer_reuses_one_author_row() {
    let root = temp_calibre_library();
    let mut writer = LibraryWriter::create(&root).unwrap();
    let first = writer.add(&draft("三体", "刘慈欣")).unwrap();
    let second = writer.add(&draft("朝花夕拾", "刘慈欣")).unwrap();
    assert_ne!(first.id, second.id);
    let authors: i64 = writer
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM authors WHERE name = '刘慈欣'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(authors, 1);
    let linked: i64 = writer
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM books_authors_link WHERE author = (
                SELECT id FROM authors WHERE name = '刘慈欣'
             )",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(linked, 2);
    writer
        .add(&BookDraft {
            title: "Dune".into(),
            authors: vec!["Herbert, Frank".into()],
            file: None,
        })
        .unwrap();
    writer
        .add(&BookDraft {
            title: "Dune Messiah".into(),
            authors: vec!["Herbert, Frank".into()],
            file: None,
        })
        .unwrap();
    let stored_name: String = writer
        .connection()
        .query_row(
            "SELECT name FROM authors WHERE name = 'Herbert| Frank'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored_name, "Herbert| Frank");
    let herbert: i64 = writer
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM authors WHERE name = 'Herbert| Frank'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(herbert, 1);
    writer
        .add(&BookDraft {
            title: "Emma".into(),
            authors: vec!["austen, jane".into()],
            file: None,
        })
        .unwrap();
    writer
        .add(&BookDraft {
            title: "Pride and Prejudice".into(),
            authors: vec!["Austen, Jane".into()],
            file: None,
        })
        .unwrap();
    let austen: i64 = writer
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM authors WHERE name = 'Austen| Jane'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(austen, 1);
    let stored_case: String = writer
        .connection()
        .query_row(
            "SELECT name FROM authors WHERE name = 'Austen| Jane'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored_case, "austen| jane");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn calibre_writer_placeholder_only_on_a_library_it_created() {
    let root = temp_calibre_library();
    let mut created = LibraryWriter::create(&root).unwrap();
    let stored = created.add(&draft("三体", "刘慈欣")).unwrap();
    let created_file = file_with_extension(&root.join(&stored.relative_path), "epub");
    assert_eq!(fs::read(&created_file).unwrap(), b"PK\x03\x04fixture");

    let supplied = created
        .add(&BookDraft {
            title: "Notes".into(),
            authors: vec!["刘慈欣".into()],
            file: Some(BookFile {
                format: "PDF".into(),
                bytes: b"%PDF-test".to_vec(),
            }),
        })
        .unwrap();
    let pdf = file_with_extension(&root.join(&supplied.relative_path), "pdf");
    assert_eq!(fs::read(pdf).unwrap(), b"%PDF-test");
    assert!(root
        .join(&supplied.relative_path)
        .read_dir()
        .unwrap()
        .filter_map(|entry| entry.ok())
        .all(|entry| entry.path().extension().and_then(|ext| ext.to_str()) != Some("epub")));

    drop(created);
    let mut opened = LibraryWriter::open(&root).unwrap();
    let before = fs::read(&created_file).unwrap();
    let edited = opened
        .edit(stored.id, &draft("朝花夕拾", "刘慈欣"))
        .unwrap();
    let after = fs::read(file_with_extension(
        &root.join(&edited.relative_path),
        "epub",
    ))
    .unwrap();
    assert_eq!(after, before);

    let bare = opened.add(&draft("第二", "刘慈欣")).unwrap();
    let bare_dir = root.join(&bare.relative_path);
    assert!(bare_dir.join("metadata.opf").is_file());
    let leaked = bare_dir.read_dir().unwrap().any(|entry| {
        entry.ok().is_some_and(|entry| {
            fs::read(entry.path())
                .ok()
                .is_some_and(|bytes| bytes.starts_with(b"PK\x03\x04fixture"))
        })
    });
    assert!(!leaked);
    let data_rows: i64 = opened
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM data WHERE book = ?1",
            rusqlite::params![bare.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(data_rows, 0);
    let _ = fs::remove_dir_all(&root);
}
