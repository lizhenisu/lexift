use super::{Check, HOLE, INSET, ORDER, Rect, Role, Screen, require};
use std::{
    cell::Cell,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::{Dwm::DwmFlush, Gdi::*},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
use windows_sys::core::w;

static COMPOSE: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
const NOTIFY_STATIC: u32 = 0x100;
const CLIENT_ONLY: u32 = 1;
const RENDER_FULL_CONTENT: u32 = 2;

#[link(name = "user32")]
unsafe extern "system" {
    #[link_name = "PrintWindow"]
    fn print_window(window: HWND, target: HDC, flags: u32) -> i32;
}

thread_local! {
    // Only accept WM_PRINTCLIENT for the private target of our synchronous
    // PrintWindow call. Other callers retain the stock STATIC behaviour.
    static PRINT_DC: Cell<HDC> = const { Cell::new(null_mut()) };
}

fn fill(dc: HDC, r: RECT, role: Role) -> bool {
    let [r8, g8, b8] = role.rgb();
    // SAFETY: All callers supply a live client paint DC or one of our memory
    // DCs. FillRect borrows the brush for this call only.
    unsafe {
        let brush = CreateSolidBrush(u32::from_le_bytes([r8, g8, b8, 0]));
        if brush.is_null() {
            return false;
        }
        let ok = FillRect(dc, &r, brush) != 0;
        DeleteObject(brush);
        ok
    }
}

// Fallback for a display driver whose parent client DC does not include
// redirected layered children. The report must distinguish these pixels.
fn blend(dc: HDC, bounds: Rect) -> bool {
    let w = bounds.width() as i32;
    let h = bounds.height() as i32;
    // SAFETY: No desktop DC is acquired. Restore the previous bitmap before
    // releasing our small compatible surface and the memory DC.
    unsafe {
        let src = CreateCompatibleDC(dc);
        if src.is_null() {
            return false;
        }
        let bitmap = CreateCompatibleBitmap(dc, w, h);
        if bitmap.is_null() {
            DeleteDC(src);
            return false;
        }
        let prior = SelectObject(src, bitmap);
        let selected = !prior.is_null() && prior as isize != -1;
        let area = RECT {
            right: w,
            bottom: h,
            ..Default::default()
        };
        let fnc = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 128,
            AlphaFormat: 0,
        };
        let ok = selected
            && fill(src, area, Role::Glass)
            && GdiAlphaBlend(dc, bounds.left, bounds.top, w, h, src, 0, 0, w, h, fnc) != 0;
        if selected {
            SelectObject(src, prior);
        }
        DeleteObject(bitmap);
        DeleteDC(src);
        ok
    }
}

fn composite(dc: HDC) -> bool {
    for role in ORDER {
        let area = role.rect().offset(INSET);
        if role == Role::Invisible {
            continue;
        }
        if role == Role::Glass {
            if !blend(dc, area) {
                return false;
            }
            continue;
        }
        let bounds = RECT {
            left: area.left,
            top: area.top,
            right: area.right,
            bottom: area.bottom,
        };
        if role == Role::Near {
            let hole = HOLE.offset(INSET);
            // SAFETY: The saved clip belongs to this same live paint context.
            unsafe {
                let saved = SaveDC(dc);
                if saved == 0 {
                    return false;
                }
                let ok = ExcludeClipRect(dc, hole.left, hole.top, hole.right, hole.bottom) != 0
                    && fill(dc, bounds, role);
                if RestoreDC(dc, saved) == 0 || !ok {
                    return false;
                }
            }
        } else if !fill(dc, bounds, role) {
            return false;
        }
    }
    true
}

unsafe extern "system" fn paint(
    hwnd: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    slot: usize,
) -> LRESULT {
    // SAFETY: Subclass registration below stores only a bounded role index
    // and this callback runs exclusively on its owning UI thread.
    unsafe {
        match message {
            WM_PRINTCLIENT if wp != 0 && PRINT_DC.get() == wp as HDC => {
                // Paint just this colour. No sibling traversal or manual
                // blending here: the native renderer must supply both.
                let role = ORDER.get(slot).copied().unwrap_or(Role::Screen);
                let mut area = RECT::default();
                if GetClientRect(hwnd, &mut area) == 0 || !fill(wp as HDC, area, role) {
                    FAILED.store(true, Ordering::Relaxed);
                }
                return 0;
            }
            WM_PAINT => {
                let mut draw = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut draw);
                let role = ORDER.get(slot).copied().unwrap_or(Role::Screen);
                let mut area = RECT::default();
                if dc.is_null()
                    || GetClientRect(hwnd, &mut area) == 0
                    || !fill(dc, area, role)
                    || (role == Role::Screen && COMPOSE.load(Ordering::Relaxed) && !composite(dc))
                {
                    FAILED.store(true, Ordering::Relaxed);
                }
                EndPaint(hwnd, &draw);
                return 0;
            }
            WM_ERASEBKGND => return 1,
            WM_NCHITTEST => return HTCLIENT as LRESULT,
            WM_NCDESTROY => {
                RemoveWindowSubclass(hwnd, Some(paint), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, message, wp, lp)
    }
}

pub(super) struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: Only handles created on this thread enter Window.
        if !self.0.is_null() {
            unsafe { DestroyWindow(self.0) };
        }
    }
}
impl Window {
    pub(super) fn print_client(&self, screen: Screen, dc: HDC) -> Check<()> {
        self.verify_card(screen, Role::Screen, None)?;
        require(!dc.is_null() && PRINT_DC.get().is_null(), "print-target")?;
        PRINT_DC.set(dc);
        // SAFETY: This is our validated, non-null parent. The private memory
        // DC remains selected and owned on this UI thread until return.
        let ok = unsafe { print_window(self.0, dc, CLIENT_ONLY | RENDER_FULL_CONTENT) };
        PRINT_DC.set(null_mut());
        require(ok != 0 && !FAILED.load(Ordering::Relaxed), "print-render")
    }

    pub fn raw(&self) -> HWND {
        self.0
    }
    pub(super) fn close(mut self) -> Check<()> {
        // SAFETY: The calling thread created and still owns this card. Only
        // a successful destruction relinquishes the fallback Drop cleanup.
        require(unsafe { DestroyWindow(self.0) } != 0, "card-close")?;
        self.0 = null_mut();
        Ok(())
    }
    /// Inspect only one of our private Window values, never a token supplied
    /// by a command line, another process, or window enumeration.
    pub(super) fn verify_card(
        &self,
        screen: Screen,
        role: Role,
        parent: Option<&Self>,
    ) -> Check<()> {
        use windows_sys::Win32::{
            System::Threading::GetCurrentThreadId, UI::Shell::GetWindowSubclass,
        };
        require(
            !self.0.is_null()
                && !COMPOSE.load(Ordering::Acquire)
                && (role == Role::Screen) == parent.is_none(),
            "card-identity",
        )?;
        let hwnd = self.0;
        let mut pid = 0;
        let mut class = [0u16; 16];
        let mut slot = usize::MAX;
        let mut bounds = RECT::default();
        let mut client = RECT::default();
        let target = if role == Role::Screen {
            screen.rect
        } else {
            screen.area(role.rect())
        };
        // SAFETY: Validate process and owning thread before inspecting our
        // freshly created STATIC subclass, client, styles and fixed bounds.
        unsafe {
            require(
                GetWindowThreadProcessId(hwnd, &mut pid) == GetCurrentThreadId()
                    && pid == std::process::id(),
                "card-owner",
            )?;
            let size = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            require(
                size == 6
                    && class[..6]
                        .iter()
                        .zip(b"STATIC")
                        .all(|(&a, b)| a <= 127 && (a as u8).eq_ignore_ascii_case(b))
                    && GetWindowSubclass(hwnd, Some(paint), 1, &mut slot) != 0
                    && ORDER.get(slot).copied().unwrap_or(Role::Screen) == role
                    && slot <= ORDER.len(),
                "card-subclass",
            )?;
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            let extended = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let shape = style & (WS_CHILD | WS_POPUP | WS_THICKFRAME | WS_CAPTION);
            require(
                IsWindowVisible(hwnd) != 0
                    && IsIconic(hwnd) == 0
                    && GetWindowRect(hwnd, &mut bounds) != 0
                    && GetClientRect(hwnd, &mut client) != 0
                    && Rect::new(bounds.left, bounds.top, bounds.right, bounds.bottom) == target
                    && (client.left, client.top) == (0, 0)
                    && (client.right, client.bottom)
                        == (target.width() as i32, target.height() as i32)
                    && extended & (WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP) == 0
                    && (extended & WS_EX_LAYERED != 0) == role.opacity().is_some(),
                "card-geometry",
            )?;
            if let Some(owner) = parent {
                require(
                    shape == WS_CHILD
                        && GetParent(hwnd) == owner.raw()
                        && GetAncestor(hwnd, GA_ROOT) == owner.raw(),
                    "child-owner",
                )?;
            } else {
                let flags = WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
                require(
                    shape == WS_POPUP
                        && style & WS_CLIPCHILDREN != 0
                        && extended & flags == flags
                        && GetAncestor(hwnd, GA_ROOT) == hwnd
                        && GetWindow(hwnd, GW_OWNER).is_null()
                        && windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd) == screen.dpi,
                    "card-role",
                )?;
            }
            if let Some(expected) = role.opacity() {
                let (mut alpha, mut flags) = (0, 0);
                require(
                    GetLayeredWindowAttributes(hwnd, null_mut(), &mut alpha, &mut flags) != 0
                        && flags == LWA_ALPHA
                        && alpha == expected,
                    "card-alpha",
                )?;
            }
        }
        Ok(())
    }
    pub fn screen(screen: Screen) -> Check<Self> {
        Self::create(screen.rect, Role::Screen, None)
    }
    pub fn layer(screen: Screen, role: Role, parent: Option<&Window>) -> Check<Self> {
        let r = match parent {
            Some(_) => role.rect().offset(INSET),
            None => screen.area(role.rect()),
        };
        Self::create(r, role, parent)
    }
    fn create(r: Rect, role: Role, parent: Option<&Window>) -> Check<Self> {
        let mut extended = if parent.is_some() {
            0
        } else {
            WS_EX_TOPMOST | WS_EX_NOACTIVATE
        };
        if parent.is_none() && matches!(role, Role::Near | Role::Far | Role::Screen) {
            extended |= WS_EX_TOOLWINDOW;
        }
        if role.opacity().is_some() {
            extended |= WS_EX_LAYERED;
        }
        let style = if parent.is_some() {
            WS_CHILD | WS_CLIPSIBLINGS
        } else {
            WS_POPUP | WS_CLIPCHILDREN
        };
        let slot = ORDER.iter().position(|&r| r == role).unwrap_or(ORDER.len());
        // SAFETY: Every class is a built-in STATIC. The optional parent is a
        // previously created synthetic card on this same thread and process.
        unsafe {
            let hwnd = CreateWindowExW(
                extended,
                w!("STATIC"),
                w!("Lexift controlled layer"),
                style | NOTIFY_STATIC,
                r.left,
                r.top,
                r.width() as i32,
                r.height() as i32,
                parent.map_or(null_mut(), Window::raw),
                null_mut(),
                null_mut(),
                null(),
            );
            require(!hwnd.is_null(), "create-window")?;
            let owned = Self(hwnd);
            require(
                SetWindowSubclass(hwnd, Some(paint), 1, slot) != 0,
                "subclass",
            )?;
            if let Some(alpha) = role.opacity() {
                require(
                    SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA) != 0,
                    "alpha",
                )?;
            }
            if role == Role::Near {
                owned.cut_hole()?;
            }
            owned.raise(parent.is_some())?;
            owned.redraw()?;
            Ok(owned)
        }
    }
    fn cut_hole(&self) -> Check<()> {
        let base = Role::Near.rect();
        // SAFETY: Delete the temporary hole, and transfer the final region
        // to the owning window only if SetWindowRgn succeeds.
        unsafe {
            let outer = CreateRectRgn(0, 0, base.width() as i32, base.height() as i32);
            require(!outer.is_null(), "outer-region")?;
            let hole = CreateRectRgn(
                HOLE.left - base.left,
                HOLE.top - base.top,
                HOLE.right - base.left,
                HOLE.bottom - base.top,
            );
            let ok = !hole.is_null() && CombineRgn(outer, outer, hole, RGN_DIFF) == COMPLEXREGION;
            if !hole.is_null() {
                DeleteObject(hole);
            }
            if !ok || SetWindowRgn(self.0, outer, 1) == 0 {
                DeleteObject(outer);
                return Err("shape");
            }
        }
        Ok(())
    }
    pub fn raise(&self, child: bool) -> Check<()> {
        let order = if child { HWND_TOP } else { HWND_TOPMOST };
        let flags = SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
        // SAFETY: Reorder only a fixture-owned HWND without activation.
        require(
            unsafe { SetWindowPos(self.0, order, 0, 0, 0, 0, flags) } != 0,
            "raise",
        )
    }
    pub fn place_behind(&self, sibling: &Self) -> Check<()> {
        // SAFETY: Both targets are live, same-process test windows on this
        // thread. An explicit sibling keeps all test metadata below the
        // opaque client being sampled, even during a reorder.
        let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
        require(
            unsafe { SetWindowPos(self.0, sibling.0, 0, 0, 0, 0, flags) } != 0,
            "stack",
        )
    }
    pub fn redraw(&self) -> Check<()> {
        // SAFETY: This invalidates and updates this window's own client.
        unsafe {
            InvalidateRect(self.0, null(), 0);
            UpdateWindow(self.0);
        }
        require(!FAILED.load(Ordering::Relaxed), "paint")
    }
    pub fn move_to(&self, x: i32, y: i32) -> Check<()> {
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: Only an existing fixture-owned layer moves.
        require(
            unsafe { SetWindowPos(self.0, null_mut(), x, y, 0, 0, flags) } != 0,
            "move",
        )
    }
}

pub(super) fn fallback() {
    COMPOSE.store(true, Ordering::Relaxed);
}

pub(super) fn settle() -> Check<()> {
    // SAFETY: Pump only the current thread's window queue. The fixture has
    // no hooks or communication with other windows.
    unsafe {
        let mut msg = MSG::default();
        for _ in 0..512 {
            if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        require(DwmFlush() >= 0 && GdiFlush() != 0, "present")?;
    }
    require(!FAILED.load(Ordering::Relaxed), "paint")
}
