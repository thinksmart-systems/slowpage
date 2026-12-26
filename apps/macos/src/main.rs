#[cfg(target_os = "macos")]
use nsh_platform_macos::{run_app, AppOptions, AppSource, Appearance, Root};

#[cfg(target_os = "linux")]
use nsh_platform_linux::{run_app, AppOptions, AppSource, Appearance, Root};

fn root() -> Root {
    let mut root = Root::of::<spike_shell::SpikeApp>();
    // run_app does not read nsh.json. The core drops file: URLs unless the
    // root claims the file scheme, which is what nsh's generated root does
    // when fileTypes is present.
    match serde_json::from_str::<serde_json::Value>(include_str!("../nsh.json")) {
        Ok(info) => {
            if nsh_core::file_type::declares_file_types(&info) {
                root = root.url_schemes(["file"]);
            }
            // The generated runner reads this object. This main does not, so apply it here.
            if let Some(application) = info.get("application") {
                match nsh_core::desktop::ApplicationOptions::from_json(application) {
                    Ok(options) => root = root.application(options),
                    Err(err) => tracing::warn!(%err, "failed to parse nsh.json application"),
                }
            }
        }
        Err(err) => tracing::warn!(%err, "failed to parse embedded nsh.json"),
    }
    root
}

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .with_writer(std::io::stderr)
        .try_init();
}

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    init_tracing();
    spike_shell::mark_process_start();
    // The census sets this. A GitHub-hosted runner's default 1024×768 frame
    // cannot host the documented columns, and a mode set by another process
    // did not reach this one.
    spike_shell::raise_census_display();
    let options = AppOptions {
        title: "Slowpage".into(),
        size: spike_shell::initial_window_size(),
        fps: false,
        transparent: true,
        // The paper is always white. Aqua keeps template icons and the
        // system chrome dark when the Mac is in Dark Mode.
        appearance: Appearance::Light,
        background: nsh_ui_sdk::is_background_launch_requested(Some("SLOWPAGE_NSH_BACKGROUND")),
        ..AppOptions::default()
    };
    spike_shell::register(&options.components);
    run_app(AppSource::Rust(root()), options)
}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    init_tracing();
    spike_shell::mark_process_start();
    let options = AppOptions {
        title: "Slowpage".into(),
        app_id: "app.slowpage.reader".into(),
        size: spike_shell::initial_window_size(),
        fps: false,
        appearance: Appearance::Light,
        ..AppOptions::default()
    };
    spike_shell::register(&options.components);
    let exit = run_app(AppSource::Rust(root()), options);
    std::process::ExitCode::from(exit.get() as u8)
}
