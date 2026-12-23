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
    UI::WindowsAndMessaging::{GW_CHILD, GW_HWNDNEXT, GetWindow},
};

mod gdi;
mod wgc;

const SIZE: (i32, i32) = (960, 504);
const PIXELS: usize = 460 * 240;
const STRIDE: usize = 460 * 4;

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

fn record(card: &Card, method: &'static str, rgba: Vec<u8>) -> Check<()> {
    card.checked()?;
    let dpi = card.screen.dpi;
    let counts = Counts::of(&rgba)?;
    // Never publish unexpected pixels. Exact synthetic colours and the
    // previously observed omission are safe to inspect independently.
    let state = if counts.mismatched == counts.missing_glass {
        let image = Image::new(AREA, rgba).map_err(|_| "sample-size")?;
        verify::store(&format!("{dpi}-pair-{method}"), &image)?;
        "sample"
    } else {
        "withheld"
    };
    println!(
        "pair {dpi} {method} {state} {} {}",
        counts.mismatched, counts.missing_glass
    );
    Ok(())
}

pub(super) fn run(layout: [Screen; 2]) -> Check<()> {
    require(
        AREA.pixel_bytes().ok() == Some(PIXELS * 4)
            && AREA.width() as usize * 4 == STRIDE
            && Rect::new(0, 0, SIZE.0, SIZE.1).contains_rect(AREA.offset(INSET)),
        "roi",
    )?;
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
