use std::env;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_APP;

mod document;
mod surface;
mod verify;

type Check<T> = Result<T, &'static str>;
fn require(ok: bool, name: &'static str) -> Check<()> {
    ok.then_some(()).ok_or(name)
}

const ACTIVATE_OTHER: u32 = WM_APP + 201;
const VERTICAL: u32 = WM_APP + 202;
const HORIZONTAL: u32 = WM_APP + 203;
const DOCUMENT: u32 = WM_APP + 205;

pub fn run() -> Check<()> {
    if env::var_os("LEXIFT_DESKTOP_FIXTURE").is_none() {
        return Err("guard");
    }
    lexift_platform::enable_per_monitor_dpi().map_err(|_| "dpi")?;
    match env::args().nth(1).as_deref() {
        Some("--warm") => Ok(()),
        Some("--surface") => surface::run(false),
        Some("--surface-hosted") if env::args().len() == 2 => surface::run(true),
        Some("--verify") => verify::run(),
        _ => Err("arguments"),
    }
}
