use nsh_platform_macos::{run_app, AppOptions, AppSource, Appearance, Root};

fn root() -> Root {
    let mut root = Root::of::<spike_shell::SpikeApp>();
    // run_app does not read nsh.json. The core drops file: URLs unless the
    // root claims the file scheme, which is what nsh's generated root does
    // when fileTypes is present.
    let info: serde_json::Value =
        serde_json::from_str(include_str!("../nsh.json")).expect("nsh.json");
    if nsh_core::file_type::declares_file_types(&info) {
        root = root.url_schemes(["file"]);
    }
    // The generated runner reads this object. This main does not, so apply it here.
    if let Some(application) = info.get("application") {
        let options = nsh_core::desktop::ApplicationOptions::from_json(application)
            .expect("nsh.json application");
        root = root.application(options);
    }
    root
}

fn main() {
    spike_shell::publish_launch_file();
    spike_shell::mark_process_start();
    // The census sets this. A GitHub-hosted runner's default 1024×768 frame
    // cannot host the documented columns, and a mode set by another process
    // did not reach this one.
    spike_shell::raise_census_display();
    let mut options = AppOptions {
        title: "Slowpage".into(),
        size: (1100, 1400),
        fps: false,
        // The paper is always white. Aqua keeps template icons and the
        // system chrome dark when the Mac is in Dark Mode.
        appearance: Appearance::Light,
        background: std::env::var("SLOWPAGE_NSH_BACKGROUND").as_deref() == Ok("1"),
        ..AppOptions::default()
    };
    options.size = if spike_shell::launches_full() {
        spike_shell::shell_opening_size()
    } else {
        spike_shell::opening_size()
    };
    // BehindWindow vibrancy samples the desktop. Opaque cards, paper, and the
    // reduce-transparency field still cover the window.
    options.transparent = true;
    spike_shell::register(&options.components);
    run_app(AppSource::Rust(root()), options);
}
