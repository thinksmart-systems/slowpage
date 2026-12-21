use crate::types::TypesetError;
use rbook::epub::Epub;
#[cfg(test)]
use std::path::Path;

pub struct LoadedChapter {
    pub href: String,
    pub xhtml: String,
    pub stylesheet: String,
}

fn chapter_matches(href: &str, requested: &str) -> bool {
    let name = requested.trim_start_matches('/');
    !name.is_empty()
        && href
            .strip_suffix(name)
            .is_some_and(|parent| parent.is_empty() || parent.ends_with('/'))
}

#[test]
fn chapter_numbers_are_not_partial_file_names() {
    assert!(!chapter_matches("/OPS/11.xhtml", "1.xhtml"));
    assert!(!chapter_matches("OPS/B/1.xhtml", "A/1.xhtml"));
    assert!(chapter_matches("/OPS/1.xhtml", "1.xhtml"));
    assert!(chapter_matches("OPS/1.xhtml", "/OPS/1.xhtml"));
}

pub fn load_chapter(epub_path: &str, href_suffix: &str) -> Result<LoadedChapter, TypesetError> {
    let epub = Epub::open(epub_path).map_err(|err| TypesetError::Epub(err.to_string()))?;
    // Some editions prefix filenames with a generated identifier. Keep
    // suffix lookup for them, but never let 11.xhtml win over 1.xhtml.
    let mut suffix = None;
    let mut ambiguous = false;
    let mut exact = None;
    for entry in epub.spine().iter() {
        let Some(manifest) = entry.manifest_entry() else {
            continue;
        };
        let href = manifest.href().as_str().to_string();
        if chapter_matches(&href, href_suffix) {
            exact = Some((href, manifest));
            break;
        }
        if !href_suffix.is_empty() && href.ends_with(href_suffix) {
            ambiguous |= suffix.is_some();
            suffix = Some((href, manifest));
        }
    }
    let found = exact.or(if ambiguous { None } else { suffix });
    let Some((href, manifest)) = found else {
        return Err(TypesetError::Epub(format!("spine has no {href_suffix}")));
    };
    let xhtml = manifest
        .read_str()
        .map_err(|err| TypesetError::Epub(err.to_string()))?;
    let mut stylesheet = String::new();
    for raw in link_hrefs(&xhtml) {
        let joined = join_href(&href, &raw);
        if let Some(entry) = epub.manifest().by_href(&joined) {
            if let Ok(css) = entry.read_str() {
                stylesheet.push_str(&css);
                stylesheet.push('\n');
            }
        }
    }
    Ok(LoadedChapter {
        href,
        xhtml,
        stylesheet,
    })
}

#[cfg(test)]
pub fn fixture_dir() -> &'static str {
    "/tmp/superreader-fixtures"
}

#[cfg(test)]
pub fn fonts_present() -> bool {
    let dir = Path::new(fixture_dir());
    let names = [
        "EBGaramond-Regular.ttf",
        "EBGaramond-Italic.ttf",
        "NotoSerifCJKsc-Regular.otf",
    ];
    let missing: Vec<&str> = names
        .into_iter()
        .filter(|name| !dir.join(name).is_file())
        .collect();
    if missing.is_empty() {
        return true;
    }
    let message = format!(
        "fixture fonts are not in {} ({}); run just fixtures-fonts",
        fixture_dir(),
        missing.join(", ")
    );
    if std::env::var_os("CI").is_some() {
        panic!("{message}");
    }
    let name = std::thread::current().name().unwrap_or("fonts").to_string();
    let line = format!("skip {name}: {message}\n");
    if let Ok(mut err) = std::fs::OpenOptions::new().write(true).open("/dev/stderr") {
        let _ = std::io::Write::write_all(&mut err, line.as_bytes());
    }
    false
}

fn link_hrefs(xhtml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower = xhtml.to_ascii_lowercase();
    let mut from = 0;
    while let Some(rel) = lower[from..].find("<link") {
        let start = from + rel;
        let Some(end) = xhtml[start..].find('>') else {
            break;
        };
        let tag = &xhtml[start..start + end];
        if tag.to_ascii_lowercase().contains("stylesheet") {
            if let Some(href) = attr_href(tag) {
                out.push(href);
            }
        }
        from = start + end + 1;
    }
    out
}

fn attr_href(tag: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let pos = lower.find("href=")?;
    let rest = tag[pos + 5..].trim_start();
    let quote = rest.chars().next()?;
    if quote == '"' || quote == '\'' {
        let body = &rest[quote.len_utf8()..];
        let end = body.find(quote)?;
        Some(body[..end].to_string())
    } else {
        None
    }
}

fn join_href(base: &str, rel: &str) -> String {
    if rel.starts_with('/') {
        return rel.trim_start_matches('/').to_string();
    }
    let mut parts: Vec<&str> = base
        .rsplit_once('/')
        .map(|parts| parts.0)
        .unwrap_or("")
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    for part in rel.split('/') {
        if part == ".." {
            parts.pop();
        } else if part != "." && !part.is_empty() {
            parts.push(part);
        }
    }
    parts.join("/")
}
