//! Font face discovery for `slowpage-typeset` (environment, fixtures, and
//! platform system fonts).
use super::*;

pub(super) fn face_paths() -> Option<FacePaths> {
    if let Some(paths) = env_faces() {
        if files_ok(&paths) {
            return Some(paths);
        }
    }
    if let Some(paths) = fixture_faces() {
        return Some(paths);
    }
    reader_faces()
}

fn env_faces() -> Option<FacePaths> {
    let latin = env_path("SPIKE_TYPESET_LATIN")?;
    let italic = env_path("SPIKE_TYPESET_ITALIC")?;
    let cjk = env_path("SPIKE_TYPESET_CJK")?;
    let bold =
        env_path("SPIKE_TYPESET_BOLD").map(|path| (path, env_index("SPIKE_TYPESET_BOLD_INDEX")));
    let bold_italic = env_path("SPIKE_TYPESET_BOLD_ITALIC")
        .map(|path| (path, env_index("SPIKE_TYPESET_BOLD_ITALIC_INDEX")));
    Some(FacePaths {
        latin,
        italic,
        cjk,
        latin_index: env_index("SPIKE_TYPESET_LATIN_INDEX"),
        italic_index: env_index("SPIKE_TYPESET_ITALIC_INDEX"),
        cjk_index: env_index("SPIKE_TYPESET_CJK_INDEX"),
        bold,
        bold_italic,
    })
}

fn env_path(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn env_index(key: &str) -> u32 {
    std::env::var(key)
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0)
}

fn fixture_faces() -> Option<FacePaths> {
    let fixtures = spike_report::fixtures_dir();
    let dir = Path::new(&fixtures);
    let latin = dir.join("EBGaramond-Regular.ttf");
    let italic = dir.join("EBGaramond-Italic.ttf");
    let cjk = dir.join("NotoSerifCJKsc-Regular.otf");
    if !latin.is_file() || !italic.is_file() || !cjk.is_file() {
        return None;
    }
    let bold = dir.join("EBGaramond-Bold.ttf");
    let bold_italic = dir.join("EBGaramond-BoldItalic.ttf");
    Some(FacePaths {
        latin: latin.display().to_string(),
        italic: italic.display().to_string(),
        cjk: cjk.display().to_string(),
        latin_index: 0,
        italic_index: 0,
        cjk_index: 0,
        bold: bold.is_file().then(|| (bold.display().to_string(), 0)),
        bold_italic: bold_italic
            .is_file()
            .then(|| (bold_italic.display().to_string(), 0)),
    })
}

fn optional_file(path: &Option<(String, u32)>) -> bool {
    match path {
        None => true,
        Some((path, _)) => Path::new(path).is_file(),
    }
}

fn files_ok(paths: &FacePaths) -> bool {
    Path::new(&paths.latin).is_file()
        && Path::new(&paths.italic).is_file()
        && Path::new(&paths.cjk).is_file()
        && optional_file(&paths.bold)
        && optional_file(&paths.bold_italic)
}

#[cfg(target_os = "macos")]
fn reader_faces() -> Option<FacePaths> {
    let latin = system_face(
        &["Iowan Old Style.ttc", "IowanOldStyle.ttc"],
        &["iowan"],
        &["italic", "bold"],
    )?;
    let italic = system_face(
        &["Iowan Old Style.ttc", "IowanOldStyle.ttc"],
        &["iowan", "italic"],
        &["bold"],
    )?;
    let cjk = system_face(
        &["Songti.ttc", "Songti SC.ttc", "STSongti.ttc"],
        &["songti"],
        &["bold"],
    )?;
    let bold = system_face(
        &["Iowan Old Style.ttc", "IowanOldStyle.ttc"],
        &["iowan", "bold"],
        &["italic"],
    );
    let bold_italic = system_face(
        &["Iowan Old Style.ttc", "IowanOldStyle.ttc"],
        &["iowan", "bold", "italic"],
        &[],
    );
    Some(FacePaths {
        latin: latin.0,
        latin_index: latin.1,
        italic: italic.0,
        italic_index: italic.1,
        cjk: cjk.0,
        cjk_index: cjk.1,
        bold,
        bold_italic,
    })
}

#[cfg(not(target_os = "macos"))]
fn reader_faces() -> Option<FacePaths> {
    book::linux_reader_faces()
}

#[cfg(target_os = "macos")]
fn system_face(names: &[&str], accept: &[&str], reject: &[&str]) -> Option<(String, u32)> {
    let roots = [
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
        "/Library/Fonts",
    ];
    for root in roots {
        for name in names {
            let path = Path::new(root).join(name);
            if !path.is_file() {
                continue;
            }
            let text = path.display().to_string();
            if let Some(index) = pick_index(&text, accept, reject) {
                return Some((text, index));
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn pick_index(path: &str, accept: &[&str], reject: &[&str]) -> Option<u32> {
    let faces = slowpage_typeset::list_faces(path).ok()?;
    let mut chosen: Option<(u32, bool)> = None;
    for (index, name) in faces {
        let low = name.to_lowercase();
        if reject.iter().any(|word| low.contains(word)) {
            continue;
        }
        if !accept.iter().all(|word| low.contains(word)) {
            continue;
        }
        let regular = low.contains("regular");
        let replace = match chosen {
            None => true,
            Some((_, was)) => regular && !was,
        };
        if replace {
            chosen = Some((index, regular));
        }
    }
    chosen.map(|(index, _)| index)
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn reader_can_open_system_faces_without_fixture_fonts() {
    let root = Path::new("/System/Library/Fonts/Supplemental");
    if !root.join("Songti.ttc").is_file() || !root.join("Iowan Old Style.ttc").is_file() {
        return;
    }
    let faces = reader_faces().expect("installed system fonts should enable book pagination");
    let labels = slowpage_typeset::list_faces(&faces.cjk).expect("CJK collection");
    let name = &labels[faces.cjk_index as usize].1;
    assert!(
        name.contains("Songti") && name.contains("Regular"),
        "{name}"
    );
    Typesetter::open_at(
        &faces.latin,
        faces.latin_index,
        &faces.italic,
        faces.italic_index,
        &faces.cjk,
        faces.cjk_index,
    )
    .expect("reader faces");
}
