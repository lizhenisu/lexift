use lexift_capture::{Point, Rect};
use lexift_platform::Monitor;
use std::{env, path::Path};

mod cards;
mod pair;
mod source;
mod verify;

type Check<T> = Result<T, &'static str>;

fn require(ok: bool, stage: &'static str) -> Check<()> {
    ok.then_some(()).ok_or(stage)
}

// Both sets of test windows use physical coordinates. Only the first set
// contributes to production enumeration. The other supplies the client DCs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Screen,
    Back,
    Hidden,
    Front,
    Glass,
    Near,
    Detached,
    Far,
    Invisible,
}

const ORDER: [Role; 8] = [
    Role::Back,
    Role::Hidden,
    Role::Front,
    Role::Glass,
    Role::Near,
    Role::Detached,
    Role::Far,
    Role::Invisible,
];
const AREA: Rect = Rect::new(0, 0, 460, 240);
const HOLE: Rect = Rect::new(282, 166, 318, 196);
// Leave at least 52 columns and 42 lines clear around every screen for
// the seam test, including the smallest supported display.
const INSET: Point = Point { x: 200, y: 220 };

impl Role {
    fn rect(self) -> Rect {
        match self {
            Self::Screen => unreachable!(),
            Self::Back => Rect::new(0, 0, 360, 240),
            Self::Hidden => Rect::new(168, 74, 196, 104),
            Self::Front => Rect::new(148, 18, 460, 178),
            Self::Glass => Rect::new(58, 92, 232, 184),
            Self::Near => Rect::new(260, 146, 344, 222),
            Self::Detached => Rect::new(684, 109, 742, 162),
            Self::Far => Rect::new(552, 40, 636, 100),
            Self::Invisible => Rect::new(12, 6, 48, 44),
        }
    }
    fn rgb(self) -> [u8; 3] {
        match self {
            Self::Screen => [35, 50, 74],
            Self::Back => [34, 118, 191],
            Self::Hidden => [144, 71, 231],
            Self::Front => [242, 154, 58],
            Self::Glass => [204, 64, 104],
            Self::Near => [62, 195, 146],
            Self::Detached => [157, 197, 229],
            Self::Far => [234, 51, 88],
            Self::Invisible => [255, 0, 255],
        }
    }
    fn opacity(self) -> Option<u8> {
        match self {
            Self::Glass => Some(128),
            Self::Invisible => Some(0),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Screen {
    dpi: u32,
    rect: Rect,
}
impl Screen {
    fn origin(self) -> Point {
        Point {
            x: self.rect.left,
            y: self.rect.top,
        }
        .offset(INSET)
    }
    fn point(self, x: i32, y: i32) -> Point {
        self.origin().offset(Point { x, y })
    }
    fn area(self, rect: Rect) -> Rect {
        rect.offset(self.origin())
    }
}

fn screens() -> Check<[Screen; 2]> {
    let mut monitors = Monitor::all().map_err(|_| "layout")?;
    monitors.sort_by_key(|m| m.dpi());
    require(
        monitors.len() == 2 && monitors[0].dpi() == 96 && monitors[1].dpi() == 120,
        "display-pair",
    )?;
    let mut result = Vec::new();
    for m in monitors {
        let r = m.bounds();
        require(r.width() >= 1024 && r.height() >= 600, "work-area")?;
        result.push(Screen {
            dpi: m.dpi(),
            rect: Rect::new(r.x(), r.y(), r.x() + r.width(), r.y() + r.height()),
        });
    }
    result.try_into().map_err(|_| "layout")
}

fn guard() -> Check<()> {
    use std::os::windows::fs::MetadataExt;
    let id = env::var("LEXIFT_OCCLUSION_FIXTURE").map_err(|_| "guard")?;
    require(
        id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()),
        "identity",
    )?;
    let mut scope = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .ok_or("root")?
        .to_owned();
    for part in ["target", "m10", "style", "occlusion", &id] {
        scope.push(part);
        let meta = scope.symlink_metadata().map_err(|_| "folder")?;
        require(meta.is_dir() && meta.file_attributes() & 0x400 == 0, "link")?;
    }
    require(env::current_dir().is_ok_and(|cwd| cwd == scope), "scope")
}

pub fn run() -> Check<()> {
    guard()?;
    if env::args().nth(1).as_deref() == Some("--capture-elements-worker") {
        return lexift_desktop_capture::serve_worker().map_err(|_| "worker");
    }
    if matches!(
        env::args().nth(1).as_deref(),
        Some("--layer-pair" | "--layer-scene")
    ) {
        use windows_sys::Win32::{
            System::Threading::GetCurrentThreadId, UI::Input::Ime::ImmDisableIME,
        };
        // SAFETY: This dedicated color-card thread never accepts text. Block
        // the default IME owner popup before creating its first window. No
        // other thread, process or user setting is changed. The popup guard
        // still rejects every additional owner relationship.
        let disabled = unsafe { ImmDisableIME(GetCurrentThreadId()) };
        require(disabled != 0, "color-thread-ime")?;
    }
    lexift_platform::enable_per_monitor_dpi().map_err(|_| "dpi")?;
    let layout = screens()?;
    match env::args().nth(1).as_deref() {
        Some("--layer-pair") if env::args().len() == 2 => pair::run(layout),
        Some("--layer-scene") if env::args().len() == 2 => verify::run(layout, true),
        Some("--verify") => verify::run(layout, false),
        Some("--layers") => source::serve(layout),
        _ => Err("arguments"),
    }
}
