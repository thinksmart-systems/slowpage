use super::*;

pub(super) fn scrolled(offset: f32) -> Visit {
    note_scroll(&Visit::shelf(), offset)
}

pub(super) fn fixture(name: &str) -> Vec<u8> {
    for path in [
        format!(
            "{}/../../crates/library/fixtures/apple/{name}",
            env!("CARGO_MANIFEST_DIR")
        ),
        format!("crates/library/fixtures/apple/{name}"),
        format!("library/fixtures/apple/{name}"),
        format!("../library/fixtures/apple/{name}"),
    ] {
        if let Ok(bytes) = std::fs::read(&path) {
            return bytes;
        }
    }
    panic!("missing fixture {name}");
}

mod suite_1;
mod suite_2;
mod suite_3;
mod suite_4;
