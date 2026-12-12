use super::{read_settings, write_settings};
use spike_library::SourceName;
use std::path::Path;

pub(crate) fn load_sources(path: &Path) -> Vec<SourceName> {
    let settings = read_settings(path);
    let mut sources = Vec::new();
    for key in settings.sources.into_iter().chain(settings.library_folder) {
        let source = match key.as_str() {
            "Apple Books" => SourceName::AppleBooks,
            "calibre" => SourceName::Calibre,
            _ if Path::new(&key).is_absolute() => SourceName::Folder(key),
            _ => continue,
        };
        if !sources.contains(&source) {
            sources.push(source);
        }
    }
    sources
}

pub(crate) fn remember_source(path: &Path, source: &SourceName) -> Result<(), String> {
    let mut settings = read_settings(path);
    if settings.sources.iter().any(|label| label == source.label()) {
        return Ok(());
    }
    settings.sources.push(source.label().to_owned());
    write_settings(path, &settings)
}

#[test]
fn legacy_folder_survives_multiple_imports_and_a_progress_write() {
    let root = std::env::temp_dir().join(format!("slowpage-sources-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("dir");
    let file = root.join("settings.json");
    std::fs::write(
        &file,
        r#"{"libraryFolder":"/Volumes/Missing","future":123}"#,
    )
    .expect("seed");
    for source in [
        SourceName::AppleBooks,
        SourceName::Calibre,
        SourceName::Folder("/Volumes/Other".into()),
        SourceName::AppleBooks,
    ] {
        remember_source(&file, &source).expect("remember");
    }
    super::record_open(&file, "/tmp/sample.epub", 1, None, 10).expect("history");
    assert_eq!(
        load_sources(&file),
        vec![
            SourceName::AppleBooks,
            SourceName::Calibre,
            SourceName::Folder("/Volumes/Other".into()),
            SourceName::Folder("/Volumes/Missing".into())
        ]
    );
    assert_eq!(read_settings(&file).extra["future"], 123);
    std::fs::remove_file(file).expect("cleanup");
    std::fs::remove_dir(root).expect("cleanup dir");
}
