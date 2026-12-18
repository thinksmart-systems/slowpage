//! Byline policy shared by imports, saved rows and the reader.
use super::{disk, Availability, Book, Catalog};
use std::path::Path;

/// Apple Books sometimes prefixes its sentinel with a private-use glyph.
/// Compare the entire field, so e.g. "UnknownAuthor Press" survives.
pub fn author_name(raw: &str) -> Option<&str> {
    let name = raw.trim_matches(|c: char| {
        c.is_whitespace()
            || c.is_control()
            || matches!(
                c,
                '\u{e83a}' | '\u{fffc}' | '\u{fffd}' | '\u{feff}' | '\u{200b}'
            )
    });
    let key = name
        .trim_start_matches(|c| ('\u{e000}'..='\u{f8ff}').contains(&c))
        .trim();
    (!key.is_empty()
        && ![
            "unknown",
            "unknownauthor",
            "unknown author",
            "author unknown",
            "未知作者",
            "作者未知",
            "作者不详",
            "未知",
            "n/a",
            "(null)",
            "none",
            "-",
        ]
        .iter()
        .any(|v| key.eq_ignore_ascii_case(v)))
    .then_some(name)
}

/// Only use the author slot of an identifiable export format. A trailing
/// parenthesis on its own could just as easily be a subtitle or an edition.
fn exported_author(title: &str) -> Option<&str> {
    let (stem, source) = title.trim().strip_suffix(')')?.rsplit_once(" (")?;
    let source = source.split(',').next()?.trim();
    if ![
        "z-library",
        "z-library.sk",
        "z-lib.org",
        "z-lib.io",
        "z-lib.sk",
        "zlibrary",
        "libgen",
    ]
    .iter()
    .any(|s| source.eq_ignore_ascii_case(s))
    {
        return None;
    }
    let (_, candidate) = stem.trim_end().strip_suffix(')')?.rsplit_once(" (")?;
    let name = author_name(candidate)?;
    let words = name.split_whitespace().collect::<Vec<_>>();
    ((2..=12).contains(&words.len())
        && words.iter().all(|word| {
            word.starts_with(char::is_uppercase)
                || matches!(*word, "de" | "van" | "von" | "and" | "&")
        })
        && name
            .chars()
            .all(|c| c.is_alphabetic() || " .,-'’&".contains(c))
        && !words.iter().any(|w| {
            matches!(
                *w,
                "Edition" | "Volume" | "Press" | "Series" | "PDF" | "EPUB"
            )
        }))
    .then_some(name)
}

impl Book {
    fn local_path(&self) -> Option<&Path> {
        match &self.availability {
            Availability::Pdf(p) | Availability::EpubDir(p) | Availability::EpubFile(p) => {
                Some(p.as_path())
            }
            _ => None,
        }
    }

    pub fn author(&self) -> Option<&str> {
        self.author
            .as_deref()
            .and_then(author_name)
            .or_else(|| exported_author(&self.title))
            .or_else(|| exported_author(self.local_path()?.file_stem()?.to_str()?))
    }

    /// Worker only. An unavailable book has no eligible path, even when its
    /// iCloud URL happens to exist. Materialization creates a new ready row.
    pub fn resolve_author(&mut self, pdf: impl FnOnce(&Path) -> Option<String>) -> bool {
        if self.author_checked || self.author.as_deref().and_then(author_name).is_some() {
            return false;
        }
        let Some(path) = self.local_path() else {
            return false;
        };
        if !path.metadata().is_ok_and(|m| !disk::dataless(&m)) {
            return false;
        }
        let embedded = if self.is_pdf() {
            pdf(path)
        } else {
            Some(
                spike_epub::creators(path)
                    .iter()
                    .filter_map(|s| author_name(s))
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        };
        self.author = embedded.as_deref().and_then(author_name).map(str::to_owned);
        self.author_checked = true;
        true
    }
}

impl Catalog {
    /// Also caches negative lookups until the source or file changes.
    pub fn resolve_authors(&mut self, pdf: impl Fn(&Path) -> Option<String>) -> bool {
        let mut changed = false;
        for book in &mut self.books {
            changed |= book.resolve_author(&pdf);
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fixture, BookId, BookPath, SourceName};

    #[test]
    fn only_placeholder_fields_disappear() {
        for value in [
            " ",
            "unknown",
            "UNKNOWN AUTHOR",
            "UnknownAuthor",
            "\u{e83a}UnknownAuthor",
            "\u{fffc}UnknownAuthor ",
            "\u{fffd} UnknownAuthor",
            "未知作者",
            "作者不详",
            "N/A",
        ] {
            assert_eq!(author_name(value), None);
        }
        assert_eq!(
            author_name("  UnknownAuthor Press "),
            Some("UnknownAuthor Press")
        );
        assert_eq!(author_name("佚名"), Some("佚名"));
    }

    #[test]
    fn exported_byline_requires_both_a_name_and_a_source() {
        assert_eq!(
            exported_author("Title (Anne Brontë) (Z-Library)"),
            Some("Anne Brontë")
        );
        for title in [
            "Title (New York)",
            "Title (Second Edition) (z-lib.org)",
            "Title (2022) (Z-Library)",
            "Title (Unknown Author) (Z-Library)",
        ] {
            assert_eq!(exported_author(title), None);
        }
    }

    #[test]
    fn embedded_creators_fill_a_missing_byline_but_cloud_files_stay_unopened() {
        let root = tempfile::tempdir().expect("root");
        fixture::write_apple(root.path());
        let path = root.path().join("Folder Book");
        let opf = path.join("OEBPS/content.opf");
        let xml = std::fs::read_to_string(&opf).expect("metadata");
        std::fs::write(&opf, xml.replace("</metadata>", "<dc:creator>Unknown</dc:creator><dc:creator>李白</dc:creator><dc:creator>杜甫</dc:creator></metadata>")).expect("OPF");
        let mut book = Book::new(
            BookId::apple("id"),
            SourceName::AppleBooks,
            "Title".into(),
            Some("\u{e83a}UnknownAuthor".into()),
            None,
            Availability::EpubDir(BookPath::new(path)),
        );
        assert!(book.resolve_author(|_| panic!("not a PDF")));
        assert_eq!(book.author(), Some("李白, 杜甫"));
        let mut cloud = Book::new(
            BookId::apple("cloud"),
            SourceName::AppleBooks,
            "Title (Ann Lee) (z-lib.org)".into(),
            None,
            None,
            Availability::NotDownloaded,
        );
        assert!(!cloud.resolve_author(|_| panic!("cloud file opened")));
        assert_eq!(cloud.author(), Some("Ann Lee"));
    }
}

#[test]
fn local_pdf_prefers_catalog_then_metadata_then_a_tagged_filename() {
    use crate::{BookId, BookPath, SourceName};
    let root = tempfile::tempdir().expect("root");
    let path = root.path().join("Book (Jane Doe) (Z-Library).pdf");
    std::fs::write(&path, b"%PDF-").expect("file");
    let make = |author| {
        Book::new(
            BookId::apple("book"),
            SourceName::AppleBooks,
            "Book".into(),
            author,
            None,
            Availability::Pdf(BookPath::new(path.clone())),
        )
    };
    let mut book = make(Some("Catalog Name".into()));
    assert!(!book.resolve_author(|_| panic!("valid byline")));
    assert_eq!(book.author(), Some("Catalog Name"));
    let mut missing = make(None);
    assert!(missing.resolve_author(|_| None));
    assert_eq!(missing.author(), Some("Jane Doe"));
    assert!(!missing.resolve_author(|_| panic!("retried absent metadata")));
    let mut embedded = make(None);
    assert!(embedded.resolve_author(|_| Some("Embedded Name".into())));
    assert_eq!(embedded.author(), Some("Embedded Name"));
}
