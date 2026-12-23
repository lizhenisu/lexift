#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod desktop;
mod diagnostics;
mod entry;
#[cfg(feature = "heap-stats")]
mod memory;
mod profile;
mod surface;

use entry::Launch;
use gpui_kit::QuitMode;
use lexift_ui::LexiftAssets;

fn main() -> anyhow::Result<()> {
    #[cfg(all(windows, feature = "pointer-proof"))]
    {
        if std::env::args_os().nth(1).as_deref()
            != Some(std::ffi::OsStr::new("--recording-source-worker"))
        {
            // This test binary never falls back to ordinary startup, user
            // profiles, devices or the shell. The private IPC worker below
            // still authenticates its parent and synthetic source.
            std::process::exit(desktop::run_pointer_proof());
        }
    }
    if let Some(code) = lexift_live_pin::run_worker() {
        std::process::exit(code);
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--selection-worker")) {
        return lexift_platform::selection::serve_worker().map_err(Into::into);
    }
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--capture-elements-worker"))
    {
        return lexift_desktop_capture::serve_worker().map_err(Into::into);
    }
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--recording-source-worker"))
    {
        return lexift_recorder::serve_worker().map_err(Into::into);
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--media-save-dialog")) {
        return lexift_media::serve_dialog().map_err(Into::into);
    }
    let launch = Launch::parse()?;
    lexift_platform::enable_per_monitor_dpi()?;
    let Some(_instance) = launch.acquire()? else {
        return Ok(());
    };
    let directory = launch.directory()?;
    let _diagnostics = directory.clone().and_then(diagnostics::install);
    let profile = launch
        .load(directory)
        .inspect_err(|_| diagnostics::fault(diagnostics::Event::Startup))?;
    if profile.read_error.is_some() {
        diagnostics::fault(diagnostics::Event::Preferences);
    }
    // The UI must remain reachable even when the native message host itself
    // cannot start. An absent shell enters recovery except in UI-only tests.
    let shell = launch
        .start(&profile)
        .inspect_err(|_| diagnostics::fault(diagnostics::Event::Shell))
        .unwrap_or_default();
    let standalone = launch.standalone();
    let mode = if !standalone {
        QuitMode::Explicit
    } else {
        QuitMode::LastWindowClosed
    };
    let app = gpui_kit::application();
    #[cfg(windows)]
    let app =
        if matches!(launch.target, entry::Target::Background) && profile.saved.first_tip_shown() {
            app.with_windowing(gpui_kit::WindowingRequest::Headless)
        } else {
            app
        };
    app.with_assets(LexiftAssets)
        .with_quit_mode(mode)
        .run(move |cx| {
            gpui_kit::init(cx);
            lexift_settings::init(cx);

            profile::appearance(profile.saved).install(cx);
            desktop::run(launch.target, profile, shell, standalone, cx);
        });
    Ok(())
}
