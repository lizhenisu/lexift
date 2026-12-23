//! Two independent readbacks of the very same generated parent and child
//! hierarchy, before any software composition. No foreign fixture process.
use super::{
    AREA, Check, INSET, ORDER, Point, Rect, Role, Screen,
    cards::{self, Window},
    guard, require, verify,
};
use lexift_capture::Image;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        EnumWindows, GW_CHILD, GW_ENABLEDPOPUP, GW_HWNDNEXT, GW_OWNER, GetWindow,
    },
};

mod gdi;
pub(super) mod scene;
mod wgc;

const SIZE: (i32, i32) = (960, 504);
const PIXELS: usize = 460 * 240;
const STRIDE: usize = 460 * 4;

/// Enumerate every top-level owner relationship. GW_ENABLEDPOPUP alone
/// cannot distinguish a missing relation from a failed lookup and omits
/// disabled windows. Names, controls and pixel data are never queried here.
fn owned_window(parent: HWND) -> Check<Option<HWND>> {
    struct Search {
        parent: HWND,
        found: Option<HWND>,
    }
    unsafe extern "system" fn inspect(window: HWND, argument: isize) -> i32 {
        // SAFETY: EnumWindows calls this synchronously with the exact pointer
        // to our local search. Only a direct owner match is retained.
        let search = unsafe { &mut *(argument as *mut Search) };
        if unsafe { GetWindow(window, GW_OWNER) } == search.parent {
            search.found = Some(window);
            return 0;
        }
        1
    }
    let mut search = Search {
        parent,
        found: None,
    };
    // SAFETY: The supplied pointer survives enumeration. No reference is
    // active over the call. A zero result needs a confirmed owner match.
    let complete = unsafe { EnumWindows(Some(inspect), (&raw mut search) as isize) };
    require(complete != 0 || search.found.is_some(), "owner-enumeration")?;
    Ok(search.found)
}

fn check_clear(parent: HWND) -> Check<()> {
    if let Some(other) = owned_window(parent)? {
        use windows_sys::Win32::UI::{
            Input::Ime::ImmGetDefaultIMEWnd,
            WindowsAndMessaging::{GetWindowThreadProcessId, IsWindowVisible},
        };
        let mut pid = 0;
        // SAFETY: Classify only a window owned by the controlled parent.
        // Never sample a popup. All of these paths reject the frame.
        unsafe {
            require(
                GetWindowThreadProcessId(other, &mut pid) != 0 && pid == std::process::id(),
                "popup-other",
            )?;
            require(ImmGetDefaultIMEWnd(parent) != other, "popup-ime")?;
            require(IsWindowVisible(other) == 0, "popup-visible")?;
        }
        return Err("popup-hidden");
    }
    // SAFETY: No pointer is dereferenced. A concurrent enabled popup also
    // invalidates the enumeration. The caller verifies the card identity.
    let popup = unsafe { GetWindow(parent, GW_ENABLEDPOPUP) };
    require(popup.is_null() || popup == parent, "popup-arrival")
}

/// Prove the owner guard on this desktop before attempting either readback.
fn check_owner_guard(parent: HWND) -> Check<()> {
    use windows_sys::{
        Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        },
        w,
    };
    check_clear(parent)?;
    // SAFETY: Create a zero-size, never-shown STATIC in this thread. The
    // verified parent is already alive. Retire the sentinel before sampling.
    unsafe {
        let popup = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            parent,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        require(!popup.is_null(), "popup-creation")?;
        let blocked = GetWindow(popup, GW_OWNER) == parent
            && matches!(owned_window(parent), Ok(Some(p)) if p == popup);
        let removed = DestroyWindow(popup) != 0;
        require(removed && blocked, "popup-guard")?;
        check_clear(parent)
    }
}

struct Card {
    // Children must be destroyed before their parent.
    children: Vec<Window>,
    window: Window,
    screen: Screen,
}
impl Card {
    fn new(display: Screen) -> Check<Self> {
        let x = display.rect.left + (display.rect.width() as i32 - SIZE.0) / 2;
        let y = display.rect.top + (display.rect.height() as i32 - SIZE.1) / 2;
        Self::at(display, x, y)
    }

    fn at(display: Screen, x: i32, y: i32) -> Check<Self> {
        let screen = Screen {
            dpi: display.dpi,
            rect: Rect::new(x, y, x + SIZE.0, y + SIZE.1),
        };
        require(display.rect.contains_rect(screen.rect), "card-bounds")?;
        let window = Window::screen(screen)?;
        let children = ORDER
            .into_iter()
            .map(|role| Window::layer(screen, role, Some(&window)))
            .collect::<Check<Vec<_>>>()?;
        let card = Self {
            children,
            window,
            screen,
        };
        cards::settle()?;
        check_owner_guard(card.checked()?)?;
        card.checked()?;
        Ok(card)
    }

    fn checked(&self) -> Check<HWND> {
        guard()?;
        self.window.verify_card(self.screen, Role::Screen, None)?;
        require(self.children.len() == ORDER.len(), "child-count")?;
        let hwnd = self.window.raw();
        // SAFETY: Only traverse our exact expected children, latest on top.
        // A different token ends validation before any query on that token.
        unsafe {
            check_clear(hwnd)?;
            let mut next = GetWindow(hwnd, GW_CHILD);
            for (child, role) in self.children.iter().zip(ORDER).rev() {
                require(next == child.raw(), "child-order")?;
                child.verify_card(self.screen, role, Some(&self.window))?;
                require(GetWindow(next, GW_CHILD).is_null(), "unexpected-descendant")?;
                next = GetWindow(next, GW_HWNDNEXT);
            }
            require(next.is_null(), "unexpected-child")?;
        }
        Ok(hwnd)
    }

    fn retire(self) -> Check<()> {
        self.checked()?;
        for child in self.children.into_iter().rev() {
            child.close()?;
        }
        self.window.close()
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Counts {
    mismatched: usize,
    missing_glass: usize,
}
impl Counts {
    fn of(rgba: &[u8]) -> Check<Self> {
        require(rgba.len() == PIXELS * 4, "sample-length")?;
        let mut counts = Self::default();
        for (i, &[r, g, b, a]) in rgba.as_chunks::<4>().0.iter().enumerate() {
            let x = (i % AREA.width() as usize) as i32;
            let y = (i / AREA.width() as usize) as i32;
            let p = Point { x, y };
            let glass = Role::Glass.rect().contains(p);
            let rgb = [r, g, b];
            if a == 255
                && verify::rgb_at(x, y)
                    .into_iter()
                    .zip(rgb)
                    .all(|(v, actual)| v.abs_diff(actual) <= u8::from(glass))
            {
                continue;
            }
            counts.mismatched += 1;
            let base = if Role::Front.rect().contains(p) {
                Role::Front
            } else {
                Role::Back
            };
            if glass && a == 255 && rgb == base.rgb() {
                counts.missing_glass += 1;
            }
        }
        Ok(counts)
    }
}

fn sample(card: &Card, method: &'static str, rgba: Vec<u8>) -> Check<Option<Image>> {
    card.checked()?;
    let dpi = card.screen.dpi;
    let counts = Counts::of(&rgba)?;
    // Never publish unexpected pixels. Exact synthetic colours and the
    // previously observed omission are safe to inspect independently.
    let mut accepted = None;
    let state = if counts.mismatched == counts.missing_glass {
        let image = Image::new(AREA, rgba).map_err(|_| "sample-size")?;
        verify::store(&format!("{dpi}-pair-{method}"), &image)?;
        if counts.mismatched == 0 {
            accepted = Some(image);
        }
        "sample"
    } else {
        "withheld"
    };
    println!(
        "pair {dpi} {method} {state} {} {}",
        counts.mismatched, counts.missing_glass
    );
    Ok(accepted)
}

fn record(card: &Card, method: &'static str, rgba: Vec<u8>) -> Check<()> {
    sample(card, method, rgba).map(drop)
}

fn check_roi() -> Check<()> {
    require(
        AREA.pixel_bytes().ok() == Some(PIXELS * 4)
            && AREA.width() as usize * 4 == STRIDE
            && Rect::new(0, 0, SIZE.0, SIZE.1).contains_rect(AREA.offset(INSET)),
        "roi",
    )
}

pub(super) fn run(layout: [Screen; 2]) -> Check<()> {
    check_roi()?;
    let apartment = wgc::Apartment::open();
    for display in layout {
        let card = Card::new(display)?;
        match gdi::read(&card) {
            Ok(rgba) => record(&card, "gdi", rgba)?,
            Err(stage @ ("gdi-client" | "gdi-memory" | "gdi-dib" | "gdi-select" | "gdi-read")) => {
                card.checked()?;
                println!("pair {} gdi failed {stage}", display.dpi);
            }
            Err(stage) => return Err(stage),
        }
        let sample = match &apartment {
            Ok(apartment) => apartment.read(&card),
            Err(stage) => Err(*stage),
        };
        card.checked()?;
        match sample {
            Ok(rgba) => record(&card, "wgc", rgba)?,
            Err("wgc-unsupported") => {
                println!("pair {} wgc unavailable wgc-unsupported", display.dpi)
            }
            Err(stage) if stage.starts_with("wgc-") => {
                println!("pair {} wgc failed {stage}", display.dpi)
            }
            Err(stage) => return Err(stage),
        }
        card.retire()?;
        cards::settle()?;
    }
    println!("pair retired");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pair_keeps_omission_distinct_from_accepted_pixels_and_unknown_data() {
        let mut sample = Vec::with_capacity(PIXELS * 4);
        for y in 0..AREA.bottom {
            for x in 0..AREA.right {
                sample.extend_from_slice(&verify::rgb_at(x, y));
                sample.push(255);
            }
        }
        assert_eq!(Counts::of(&sample), Ok(Counts::default()));
        assert!(Counts::of(&sample[..sample.len() - 1]).is_err());
        let rect = Role::Glass.rect();
        for y in rect.top..rect.bottom {
            for x in rect.left..rect.right {
                let i = y as usize * STRIDE + x as usize * 4;
                let under = if x >= 148 && y < 178 {
                    Role::Front
                } else {
                    Role::Back
                };
                sample[i..i + 3].copy_from_slice(&under.rgb());
            }
        }
        let counts = Counts::of(&sample).unwrap();
        assert_eq!((counts.mismatched, counts.missing_glass), (16_008, 16_008));
        sample[3] = 254;
        let counts = Counts::of(&sample).unwrap();
        assert_eq!((counts.mismatched, counts.missing_glass), (16_009, 16_008));
    }
}
