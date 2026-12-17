//! The last complete source is independent of the settings and of in-flight rows.
//! Only stat the source on a warm start. Never descend into an iCloud package.
use super::{apple::AppleBooks, disk, Book, Catalog, Scope, SourceName};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: SystemTime,
    placeholder: bool,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = path.metadata().ok()?;
    Some(Stamp {
        len: meta.len(),
        modified: meta.modified().ok()?,
        placeholder: disk::dataless(&meta),
    })
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Revision {
    database: PathBuf,
    main: Stamp,
    wal: Option<Stamp>,
    roots: Vec<Option<Stamp>>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    source: SourceName,
    roots: Vec<PathBuf>,
    revision: Revision,
    books: Vec<Book>,
    files: Vec<Option<Stamp>>,
}

pub struct SourceCache {
    source: SourceName,
    scope: Scope,
    roots: Vec<PathBuf>,
    path: PathBuf,
    before: Option<Revision>,
}

impl SourceCache {
    pub fn new(scope: Scope, source: SourceName) -> Option<Self> {
        let roots = match &source {
            SourceName::AppleBooks => AppleBooks::new(scope.clone()).layout().ok()?.1,
            _ => vec![scope.override_root.clone()?],
        };
        let key = source
            .label()
            .as_bytes()
            .iter()
            .fold(0xcbf29ce484222325_u64, |hash, byte| {
                (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
            });
        let path = scope
            .support
            .join("catalogs")
            .join(format!("{key:016x}.json"));
        let mut cache = Self {
            source,
            scope,
            roots,
            path,
            before: None,
        };
        cache.before = cache.revision();
        Some(cache)
    }

    fn revision(&self) -> Option<Revision> {
        let database = match self.source {
            SourceName::AppleBooks => {
                let (dir, _) = AppleBooks::new(self.scope.clone()).layout().ok()?;
                AppleBooks::pick_sqlite(&dir).ok()?
            }
            SourceName::Calibre => self.roots[0].join("metadata.db"),
            SourceName::Folder(_) => self.roots[0].clone(),
        };
        let mut wal = database.as_os_str().to_owned();
        wal.push("-wal");
        Some(Revision {
            main: stamp(&database)?,
            wal: stamp(Path::new(&wal)),
            database,
            roots: self.roots.iter().map(|p| stamp(p)).collect(),
        })
    }

    fn files(&self, books: &[Book]) -> Option<Vec<Option<Stamp>>> {
        let covers = self.scope.support.join("covers");
        let mut files = Vec::with_capacity(books.len());
        for book in books {
            if book.source != self.source || book.id.as_str().contains('/') {
                return None;
            }
            if let Some(cover) = &book.cover {
                let path = cover.as_path();
                if path.parent() != Some(&covers)
                    || !disk::under_roots(path, std::slice::from_ref(&covers))
                    || !path.is_file()
                {
                    return None;
                }
                if let Some(command) = book.open_command() {
                    if book.is_pdf()
                        && !path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with("pdf960-"))
                        && crate::cover::sibling(command.path().as_path()).is_none()
                    {
                        return None;
                    }
                }
            }
            let file = if let Some(command) = book.open_command() {
                let path = command.path().as_path();
                if !disk::under_roots(path, &self.roots) {
                    return None;
                }
                let file = stamp(path)?;
                if file.placeholder {
                    return None;
                }
                Some(file)
            } else if let Some(cloud) = &book.cloud {
                if cloud.roots != self.roots || !disk::under_roots(&cloud.path, &self.roots) {
                    return None;
                }
                let file = stamp(&cloud.path);
                if file.as_ref().is_some_and(|m| !m.placeholder) {
                    return None;
                }
                file
            } else {
                None
            };
            files.push(file);
        }
        Some(files)
    }

    /// A stale snapshot can still be displayed while reconciling the database.
    pub fn restore(&self) -> Option<(Catalog, bool)> {
        let mut saved: Saved = serde_json::from_slice(&fs::read(&self.path).ok()?).ok()?;
        if saved.version != VERSION || saved.source != self.source || saved.roots != self.roots {
            return None;
        }
        let files = self.files(&saved.books)?;
        let untracked_local = saved
            .books
            .iter()
            .any(|b| matches!(b.availability, crate::Availability::Unreadable(_)));
        let fresh = !untracked_local
            && self.before.as_ref() == Some(&saved.revision)
            && files == saved.files;
        for book in &mut saved.books {
            if book.is_cloud() && book.cover.is_none() {
                book.cover = crate::cover::cloud_cover(&self.scope, &book.id);
            }
        }
        Some((Catalog::from_parts(saved.books, None), fresh))
    }

    /// Commit only a settled scan of the same generation. A cancelled or failed
    /// refresh, or a writer changing the database during import, cannot replace it.
    pub fn commit(&self, catalog: &Catalog) -> io::Result<bool> {
        if !catalog.settled() || catalog.notice().is_some() {
            return Ok(false);
        }
        let Some(revision) = self.revision() else {
            return Ok(false);
        };
        if self.before.as_ref() != Some(&revision) {
            return Ok(false);
        }
        let books: Vec<_> = catalog
            .books()
            .iter()
            .filter(|b| b.source == self.source)
            .cloned()
            .collect();
        let Some(files) = self.files(&books) else {
            return Ok(false);
        };
        let saved = Saved {
            version: VERSION,
            source: self.source.clone(),
            roots: self.roots.clone(),
            revision,
            books,
            files,
        };
        let bytes = serde_json::to_vec(&saved)?;
        fs::create_dir_all(self.scope.support.join("catalogs"))?;
        let tmp = self.path.with_extension(uuid::Uuid::new_v4().to_string());
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut file = opts.open(&tmp)?;
        let result = file
            .write_all(&bytes)
            .and_then(|_| file.sync_all())
            .and_then(|_| fs::rename(&tmp, &self.path));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result.map(|_| true)
    }
}

#[test]
fn reopen_only_reuses_the_last_complete_unchanged_library() {
    let root = tempfile::tempdir().expect("source");
    let support = tempfile::tempdir().expect("support");
    super::fixture::write_apple(root.path());
    let scope = Scope {
        override_root: Some(root.path().into()),
        support: support.path().into(),
        remembered: None,
        home: super::Home::Closed,
    };
    let cache = || SourceCache::new(scope.clone(), SourceName::AppleBooks).expect("scope");
    let first = cache();
    assert!(first.restore().is_none());
    let catalog = super::open(scope.clone());
    assert!(first.commit(&catalog).expect("commit"));
    assert!(!first.commit(&Catalog::streaming(vec![])).expect("partial"));
    assert!(!first
        .commit(&Catalog::from_parts(
            vec![],
            Some(super::Notice::PermissionDenied)
        ))
        .expect("denied"));
    assert_eq!(cache().restore(), Some((catalog.clone(), true)));
    let db = AppleBooks::pick_sqlite(root.path()).expect("database");
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    fs::write(&wal, b"change").expect("wal");
    assert!(!first.commit(&catalog).expect("concurrent change"));
    assert_eq!(cache().restore(), Some((catalog, false)));
    fs::copy(
        root.path().join("Plain Essay.epub"),
        root.path().join("Cloud Copy.epub"),
    )
    .expect("download");
    assert!(cache().restore().is_none());
    fs::write(&first.path, b"{").expect("damage");
    assert!(cache().restore().is_none());
}

#[test]
fn old_snapshot_recovers_missing_authors_once_without_reimporting() {
    let root = tempfile::tempdir().expect("root");
    let support = tempfile::tempdir().expect("support");
    super::fixture::write_apple(root.path());
    let scope = Scope {
        override_root: Some(root.path().into()),
        support: support.path().into(),
        remembered: None,
        home: super::Home::Closed,
    };
    let cache = SourceCache::new(scope.clone(), SourceName::AppleBooks).expect("scope");
    let catalog = super::open(scope);
    assert!(cache.commit(&catalog).expect("commit"));
    let mut old: serde_json::Value =
        serde_json::from_slice(&fs::read(&cache.path).expect("snapshot")).expect("json");
    for row in old["books"].as_array_mut().expect("books") {
        row.as_object_mut().expect("row").remove("author_checked");
        if row["title"] == "Field Guide" {
            row["author"] = "\u{e83a}UnknownAuthor".into();
        }
    }
    fs::write(&cache.path, old.to_string()).expect("old snapshot");
    let (mut restored, fresh) = cache.restore().expect("warm restore");
    assert!(fresh);
    let byline = |books: &Catalog| {
        books
            .books()
            .iter()
            .find(|b| b.title() == "Field Guide")
            .expect("PDF")
            .author()
            .map(str::to_owned)
    };
    assert_eq!(byline(&restored), None);
    assert!(restored.resolve_authors(|_| Some("Jane Doe".into())));
    assert_eq!(byline(&restored).as_deref(), Some("Jane Doe"));
    assert!(cache.commit(&restored).expect("save"));
    let (mut reopened, fresh) = cache.restore().expect("reopen");
    assert!(fresh);
    assert!(!reopened.resolve_authors(|_| panic!("repeated lookup")));
    assert_eq!(byline(&reopened).as_deref(), Some("Jane Doe"));
}
