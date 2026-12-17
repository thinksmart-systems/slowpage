use super::*;

mod layout;
mod margin;
mod shelf;

pub(super) fn window() -> Window {
    Window {
        width: 1440.0,
        height: 900.0,
    }
}

pub(super) struct SidebarOff;
impl Drop for SidebarOff {
    fn drop(&mut self) {
        publish_reading_sidebar(Form::PageAndPanel {
            sidebar: Presence::Hidden,
            margin: Presence::Shown,
        });
        crate::shelf_pass::reset();
        crate::ease::settle(false, true);
    }
}

pub(super) fn near(got: f64, want: f64) {
    assert!((got - want).abs() < 0.01, "{got} vs {want}");
}

pub(super) fn frame_of(nodes: &[serde_json::Value], id: &str) -> [f32; 4] {
    let node = nodes
        .iter()
        .find(|node| node["id"] == id)
        .unwrap_or_else(|| panic!("missing {id}"));
    let frame = node["frame"].as_array().expect("frame");
    [
        frame[0].as_f64().unwrap() as f32,
        frame[1].as_f64().unwrap() as f32,
        frame[2].as_f64().unwrap() as f32,
        frame[3].as_f64().unwrap() as f32,
    ]
}
