//! Read document-level metadata without rasterizing pages or loading the entire PDF.
#[cfg(target_os = "macos")]
use objc2_core_foundation::CFURL;
#[cfg(target_os = "macos")]
use objc2_core_graphics::{CGPDFDictionary, CGPDFDocument, CGPDFStream, CGPDFString};
use spike_library::author_name;
use std::path::Path;
#[cfg(target_os = "macos")]
use std::ptr::{null_mut, NonNull};

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "Core Graphics returns borrowed PDF dictionaries and streams"
)]
pub(super) fn pdf_author(path: &Path) -> Option<String> {
    let url = CFURL::from_file_path(path)?;
    let doc = CGPDFDocument::with_url(Some(&url))?;
    let info = CGPDFDocument::info(Some(&doc));
    let mut value = null_mut();
    // SAFETY: doc owns both dictionaries and all returned PDF objects. Keys are
    // static C strings, out-pointers are local, and no borrowed object escapes.
    unsafe {
        let key = NonNull::from(c"Author").cast();
        if !info.is_null() && CGPDFDictionary::string(info, key, &mut value) && !value.is_null() {
            if let Some(text) = CGPDFString::text_string(value) {
                if let Some(author) = author_name(&text.to_string()) {
                    return Some(author.to_owned());
                }
            }
        }
        let catalog = CGPDFDocument::catalog(Some(&doc));
        let key = NonNull::from(c"Metadata").cast();
        let mut stream = null_mut();
        if catalog.is_null()
            || !CGPDFDictionary::stream(catalog, key, &mut stream)
            || stream.is_null()
        {
            return None;
        }
        let packet = CGPDFStream::data(stream, null_mut())?;
        if packet.len() > 1024 * 1024 {
            return None;
        }
        xmp_author(std::str::from_utf8(packet.as_bytes_unchecked()).ok()?)
    }
}

#[cfg(not(target_os = "macos"))]
pub(super) fn pdf_author(_path: &Path) -> Option<String> {
    None
}

fn xmp_author(packet: &str) -> Option<String> {
    let xml = resvg::usvg::roxmltree::Document::parse(packet).ok()?;
    let creators = xml
        .descendants()
        .find(|n| n.has_tag_name(("http://purl.org/dc/elements/1.1/", "creator")))?;
    let names = creators
        .descendants()
        .filter(|n| n.has_tag_name(("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "li")))
        .filter_map(|n| author_name(n.text()?))
        .collect::<Vec<_>>();
    if names.is_empty() {
        return author_name(creators.text()?).map(str::to_owned);
    }
    Some(names.join(", "))
}

#[test]
fn xmp_uses_the_ordered_creator_list_and_ignores_the_producer() {
    let packet = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:dc="http://purl.org/dc/elements/1.1/">
        <rdf:Description><dc:publisher>Example Printing</dc:publisher><dc:creator>
        <rdf:Seq><rdf:li>Unknown</rdf:li><rdf:li>Ada Lovelace</rdf:li><rdf:li>李白</rdf:li></rdf:Seq>
        </dc:creator></rdf:Description></rdf:RDF>"#;
    assert_eq!(xmp_author(packet).as_deref(), Some("Ada Lovelace, 李白"));
    assert!(xmp_author("<broken").is_none());
}

#[test]
fn pdf_info_decodes_unicode_and_ignores_the_printing_application() {
    let root = tempfile::tempdir().expect("tempdir");
    let path = root.path().join("book.pdf");
    let pdf = include_str!("../../../../crates/library/fixtures/apple/Field Guide.pdf");
    for (info, expected) in [
        ("/Author <FEFF674E767D>", Some("李白")),
        ("/Author (Unknown Author)", None),
        ("/Creator (PDF Printer)", None),
    ] {
        // Inline trailer dictionary keeps every object and xref offset intact.
        let replacement = format!("/Root 1 0 R /Info << {info} >>");
        std::fs::write(&path, pdf.replace("/Root 1 0 R", &replacement)).expect("write PDF");
        assert_eq!(pdf_author(&path).as_deref(), expected);
    }
}
