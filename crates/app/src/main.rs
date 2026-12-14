//! M1 native verification executable. The fixture has no access to product storage.
mod probe;
mod surface;

use gpui_kit::QuitMode;
use lexift_ui::{Language, LexiftAssets};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    anyhow::ensure!(
        args.next().as_deref() == Some("--probe"),
        "expected --probe"
    );
    let language = if args.any(|arg| arg == "--en") {
        Language::English
    } else {
        Language::SimplifiedChinese
    };
    lexift_platform::enable_per_monitor_dpi()?;
    gpui_kit::application()
        .with_quit_mode(QuitMode::Explicit)
        .with_assets(LexiftAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            gpui_kit::component::set_locale(language.tag());
            probe::serve(language, cx);
        });
    Ok(())
}
