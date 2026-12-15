//! Publisher navigation is independent of the linear reading order. Keep
//! fragments intact until the renderer can map them to its text coordinates.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub title: String,
    pub depth: usize,
    pub href: String,
    pub fragment: String,
    pub offset: Option<u32>,
}

pub fn contents(path: &std::path::Path, spine: &[String]) -> Vec<Section> {
    let Ok(epub) = Epub::open(path) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    if let Some(root) = epub.toc().contents() {
        for entry in root.flatten() {
            let title = entry
                .label()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if title.is_empty() {
                continue;
            }
            let link = entry.href();
            let href = link
                .as_ref()
                .map(|url| normalize_href(url.path().as_ref()))
                .unwrap_or_default();
            let decoded = link.as_ref().map(|url| url.decode()).unwrap_or_default();
            let id = decoded.split_once('#').map_or("", |(_, id)| id);
            if matches!(id, "pg-header-heading" | "pg-footer-heading") {
                continue;
            }
            let valid = spine.contains(&href);
            if !valid && entry.iter().next().is_none() {
                continue;
            }
            rows.push(Section {
                title,
                depth: entry.depth().saturating_sub(root.depth() + 1),
                href: if valid { href } else { String::new() },
                fragment: id.to_string(),
                offset: id.is_empty().then_some(0),
            });
        }
    }
    if rows.iter().any(|row| !row.href.is_empty()) {
        return rows;
    }
    // No usable nav/NCX. Inspect text documents only, never images or fonts.
    rows.clear();
    let manifest = epub.manifest();
    let entries: HashMap<_, _> = manifest
        .iter()
        .map(|e| (normalize_href(e.href().as_ref()), e))
        .collect();
    for (i, href) in spine.iter().enumerate() {
        let before = rows.len();
        if let Some(bytes) = entries.get(href).and_then(|item| item.read_bytes().ok()) {
            let dom = parse_document(RcDom::default(), ParseOpts::default())
                .one(String::from_utf8_lossy(&bytes).into_owned());
            if let Some(body) = find_element(&dom.document, "body") {
                headings(&body, href, &mut rows, &mut 0);
            }
        }
        if rows.len() == before {
            rows.push(Section {
                title: format!("第 {} 节", i + 1),
                depth: 0,
                href: href.clone(),
                fragment: String::new(),
                offset: Some(0),
            });
        }
    }
    rows
}

// In plain-text conversions the date ending one essay and the next
// heading sometimes share a paragraph. Retain the body UTF-16 position.
fn headings(node: &Handle, href: &str, rows: &mut Vec<Section>, cursor: &mut u32) {
    if let NodeData::Element { name, attrs, .. } = &node.data {
        let tag = &*name.local;
        let attrs = attrs.borrow();
        let id = attrs
            .iter()
            .find(|a| &*a.name.local == "id")
            .map(|a| a.value.to_string())
            .unwrap_or_default();
        if matches!(tag, "nav" | "footer" | "script" | "style" | "template")
            || matches!(id.as_str(), "pg-footer" | "pg-header")
            || matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p")
        {
            let mut label = String::new();
            walk_body(node, false, &mut label);
            let at = *cursor;
            *cursor += label.encode_utf16().count() as u32;
            if matches!(id.as_str(), "pg-footer" | "pg-header") {
                return;
            }
            let (title, depth) = match tag {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    (label.trim(), usize::from(tag.as_bytes()[1] - b'1'))
                }
                "p" if href.ends_with(".txt.html") => {
                    let mut lines = label.lines().map(str::trim).filter(|l| !l.is_empty());
                    let first = lines.next().unwrap_or_default();
                    let candidate = if is_dateline(first) || first.ends_with('日') {
                        lines.next().unwrap_or_default()
                    } else {
                        first
                    };
                    if !is_heading(candidate)
                        || !candidate.chars().any(is_cjk)
                        || !candidate.chars().all(|c| is_cjk(c) || "·《》".contains(c))
                    {
                        return;
                    }
                    (candidate, 0)
                }
                _ => return,
            };
            if !title.is_empty() {
                let start = label.find(title).unwrap_or_default();
                let offset = at + label[..start].encode_utf16().count() as u32;
                rows.push(Section {
                    title: title.split_whitespace().collect::<Vec<_>>().join(" "),
                    href: href.to_owned(),
                    fragment: id,
                    depth,
                    offset: Some(offset),
                });
            }
            return;
        }
    } else if let NodeData::Text { contents } = &node.data {
        *cursor += join_em_dash_node(&contents.borrow()).encode_utf16().count() as u32;
    }
    for child in node.children.borrow().iter() {
        headings(child, href, rows, cursor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_entries_can_share_a_document_without_losing_their_targets() {
        use std::fs;
        let root = std::env::temp_dir().join(format!(
            "slowpage-nav-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("META-INF")).unwrap();
        fs::write(root.join("mimetype"), "application/epub+zip").unwrap();
        fs::write(root.join("META-INF/container.xml"), r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
            <rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles>
        </container>"#).unwrap();
        fs::write(root.join("book.opf"), r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
            <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Test</dc:title><dc:identifier id="id">nested</dc:identifier><dc:language>en</dc:language></metadata>
            <manifest><item id="toc" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
            <item id="body" href="body.xhtml" media-type="application/xhtml+xml"/></manifest>
            <spine><itemref idref="body"/></spine>
        </package>"#).unwrap();
        fs::write(root.join("nav.xhtml"), r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
            <body><nav epub:type="toc"><ol><li><a href="body.xhtml#part">Part</a>
            <ol><li><a href="body.xhtml#one">One</a></li><li><a href="body.xhtml#two">Two</a></li></ol>
            </li></ol></nav></body></html>"#).unwrap();
        fs::write(root.join("body.xhtml"), r#"<html xmlns="http://www.w3.org/1999/xhtml"><body>
            <h1 id="part">Part</h1><h2 id="one">One</h2><p>First.</p><h2 id="two">Two</h2><p>Second.</p></body></html>"#).unwrap();
        let index = reading_index(&root);
        let sections = index.map(|i| contents(&root, &i.spine));
        fs::remove_dir_all(root).unwrap();
        let sections = sections.unwrap();
        assert_eq!(
            sections
                .iter()
                .map(|s| (s.title.as_str(), s.depth, s.fragment.as_str()))
                .collect::<Vec<_>>(),
            [("Part", 0, "part"), ("One", 1, "one"), ("Two", 1, "two")]
        );
        assert!(sections
            .iter()
            .all(|s| s.href == sections[0].href && s.offset.is_none()));
    }

    #[test]
    fn navigation_from_sample_books() {
        let Ok(root) = std::env::var("SPIKE_FIXTURES") else {
            return;
        };
        for file in ["pride-se.epub", "64317.epub", "11.epub", "zhaohua.epub"] {
            let path = std::path::Path::new(&root).join(file);
            if !path.is_file() {
                continue;
            }
            let index = reading_index(&path).unwrap();
            let sections = contents(&path, &index.spine);
            println!(
                "{file}: {} files -> {} sections",
                index.spine.len(),
                sections.len()
            );
            for row in sections.iter().take(15) {
                println!("{} {} {}#{}", row.depth, row.title, row.href, row.fragment);
            }
            assert!(!sections.is_empty());
            if file == "64317.epub" {
                let one = sections.iter().find(|s| s.fragment == "chapter-1").unwrap();
                let two = sections.iter().find(|s| s.fragment == "chapter-2").unwrap();
                assert_eq!(one.href, two.href);
                assert_ne!(one.title, two.title);
            }
            if file == "zhaohua.epub" {
                assert!(sections.iter().any(|s| s.title == "范愛農"));
            }
        }
    }
}
