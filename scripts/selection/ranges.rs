//! Cross-check UIA selection rectangles against editor-native glyph locations.
//! No accessibility text, screen coordinates, token or handles leave the process.
use super::{Error, Foreground, SelectionTarget, input_tick};
use lexift_platform::Rect;
use std::{
    io::{self, BufRead, Read},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

fn require(value: bool, reason: &'static str) -> io::Result<()> {
    if value {
        Ok(())
    } else {
        Err(io::Error::other(reason))
    }
}

struct Source<'a> {
    owner: u32,
    root: HWND,
    field: HWND,
    nonce: &'a str,
    dpi: u32,
    class: &'a str,
}
impl Source<'_> {
    fn check(&self) -> io::Result<()> {
        let mut id = 0;
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let mut title = [0u16; 320];
        let mut editor = [0u16; 64];
        // SAFETY: Inspect only the two named windows of the test process.
        // First check the exact foreground, owner, thread and focus. Only
        // the synthetic parent title is compared, never the editor value.
        unsafe {
            let thread = GetWindowThreadProcessId(self.root, &mut id);
            require(
                thread != 0
                    && id == self.owner
                    && GetForegroundWindow() == self.root
                    && GetWindowThreadProcessId(self.field, &mut id) == thread
                    && id == self.owner
                    && GetAncestor(self.field, GA_ROOT) == self.root
                    && GetDpiForWindow(self.field) == self.dpi
                    && GetGUIThreadInfo(thread, &mut info) != 0
                    && info.hwndFocus == self.field,
                "ownership",
            )?;
            let n =
                GetWindowTextW(self.root, title.as_mut_ptr(), title.len() as i32).max(0) as usize;
            let m =
                GetClassNameW(self.field, editor.as_mut_ptr(), editor.len() as i32).max(0) as usize;
            let title = String::from_utf16_lossy(&title[..n]);
            let class = String::from_utf16_lossy(&editor[..m]);
            let class_ok = if self.class == "WPF" {
                self.root == self.field && class.starts_with("HwndWrapper[")
            } else {
                class.eq_ignore_ascii_case(self.class)
            };
            require(
                class_ok && title == format!("Lexift controlled range {}", self.nonce),
                "identity",
            )
        }
    }
}

// The fixture owns two selections. After the product read,
// ask the provider for capability and count only. A client that exposes
// just one range must never be reported as successful multi-selection.
fn provider_count(source: &Source<'_>) -> io::Result<(i32, i32)> {
    use windows::{
        Win32::{
            Foundation::HWND as Window,
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            UI::Accessibility::{
                CUIAutomation8, IUIAutomation, IUIAutomationTextPattern, UIA_TextPatternId,
            },
        },
        core::IUnknown,
    };
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: Constructed only after successful initialization.
            unsafe { CoUninitialize() };
        }
    }
    source.check()?;
    // SAFETY: The test window is brought up on a separate process. Verify
    // its identity and password state before asking for the range count.
    // No text is read here. All interfaces drop before the apartment.
    let observe = || unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _guard = Apartment;
        let client: IUIAutomation =
            CoCreateInstance(&CUIAutomation8, None::<&IUnknown>, CLSCTX_INPROC_SERVER)?;
        let anchor = client.ElementFromHandle(Window(source.field))?;
        if anchor.CurrentProcessId()? as u32 != source.owner
            || anchor.CurrentNativeWindowHandle()?.0 != source.field
        {
            return windows::core::Result::Ok(None);
        }
        let mut element = if source.class == "WPF" {
            client.GetFocusedElement()?
        } else {
            anchor.clone()
        };
        let mut observation = None;
        let walker = client.RawViewWalker()?;
        for _ in 0..24 {
            if element.CurrentProcessId()? as u32 != source.owner
                || element.CurrentIsPassword()?.as_bool()
                || !element.CurrentIsEnabled()?.as_bool()
            {
                return Ok(None);
            }
            if observation.is_none()
                && let Ok(pattern) =
                    element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            {
                observation = Some((
                    pattern.SupportedTextSelection()?.0,
                    pattern.GetSelection()?.Length()?,
                ));
            }
            if client.CompareElements(&element, &anchor)?.as_bool() {
                return Ok(observation);
            }
            element = walker.GetParentElement(&element)?;
        }
        Ok(None)
    };
    let pair = observe()
        .ok()
        .flatten()
        .ok_or_else(|| io::Error::other("observation"))?;
    source.check()?;
    require(
        (0..=2).contains(&pair.0) && (0..=32).contains(&pair.1),
        "provider",
    )?;
    Ok(pair)
}

fn contains(r: Rect, x: i32, y: i32) -> bool {
    (r.x()..r.x().saturating_add(r.width())).contains(&x)
        && (r.y()..r.y().saturating_add(r.height())).contains(&y)
}

fn geometry(controls: &[i32], rects: &[Rect], rows: usize, split: bool) -> io::Result<()> {
    require(
        controls.len() == 8 + 4 * rows + if split { 6 } else { 0 }
            && rects.len() >= rows
            && rects.len() <= 32,
        "count",
    )?;
    let client = Rect::new(controls[0], controls[1], controls[2], controls[3]);
    for r in rects {
        require(
            r.width() > 0
                && r.height() > 0
                && contains(client, r.x(), r.y())
                && contains(
                    client,
                    r.x().saturating_add(r.width() - 1),
                    r.y().saturating_add(r.height() - 1),
                ),
            "client",
        )?;
    }
    let selected = &controls[4..4 + 4 * rows];
    // A duplicated union can contain all positive glyphs and miss the two
    // negative probes. It still cannot stand in for distinct physical rows.
    for rect in rects {
        let bands = selected
            .chunks_exact(4)
            .filter(|r| contains(*rect, rect.x(), r[1]))
            .count();
        require(bands == 1, "bands")?;
    }
    if split {
        let gap = &controls[4 + 4 * rows..];
        require(
            rows == 2
                && gap[1] == selected[1]
                && gap[5] == selected[5]
                && gap[1] < gap[3]
                && gap[3] < gap[5]
                && gap[0] > selected[2]
                && gap[4] < selected[4],
            "gap",
        )?;
    }
    let mut previous = None;
    for row in selected.chunks_exact(4) {
        require(
            row[0] < row[2] && row[1] == row[3] && previous.is_none_or(|y| y < row[1]),
            "markers",
        )?;
        previous = Some(row[1]);
        for p in row.chunks_exact(2) {
            require(rects.iter().any(|&r| contains(r, p[0], p[1])), "missed")?;
        }
    }
    for p in controls[4 + 4 * rows..].chunks_exact(2) {
        require(
            contains(client, p[0], p[1]) && !rects.iter().any(|&r| contains(r, p[0], p[1])),
            "outside",
        )?;
    }
    Ok(())
}

fn compare(value: &str, multi: bool) -> io::Result<&'static str> {
    if !multi {
        require(value == "First 测试 β🚀 86", "text")?;
        return Ok("single");
    }
    // Native EDIT and Rich Edit expose different line separators. Require
    // the entire untrimmed string with a consistent, explicitly reported one.
    let expected = ["First 测试 84", "Second β 32", "Final 97"];
    for (br, name) in [("\r\n", "crlf"), ("\r", "cr"), ("\n", "lf")] {
        if value == expected.join(br) {
            return Ok(name);
        }
    }
    Err(io::Error::other("text"))
}

pub(super) fn run() -> io::Result<()> {
    let mut message = String::new();
    io::stdin().lock().take(513).read_line(&mut message)?;
    require(message.len() <= 512 && message.ends_with('\n'), "packet")?;
    let fields: Vec<_> = message.split_ascii_whitespace().collect();
    let [pid, root, edit, id, dpi, class, case, data @ ..] = fields.as_slice() else {
        return Err(io::Error::other("header"));
    };
    let input = || io::Error::other("number");
    require(
        id.len() == 32
            && id.bytes().all(|b| b.is_ascii_hexdigit())
            && (matches!(*class, "EDIT" | "RICHEDIT50W") || (*class == "WPF" && *case == "card"))
            && matches!(*dpi, "96" | "120"),
        "fixture",
    )?;
    let source = Source {
        owner: pid.parse().map_err(|_| input())?,
        root: root.parse::<isize>().map_err(|_| input())? as HWND,
        field: edit.parse::<isize>().map_err(|_| input())? as HWND,
        nonce: id,
        dpi: dpi.parse().map_err(|_| input())?,
        class,
    };
    let marks: Vec<_> = data
        .iter()
        .map(|v| v.parse::<i32>())
        .collect::<Result<_, _>>()
        .map_err(|_| input())?;
    let split = matches!(*case, "islands" | "card");
    let rows = match *case {
        "islands" if *class == "RICHEDIT50W" => 2,
        "card" if *class == "WPF" => 2,
        "single" => 1,
        "multi" | "reverse" | "readonly" => 3,
        "empty" | "password" => 0,
        _ => return Err(io::Error::other("scenario")),
    };
    require(
        marks.len()
            == if rows == 0 {
                4
            } else if split {
                22
            } else {
                8 + 4 * rows
            },
        "markers",
    )?;
    lexift_platform::enable_per_monitor_dpi().map_err(|_| io::Error::other("dpi"))?;
    source.check()?;
    let tick = input_tick();
    let target = Foreground::capture()
        .and_then(SelectionTarget::capture)
        .filter(|t| t.process_id() == source.owner)
        .ok_or_else(|| io::Error::other("focus"))?;
    source.check()?;
    // Even a known, focused editor cannot bypass explicit geometry consent.
    require(
        matches!(target.read_with_bounds(), Err(Error::Protected)),
        "unarmed",
    )?;
    lexift_platform::restrict_selection_for_test(source.owner)?;
    source.check()?;
    let start = Instant::now();
    let result = target.read_with_bounds();
    let elapsed = start.elapsed().as_micros();
    source.check()?;
    require(target.is_foreground() && tick == input_tick(), "changed")?;
    let count = if split {
        let (capability, count) = provider_count(&source)?;
        let shape = match result.as_ref() {
            Ok(Some(value)) => match value.text.as_str() {
                "First 测试 84\nFinal 97" => "both",
                "Final 97\nFirst 测试 84" => "inverted",
                "First 测试 84" => "first",
                "Final 97" => "last",
                _ => "other",
            },
            Ok(None) => "empty",
            Err(_) => "error",
        };
        require(target.is_foreground() && tick == input_tick(), "changed")?;
        println!("observed {capability} {count} {shape}");
        count
    } else {
        0
    };
    let (kind, n) = match (*case, result) {
        ("empty", Ok(None)) => ("empty", 0),
        ("password", Err(Error::Protected)) => ("protected", 0),
        (_, Ok(Some(snapshot))) if rows > 0 => {
            let kind = if split {
                require(
                    count == 2 && snapshot.text == "First 测试 84\nFinal 97",
                    "subranges",
                )?;
                "separate"
            } else {
                compare(&snapshot.text, rows == 3)?
            };
            geometry(&marks, &snapshot.rects, rows, split)?;
            (kind, snapshot.rects.len())
        }
        (_, Err(error)) => {
            println!("rejected {error:?}");
            return Err(io::Error::other("provider"));
        }
        _ => return Err(io::Error::other("absence")),
    };
    println!("verified {kind} {n} {elapsed}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_union_does_not_prove_multiline_bounds() {
        let plan = [
            0, 0, 180, 80, 30, 10, 110, 10, 25, 30, 90, 30, 5, 10, 129, 30,
        ];
        let rows = [Rect::new(28, 4, 86, 14), Rect::new(23, 24, 70, 14)];
        assert!(geometry(&plan, &rows, 2, false).is_ok());
        assert!(geometry(&plan, &[Rect::new(23, 4, 91, 34); 2], 2, false).is_err());
    }

    #[test]
    fn two_selections_exclude_both_partial_lines_and_the_whole_middle_row() {
        let plan = [
            0, 0, 180, 80, 30, 10, 110, 10, 25, 50, 90, 50, 119, 10, 45, 30, 16, 50, 5, 10, 129, 50,
        ];
        let first = Rect::new(28, 4, 86, 14);
        let last = Rect::new(23, 44, 70, 14);
        assert!(geometry(&plan, &[first, last], 2, true).is_ok());
        assert!(geometry(&plan, &[first, last, Rect::new(28, 24, 50, 14)], 2, true).is_err());
        assert!(geometry(&plan, &[Rect::new(28, 4, 95, 14), last], 2, true).is_err());
        assert!(geometry(&plan, &[first, Rect::new(12, 44, 85, 14)], 2, true).is_err());
    }

    #[test]
    fn glyphs_require_both_line_edges_and_both_exclusions() {
        let plan = [-100, 10, 80, 100, -90, 20, -63, 20, -97, 20, -55, 20];
        assert!(geometry(&plan, &[Rect::new(-95, 11, 35, 16)], 1, false).is_ok());
        for r in [
            Rect::new(-95, 11, 32, 16),
            Rect::new(-99, 11, 38, 16),
            Rect::new(-95, 11, 44, 16),
            Rect::new(-95, 9, 35, 19),
        ] {
            assert!(geometry(&plan, &[r], 1, false).is_err());
        }
        assert!(compare("First 测试 84\r\nSecond β 32\nFinal 97", true).is_err());
        assert!(compare("First 测试 β🚀 86 ", false).is_err());
    }
}
