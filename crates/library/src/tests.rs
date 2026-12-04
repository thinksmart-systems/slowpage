use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::calibre_schema::{CATALOG_OBJECTS, USER_VERSION};
use crate::calibre_write::{ascii_library_name, BookDraft, BookFile, LibraryWriter, WriteError};
use crate::fixture;
use crate::{
    dropped_open, file_uri_path, open, Availability, Catalog, Home, Import, ImportStep, Notice,
    OpenKind, OpenSurfaces, Scope, SourceName,
};

fn scope_dir(root: PathBuf, support: PathBuf) -> Scope {
    Scope {
        support,
        override_root: Some(root),
        remembered: None,
        home: Home::Closed,
    }
}

fn unique_tag() -> u64 {
    // Parallel tests share a process. A clock read can repeat, and the
    // second test then deletes the first test's open sqlite.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn temp_support() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "spike-library-support-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn temp_fixture() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "spike-library-fixture-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&dir);
    fixture::write_apple(&dir);
    dir
}

#[test]
fn committed_fixture_lists_six_titles() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/apple");
    if !root.join("BKLibrary-fixture.sqlite").is_file() {
        fixture::write_apple(&root);
    }
    let support = temp_support();
    let catalog = open(scope_dir(root, support));
    let titles: Vec<_> = catalog.books().iter().map(|book| book.title()).collect();
    assert!(titles.contains(&"Plain Essay"));
    assert!(titles.contains(&"Field Guide"));
    assert!(titles.contains(&"Folder Book"));
    assert!(titles.contains(&"Cloud Copy"));
    assert!(titles.contains(&"Store Sample"));
    assert!(titles.contains(&"Spoken Sample"));
    assert!(!titles.contains(&"Series Sample"));
    let tally = catalog.import_tally();
    assert_eq!(tally.ready, 3);
    assert_eq!(tally.store, 1);
    assert_eq!(tally.cloud, 1);
    assert!(catalog.settled());
}

#[test]
fn import_catalogues_one_book_per_step() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/apple");
    if !root.join("BKLibrary-fixture.sqlite").is_file() {
        fixture::write_apple(&root);
    }
    let support = temp_support();
    let mut import = Import::begin(scope_dir(root, support));
    let mut count = 0;
    loop {
        match import.step() {
            ImportStep::Book(book) => {
                count += 1;
                assert!(!book.title().is_empty());
                assert!(!Catalog::streaming(vec![book]).settled());
            }
            ImportStep::Finished(catalog) => {
                assert!(catalog.settled());
                assert_eq!(catalog.books().len(), count);
                assert_eq!(count, 6);
                assert_eq!(catalog.import_tally().ready, 3);
                break;
            }
        }
    }
}

#[test]
fn dropped_open_accepts_epub_pdf_and_exploded_dir() {
    let dir = std::env::temp_dir().join(format!(
        "spike-library-drop-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let epub = dir.join("Note Sheet.epub");
    fs::write(&epub, b"PK\x03\x04").unwrap();
    let cmd = dropped_open(&epub).unwrap();
    assert_eq!(cmd.kind(), OpenKind::EpubFile);
    assert_eq!(cmd.title(), "Note Sheet");
    let pdf = dir.join("Note Sheet.pdf");
    fs::write(&pdf, b"%PDF").unwrap();
    assert_eq!(dropped_open(&pdf).unwrap().kind(), OpenKind::Pdf);
    let exploded = dir.join("Loose Book");
    fs::create_dir_all(exploded.join("META-INF")).unwrap();
    fs::write(exploded.join("META-INF/container.xml"), b"<c/>").unwrap();
    let cmd = dropped_open(&exploded).unwrap();
    assert_eq!(cmd.kind(), OpenKind::EpubDir);
    assert_eq!(cmd.title(), "Loose Book");
    let placeholder = dir.join(".Cloud Copy.epub.icloud");
    fs::write(&placeholder, b"icloud").unwrap();
    assert!(dropped_open(&placeholder).is_none());
    let audio = dir.join("Spoken Sample.m4b");
    fs::write(&audio, b"audio").unwrap();
    assert!(dropped_open(&audio).is_none());
    assert!(dropped_open(&dir).is_none());
    let decoded = file_uri_path("file:///tmp/a%20b.epub").unwrap();
    assert_eq!(decoded, PathBuf::from("/tmp/a b.epub"));
    let local = file_uri_path("file://localhost/tmp/a.epub").unwrap();
    assert_eq!(local, PathBuf::from("/tmp/a.epub"));
    assert!(file_uri_path("https://example.com/a.epub").is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn closed_variants_have_no_open_command() {
    let dir = temp_fixture();
    let support = temp_support();
    let catalog = open(scope_dir(dir, support));
    for book in catalog.books() {
        let label = book.unavailable_label();
        if label.is_some() {
            assert!(book.open_command().is_none(), "{}", book.title());
        }
    }
    let store = catalog
        .books()
        .iter()
        .find(|book| book.title() == "Store Sample")
        .expect("store");
    assert_eq!(store.unavailable_label(), Some("Store"));
    let cloud = catalog
        .books()
        .iter()
        .find(|book| book.title() == "Cloud Copy")
        .expect("cloud");
    assert_eq!(cloud.unavailable_label(), Some("Not downloaded"));
}

#[test]
fn icloud_placeholder_through_symlinked_root_is_not_downloaded() {
    let real = std::env::temp_dir().join(format!(
        "spike-library-real-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let link = std::env::temp_dir().join(format!(
        "spike-library-link-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&real);
    let _ = fs::remove_file(&link);
    fixture::write_apple(&real);
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let support = temp_support();
    let catalog = open(scope_dir(link.clone(), support));
    let cloud = catalog
        .books()
        .iter()
        .find(|book| book.title() == "Cloud Copy")
        .expect("cloud");
    assert_eq!(cloud.unavailable_label(), Some("Not downloaded"));
    let _ = fs::remove_file(&link);
    let _ = fs::remove_dir_all(&real);
}

#[test]
fn ready_shapes_open() {
    let dir = temp_fixture();
    let support = temp_support();
    let catalog = open(scope_dir(dir, support));
    let essay = catalog
        .books()
        .iter()
        .find(|book| book.title() == "Plain Essay")
        .unwrap();
    let cmd = essay.open_command().unwrap();
    assert_eq!(cmd.kind().as_str(), "epub-file");
    let folder = catalog
        .books()
        .iter()
        .find(|book| book.title() == "Folder Book")
        .unwrap();
    assert_eq!(folder.open_command().unwrap().kind().as_str(), "epub-dir");
    let guide = catalog
        .books()
        .iter()
        .find(|book| book.title() == "Field Guide")
        .unwrap();
    assert_eq!(guide.open_command().unwrap().kind().as_str(), "pdf");
}

#[test]
fn snapshot_leaves_source_bytes_alone() {
    let dir = temp_fixture();
    let db = dir.join("BKLibrary-fixture.sqlite");
    let before = fs::read(&db).unwrap();
    let support = temp_support();
    let _ = open(scope_dir(dir, support));
    let after = fs::read(db).unwrap();
    assert_eq!(before, after);
}

#[test]
fn missing_store_id_column_is_unreadable() {
    let dir = std::env::temp_dir().join(format!("spike-library-no-store-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let db = dir.join("BKLibrary-fixture.sqlite");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TABLE ZBKLIBRARYASSET (ZASSETID TEXT, ZTITLE TEXT, ZAUTHOR TEXT, ZPATH TEXT, ZCONTENTTYPE INTEGER)",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ZBKLIBRARYASSET VALUES ('x', 'Plain Essay', '', 'Plain Essay.epub', 1)",
        [],
    )
    .unwrap();
    fs::write(dir.join("Plain Essay.epub"), b"epub").unwrap();
    let support = temp_support();
    let catalog = open(scope_dir(dir.clone(), support));
    assert_eq!(catalog.notice(), Some(Notice::Unreadable));
    assert!(catalog.books().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn disk_epub_wins_over_audiobook_hint() {
    let dir = temp_fixture();
    let support = temp_support();
    let db = dir.join("BKLibrary-fixture.sqlite");
    let conn = Connection::open(&db).unwrap();
    conn.execute(
        "UPDATE ZBKLIBRARYASSET SET ZCONTENTTYPE = 6 WHERE ZTITLE = 'Plain Essay'",
        [],
    )
    .unwrap();
    drop(conn);
    let catalog = open(scope_dir(dir, support));
    let essay = catalog
        .books()
        .iter()
        .find(|book| book.title() == "Plain Essay")
        .unwrap();
    assert!(essay.open_command().is_some());
}

#[test]
fn copy_failure_returns_notice_and_no_books() {
    let dir = temp_fixture();
    let support_file =
        std::env::temp_dir().join(format!("spike-library-support-file-{}", std::process::id()));
    let _ = fs::remove_file(&support_file);
    fs::write(&support_file, b"x").unwrap();
    let catalog = open(scope_dir(dir, support_file.clone()));
    assert_eq!(catalog.notice(), Some(Notice::CopyFailed));
    assert!(catalog.books().is_empty());
    let _ = fs::remove_file(support_file);
}

#[test]
fn path_outside_override_root_is_not_openable() {
    let dir = temp_fixture();
    let db = dir.join("BKLibrary-fixture.sqlite");
    let conn = Connection::open(&db).unwrap();
    conn.execute(
        "INSERT INTO ZBKLIBRARYASSET (ZASSETID, ZTITLE, ZAUTHOR, ZPATH, ZSTOREID, ZCONTENTTYPE) VALUES ('escape', 'Escape Volume', '', '/etc/passwd', '', 3)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ZBKLIBRARYASSET (ZASSETID, ZTITLE, ZAUTHOR, ZPATH, ZSTOREID, ZCONTENTTYPE) VALUES ('dotdot', 'Dot Dot Volume', '', 'missing/../../outside.epub', '', 1)",
        [],
    )
    .unwrap();
    drop(conn);
    let support = temp_support();
    let catalog = open(scope_dir(dir, support));
    let escape = catalog
        .books()
        .iter()
        .find(|book| book.title() == "Escape Volume")
        .unwrap();
    assert!(escape.open_command().is_none());
    let dotted = catalog
        .books()
        .iter()
        .find(|book| book.title() == "Dot Dot Volume")
        .unwrap();
    assert!(dotted.open_command().is_none());
}

#[test]
fn home_closed_without_override_reads_nothing() {
    let support = temp_support();
    let catalog = open(Scope {
        support,
        override_root: None,
        remembered: None,
        home: Home::Closed,
    });
    assert!(catalog.books().is_empty());
    assert!(catalog.notice().is_none());
}

#[test]
fn calibre_fixture_lists_title_author_and_cover() {
    let dir = std::env::temp_dir().join(format!("spike-calibre-fixture-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fixture::write_calibre(&dir);
    let support = temp_support();
    let catalog = open(scope_dir(dir.clone(), support.clone()));
    let book = catalog
        .books()
        .iter()
        .find(|book| book.title() == "Harbor Notes")
        .expect("harbor");
    assert_eq!(book.author(), Some("Fixture Author"));
    assert_eq!(book.source().label(), "calibre");
    let cover = fs::read(book.cover().expect("cover").as_path()).unwrap();
    assert!(cover.starts_with(b"\x89PNG"));
    let width = u32::from_be_bytes(cover[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(cover[20..24].try_into().unwrap());
    assert_eq!((width, height), (80, 120));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn admit_keeps_the_other_source_and_a_second_import_refreshes_one() {
    let apple_dir = std::env::temp_dir().join(format!("spike-admit-apple-{}", std::process::id()));
    let calibre_dir =
        std::env::temp_dir().join(format!("spike-admit-calibre-{}", std::process::id()));
    let _ = fs::remove_dir_all(&apple_dir);
    let _ = fs::remove_dir_all(&calibre_dir);
    fixture::write_apple(&apple_dir);
    fixture::write_calibre(&calibre_dir);
    let support = temp_support();
    let apple = open(scope_dir(apple_dir, support.clone()));
    let calibre = open(scope_dir(calibre_dir, support));
    let union = apple.admit(SourceName::Calibre, calibre);
    assert!(union
        .books()
        .iter()
        .any(|book| book.title() == "Plain Essay"));
    assert!(union
        .books()
        .iter()
        .any(|book| book.title() == "Harbor Notes" && book.source().label() == "calibre"));
    let refreshed = union.admit(SourceName::Calibre, Catalog::from_parts(Vec::new(), None));
    assert!(refreshed
        .books()
        .iter()
        .any(|book| book.title() == "Plain Essay"));
    assert!(!refreshed
        .books()
        .iter()
        .any(|book| book.title() == "Harbor Notes"));
}

#[test]
fn an_epub_cover_comes_from_the_package_not_a_one_pixel_sibling() {
    let dir = std::env::temp_dir().join(format!("spike-cover-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fixture::write_apple(&dir);
    let support = temp_support();
    let catalog = open(scope_dir(dir, support));
    let essay = catalog
        .books()
        .iter()
        .find(|book| book.title() == "Plain Essay")
        .unwrap();
    let bytes = fs::read(essay.cover().unwrap().as_path()).unwrap();
    assert!(bytes.starts_with(b"\x89PNG"));
    assert!(bytes.len() > 69);
    let guide = catalog
        .books()
        .iter()
        .find(|book| book.title() == "Field Guide")
        .unwrap();
    assert!(guide.cover().is_none());
    assert_eq!(guide.open_command().unwrap().kind(), OpenKind::Pdf);
}

#[test]
fn override_metadata_db_selects_calibre_not_apple() {
    let dir = std::env::temp_dir().join(format!("spike-calibre-only-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fixture::write_calibre(&dir);
    let support = temp_support();
    let catalog = open(scope_dir(dir, support));
    assert!(catalog
        .books()
        .iter()
        .any(|book| book.title() == "Harbor Notes"));
    assert!(!catalog
        .books()
        .iter()
        .any(|book| book.title() == "Plain Essay"));
}

#[test]
fn a_missing_apple_library_does_not_import_calibre() {
    let home = std::env::temp_dir().join(format!("spike-home-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(&home).unwrap();
    let calibre = home.join("Calibre Library");
    fixture::write_calibre(&calibre);
    let support = temp_support();
    let missing = open(Scope {
        support: support.clone(),
        override_root: None,
        remembered: None,
        home: Home::Open(home.clone()),
    });
    assert_eq!(missing.notice(), Some(Notice::NoLibrary));
    assert!(missing.books().is_empty());
    let imported = open(scope_dir(calibre, temp_support()));
    let union = missing.admit(SourceName::Calibre, imported);
    let harbor: Vec<_> = union
        .books()
        .iter()
        .filter(|book| book.title() == "Harbor Notes")
        .collect();
    assert_eq!(harbor.len(), 1);
    assert_eq!(harbor[0].source().label(), "calibre");
    assert!(!union
        .books()
        .iter()
        .any(|book| book.source().label() == "Apple Books"));
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn permission_denied_on_apple_does_not_list_calibre_in_same_tree() {
    let home = std::env::temp_dir().join(format!("spike-perm-home-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(&home).unwrap();
    let apple_dir = home.join("Library/Containers/com.apple.iBooksX/Data/Documents/BKLibrary");
    fs::create_dir_all(&apple_dir).unwrap();
    let calibre = home.join("Calibre Library");
    fixture::write_calibre(&calibre);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::metadata(&apple_dir)
            .map(|meta| meta.permissions().mode() & 0o222 == 0)
            .unwrap_or(true)
        {
            let mut perms = fs::metadata(&apple_dir).unwrap().permissions();
            perms.set_mode(0o000);
            fs::set_permissions(&apple_dir, perms).unwrap();
            let support = temp_support();
            let catalog = open(Scope {
                support,
                override_root: None,
                remembered: None,
                home: Home::Open(home.clone()),
            });
            assert_eq!(catalog.notice(), Some(Notice::PermissionDenied));
            assert!(!catalog
                .books()
                .iter()
                .any(|book| book.title() == "Harbor Notes"));
            let mut perms = fs::metadata(&apple_dir).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&apple_dir, perms).unwrap();
        }
    }
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn switching_epub_and_pdf_drops_the_other_surface() {
    let epub = OpenSurfaces::closed().open(OpenKind::EpubFile, 1);
    assert!(epub.web);
    assert!(!epub.pdf);
    let pdf = epub.open(OpenKind::Pdf, 4);
    assert!(!pdf.web);
    assert!(pdf.pdf);
    assert_eq!(pdf.page, 4);
    let back = pdf.open(OpenKind::EpubDir, 0);
    assert!(back.web);
    assert!(!back.pdf);
    assert_eq!(back.page, 1);
    let again = back.open(OpenKind::Pdf, 1);
    assert!(!again.web);
    assert!(again.pdf);
}

#[test]
fn form_fixture_loads_twelve_original_plates() {
    let root = std::env::temp_dir().join(format!(
        "spike-form-fixture-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&root);
    let libs = fixture::write_form(&root);
    let support = temp_support();
    let apple = open(scope_dir(libs.apple, support.clone()));
    let calibre = open(scope_dir(libs.calibre, support.clone()));
    let folder = open(scope_dir(libs.folder, support));
    assert_eq!(apple.books().len(), 5);
    assert_eq!(calibre.books().len(), 6);
    assert_eq!(folder.books().len(), 1);
    let pdf = calibre
        .books()
        .iter()
        .filter(|book| {
            book.open_command()
                .is_some_and(|command| command.kind() == OpenKind::Pdf)
        })
        .count();
    assert_eq!(pdf, 1);
    let pride = apple
        .books()
        .iter()
        .find(|book| book.title() == "Pride and Prejudice")
        .expect("Pride");
    let pride_bytes = fs::read(pride.cover().expect("plate").as_path()).unwrap();
    assert_eq!(crate::plate_color(&pride_bytes), Some(0x7D8C6A));
    assert_eq!(crate::png_center_rgb(&pride_bytes), Some(0x7D8C6A));
    assert!(calibre.books().iter().any(|book| book.title() == "三体"));
    assert!(folder.books().iter().any(|book| book.title() == "人间词话"));
    let combined = apple
        .admit(SourceName::Calibre, calibre)
        .admit(SourceName::Folder("~/Books".into()), folder);
    assert_eq!(combined.books().len(), 12);
    let labels: Vec<&str> = combined
        .books()
        .iter()
        .map(|book| book.source().label())
        .collect();
    assert!(labels.contains(&"Apple Books"));
    assert!(labels.contains(&"calibre"));
    assert!(labels.contains(&"~/Books"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn apple_and_calibre_keep_distinct_ids_and_every_title() {
    let root = std::env::temp_dir().join(format!(
        "spike-source-ids-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&root);
    let apple_dir = root.join("apple");
    let calibre_dir = root.join("calibre");
    fixture::write_apple(&apple_dir);
    fixture::write_calibre(&calibre_dir);
    let support = temp_support();
    let apple = open(scope_dir(apple_dir, support.clone()));
    let calibre = open(scope_dir(calibre_dir, support));
    let combined = apple.admit(SourceName::Calibre, calibre);
    let mut ids = HashSet::new();
    let mut covers = HashSet::new();
    let mut titles = HashSet::new();
    for book in combined.books() {
        assert!(
            ids.insert(format!("{:?}", book.id())),
            "duplicate id {}",
            book.title()
        );
        titles.insert(book.title().to_string());
        if let Some(cover) = book.cover() {
            let name = cover.as_path().file_name().unwrap().to_owned();
            assert!(covers.insert(name), "duplicate cover for {}", book.title());
        }
    }
    for title in ["Plain Essay", "Field Guide", "Folder Book", "Harbor Notes"] {
        assert!(titles.contains(title), "{title}");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn home_layout_opens_a_second_root_file_and_a_file_url() {
    let home = std::env::temp_dir().join(format!(
        "spike-home-layout-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&home);
    let library = home.join("Library/Containers/com.apple.iBooksX/Data/Documents/BKLibrary");
    let icloud = home.join("Library/Mobile Documents/iCloud~com~apple~iBooks/Documents");
    let books =
        home.join("Library/Containers/com.apple.BKAgentService/Data/Documents/iBooks/Books");
    fs::create_dir_all(&library).unwrap();
    fs::create_dir_all(&icloud).unwrap();
    fs::create_dir_all(&books).unwrap();

    let flat = std::env::temp_dir().join(format!(
        "spike-home-flat-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&flat);
    fixture::write_apple(&flat);
    fs::copy(
        flat.join("Plain Essay.epub"),
        icloud.join("Plain Essay.epub"),
    )
    .unwrap();
    fs::copy(flat.join("Field Guide.pdf"), books.join("Field Guide.pdf")).unwrap();
    fs::copy(
        flat.join("Spoken Sample.m4b"),
        books.join("Spoken Sample.m4b"),
    )
    .unwrap();
    fs::write(
        icloud.join(".Cloud Copy.epub.icloud"),
        b"icloud-placeholder",
    )
    .unwrap();

    let older = library.join("BKLibrary-older.sqlite");
    let newer = library.join("BKLibrary-newer.sqlite");
    let conn = Connection::open(&older).unwrap();
    conn.execute_batch(
        "CREATE TABLE ZBKLIBRARYASSET (ZASSETID TEXT, ZTITLE TEXT, ZAUTHOR TEXT, ZPATH TEXT, ZSTOREID TEXT, ZCONTENTTYPE INTEGER)",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ZBKLIBRARYASSET VALUES ('old', 'Old Library', '', 'Old Library.epub', '', 1)",
        [],
    )
    .unwrap();
    drop(conn);
    std::thread::sleep(std::time::Duration::from_millis(20));

    let held = Connection::open(&newer).unwrap();
    held.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE ZBKLIBRARYASSET (
            ZASSETID TEXT, ZTITLE TEXT, ZAUTHOR TEXT, ZPATH TEXT, ZSTOREID TEXT, ZCONTENTTYPE INTEGER
         );",
    )
    .unwrap();
    let insert = |id: &str, title: &str, path: &str, store: &str, kind: i64| {
        held.execute(
            "INSERT INTO ZBKLIBRARYASSET VALUES (?1, ?2, '', ?3, ?4, ?5)",
            rusqlite::params![id, title, path, store, kind],
        )
        .unwrap();
    };
    insert(
        "essay-1",
        "Plain Essay",
        icloud.join("Plain Essay.epub").to_str().unwrap(),
        "",
        1,
    );
    insert(
        "guide-1",
        "Field Guide",
        books.join("Field Guide.pdf").to_str().unwrap(),
        "",
        3,
    );
    insert(
        "cloud-1",
        "Cloud Copy",
        icloud.join("Cloud Copy.epub").to_str().unwrap(),
        "",
        1,
    );
    insert(
        "store-1",
        "Store Sample",
        books.join("Store Sample.epub").to_str().unwrap(),
        "1234567890",
        1,
    );
    insert(
        "spoken-1",
        "Spoken Sample",
        books.join("Spoken Sample.m4b").to_str().unwrap(),
        "",
        6,
    );
    insert(
        "series-1",
        "Series Sample",
        books.join("Series Sample.epub").to_str().unwrap(),
        "",
        5,
    );
    insert("local-1", "Local Only", "Local Only.epub", "", 1);
    fs::write(books.join("Local Only.epub"), b"PK\x03\x04local").unwrap();
    let file_url = books
        .join("File Url.epub")
        .display()
        .to_string()
        .replace(' ', "%20");
    insert("file-1", "File Url", &format!("file://{file_url}"), "", 1);
    fs::write(books.join("File Url.epub"), b"PK\x03\x04file").unwrap();
    held.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    insert(
        "wal-1",
        "Wal Only",
        books.join("Wal Only.epub").to_str().unwrap(),
        "",
        1,
    );
    fs::write(books.join("Wal Only.epub"), b"PK\x03\x04wal").unwrap();
    insert("escape-1", "Escape Url", "file:///etc/passwd", "", 1);
    insert(
        "dot-1",
        "Dot Dot Volume",
        "missing/../../outside.epub",
        "",
        1,
    );
    fs::write(home.join("outside.epub"), b"PK\x03\x04out").unwrap();

    let before = fs::read(&newer).unwrap();
    let catalog = open(Scope {
        support: temp_support(),
        override_root: None,
        remembered: None,
        home: Home::Open(home.clone()),
    });
    let again = open(Scope {
        support: temp_support(),
        override_root: None,
        remembered: None,
        home: Home::Open(home.clone()),
    });
    assert_eq!(fs::read(&newer).unwrap(), before);
    drop(held);

    let book = |title: &str| {
        catalog
            .books()
            .iter()
            .find(|book| book.title() == title)
            .unwrap_or_else(|| panic!("missing {title}"))
    };
    let opened = |title: &str| {
        book(title)
            .open_command()
            .expect(title)
            .path()
            .as_path()
            .to_path_buf()
    };
    assert_eq!(opened("Plain Essay"), icloud.join("Plain Essay.epub"));
    assert_eq!(
        book("Plain Essay").open_command().unwrap().kind(),
        OpenKind::EpubFile
    );
    assert_eq!(opened("Field Guide"), books.join("Field Guide.pdf"));
    assert_eq!(
        book("Field Guide").open_command().unwrap().kind(),
        OpenKind::Pdf
    );
    assert_eq!(opened("Local Only"), books.join("Local Only.epub"));
    assert_eq!(opened("File Url"), books.join("File Url.epub"));
    assert_eq!(opened("Wal Only"), books.join("Wal Only.epub"));
    assert!(book("Cloud Copy").open_command().is_none());
    assert_eq!(
        book("Cloud Copy").unavailable_label(),
        Some("Not downloaded")
    );
    assert!(book("Store Sample").open_command().is_none());
    assert_eq!(book("Store Sample").unavailable_label(), Some("Store"));
    assert!(!books.join("Store Sample.epub").exists());
    assert!(book("Spoken Sample").open_command().is_none());
    assert_eq!(book("Spoken Sample").unavailable_label(), Some("Audiobook"));
    assert!(book("Escape Url").open_command().is_none());
    assert!(book("Dot Dot Volume").open_command().is_none());
    assert!(catalog
        .books()
        .iter()
        .all(|book| book.title() != "Old Library"));
    assert!(catalog
        .books()
        .iter()
        .all(|book| book.title() != "Series Sample"));
    let again_open: Vec<_> = again
        .books()
        .iter()
        .map(|book| (book.title().to_string(), book.open_command().is_some()))
        .collect();
    let first_open: Vec<_> = catalog
        .books()
        .iter()
        .map(|book| (book.title().to_string(), book.open_command().is_some()))
        .collect();
    assert_eq!(first_open, again_open);
    let _ = fs::remove_dir_all(&home);
    let _ = fs::remove_dir_all(&flat);
}

#[test]
fn cloud_and_series_rows_do_not_look_like_missing_files() {
    let root = std::env::temp_dir().join(format!(
        "spike-apple-state-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("Local.epub"), b"PK\x03\x04local").unwrap();
    fs::write(root.join("Kept.epub"), b"PK\x03\x04kept").unwrap();
    fs::write(root.join("Fetched.epub"), b"PK\x03\x04fetched").unwrap();
    let db = root.join("BKLibrary-state.sqlite");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TABLE ZBKLIBRARYASSET (
            ZASSETID TEXT, ZTITLE TEXT, ZAUTHOR TEXT, ZPATH TEXT,
            ZSTOREID TEXT, ZCONTENTTYPE INTEGER, ZSTATE INTEGER
        )",
    )
    .unwrap();
    let insert = |id: &str, title: &str, path: &str, store: &str, kind: i64, state: i64| {
        conn.execute(
            "INSERT INTO ZBKLIBRARYASSET VALUES (?1, ?2, '', ?3, ?4, ?5, ?6)",
            rusqlite::params![id, title, path, store, kind, state],
        )
        .unwrap();
    };
    insert("local", "Local Book", "Local.epub", "", 1, 1);
    insert("fetched", "Fetched Cloud", "Fetched.epub", "", 1, 3);
    insert("cloud", "Cloud Book", "Cloud.epub", "", 1, 3);
    insert("sample", "Cloud Sample", "", "", 1, 6);
    insert("series", "Unowned Series", "Series.epub", "", 1, 5);
    insert("kept", "Kept Series", "Kept.epub", "", 1, 5);
    insert("store", "Store Sample", "Store.epub", "123", 1, 1);
    insert("spoken", "Spoken Sample", "Spoken.m4b", "", 6, 1);
    fs::write(root.join("Spoken.m4b"), b"spoken").unwrap();
    drop(conn);
    let before = fs::read(&db).unwrap();
    let catalog = open(scope_dir(root.clone(), temp_support()));
    assert_eq!(fs::read(&db).unwrap(), before);
    let book = |title: &str| {
        catalog
            .books()
            .iter()
            .find(|book| book.title() == title)
            .unwrap_or_else(|| panic!("missing {title}"))
    };
    assert_eq!(
        book("Local Book").open_command().unwrap().path().as_path(),
        root.join("Local.epub")
    );
    assert_eq!(
        book("Fetched Cloud")
            .open_command()
            .unwrap()
            .path()
            .as_path(),
        root.join("Fetched.epub")
    );
    assert_eq!(
        book("Kept Series").open_command().unwrap().path().as_path(),
        root.join("Kept.epub")
    );
    assert!(book("Cloud Book").open_command().is_none());
    assert_eq!(
        book("Cloud Book").unavailable_label(),
        Some("Not downloaded")
    );
    assert!(book("Cloud Sample").open_command().is_none());
    assert_eq!(
        book("Cloud Sample").unavailable_label(),
        Some("Not downloaded")
    );
    assert!(catalog
        .books()
        .iter()
        .all(|book| book.title() != "Unowned Series"));
    assert!(book("Store Sample").open_command().is_none());
    assert_eq!(book("Store Sample").unavailable_label(), Some("Store"));
    assert!(!root.join("Store.epub").exists());
    assert!(book("Spoken Sample").open_command().is_none());
    assert_eq!(book("Spoken Sample").unavailable_label(), Some("Audiobook"));
    let again = open(scope_dir(root.clone(), temp_support()));
    assert_eq!(
        catalog
            .books()
            .iter()
            .map(|book| (book.title().to_string(), book.unavailable_label()))
            .collect::<Vec<_>>(),
        again
            .books()
            .iter()
            .map(|book| (book.title().to_string(), book.unavailable_label()))
            .collect::<Vec<_>>()
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_local_copy_opens_when_icloud_only_has_the_placeholder() {
    let home = std::env::temp_dir().join(format!(
        "spike-local-copy-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&home);
    let library = home.join("Library/Containers/com.apple.iBooksX/Data/Documents/BKLibrary");
    let icloud = home.join("Library/Mobile Documents/iCloud~com~apple~iBooks/Documents");
    let books =
        home.join("Library/Containers/com.apple.BKAgentService/Data/Documents/iBooks/Books");
    fs::create_dir_all(&library).unwrap();
    fs::create_dir_all(&icloud).unwrap();
    fs::create_dir_all(&books).unwrap();
    fs::write(icloud.join(".Same Name.epub.icloud"), b"placeholder").unwrap();
    fs::write(books.join("Same Name.epub"), b"PK\x03\x04local").unwrap();
    fs::write(icloud.join("Cloud Name.epub"), b"PK\x03\x04cloud").unwrap();
    fs::write(icloud.join(".Only Cloud.epub.icloud"), b"placeholder").unwrap();

    let db = library.join("BKLibrary-local.sqlite");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TABLE ZBKLIBRARYASSET (
            ZASSETID TEXT, ZTITLE TEXT, ZAUTHOR TEXT, ZPATH TEXT, ZSTOREID TEXT, ZCONTENTTYPE INTEGER
        )",
    )
    .unwrap();
    let insert = |id: &str, title: &str, path: &str, store: &str, kind: i64| {
        conn.execute(
            "INSERT INTO ZBKLIBRARYASSET VALUES (?1, ?2, '', ?3, ?4, ?5)",
            rusqlite::params![id, title, path, store, kind],
        )
        .unwrap();
    };
    insert("same", "Same Name", "Same Name.epub", "", 1);
    insert("cloud", "Cloud Name", "Cloud Name.epub", "", 1);
    insert("only", "Only Cloud", "Only Cloud.epub", "", 1);
    insert("store", "Store Sample", "Store Sample.epub", "123", 1);
    drop(conn);

    let before = fs::read(&db).unwrap();
    let scope = |support| Scope {
        support,
        override_root: None,
        remembered: None,
        home: Home::Open(home.clone()),
    };
    let catalog = open(scope(temp_support()));
    assert_eq!(fs::read(&db).unwrap(), before);
    let book = |title: &str| {
        catalog
            .books()
            .iter()
            .find(|book| book.title() == title)
            .unwrap_or_else(|| panic!("missing {title}"))
    };
    assert_eq!(
        book("Same Name").open_command().unwrap().path().as_path(),
        books.join("Same Name.epub")
    );
    assert_eq!(
        book("Cloud Name").open_command().unwrap().path().as_path(),
        icloud.join("Cloud Name.epub")
    );
    assert!(book("Only Cloud").open_command().is_none());
    assert_eq!(
        book("Only Cloud").unavailable_label(),
        Some("Not downloaded")
    );
    assert!(book("Store Sample").open_command().is_none());
    assert_eq!(book("Store Sample").unavailable_label(), Some("Store"));
    assert!(!books.join("Store Sample.epub").exists());
    assert!(!icloud.join("Store Sample.epub").exists());
    let again = open(scope(temp_support()));
    assert_eq!(
        catalog
            .books()
            .iter()
            .map(|book| (book.title().to_string(), book.open_command().is_some()))
            .collect::<Vec<_>>(),
        again
            .books()
            .iter()
            .map(|book| (book.title().to_string(), book.open_command().is_some()))
            .collect::<Vec<_>>()
    );
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn store_variant_has_no_path_field() {
    fn assert_store() {
        let _ = Availability::Store;
    }
    assert_store();
}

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
