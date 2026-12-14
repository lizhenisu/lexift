#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod desktop;
mod surface;

use gpui_kit::QuitMode;
use lexift_ui::{Appearance, Language, LexiftAssets};

fn main() -> anyhow::Result<()> {
    let mut language = Language::from_locale(&sys_locale::get_locale().unwrap_or_default());
    let mut settings = false;
    for value in std::env::args().skip(1) {
        match value.as_str() {
            "--settings" => settings = true,
            "--en" => language = Language::English,
            "--zh" => language = Language::SimplifiedChinese,
            _ => anyhow::bail!("unknown launch option"),
        }
    }
    lexift_platform::enable_per_monitor_dpi()?;
    gpui_kit::application()
        .with_assets(LexiftAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            lexift_settings::init(cx);
            Appearance::default().with_language(language).install(cx);
            desktop::run(settings, cx);
        });
    Ok(())
}
