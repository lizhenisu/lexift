//! The WGC and D3D11 objects are created only inside the verified worker.
mod arrival;
mod capture;
mod runtime;
mod transport;
pub(crate) use transport::Control;

pub(crate) fn start(request: crate::Request) -> Result<crate::Stream, crate::Failure> {
    transport::start(request)
}
pub(crate) fn serve() -> std::io::Result<()> {
    transport::serve()
}

fn identity(token: isize) -> (u32, u32) {
    use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
    let hwnd = HWND(token as _);
    let mut pid = 0;
    // SAFETY: Win32 validates the opaque handle. The only outputs are the
    // identity of this specific top-level candidate and its owning thread.
    unsafe {
        if hwnd.is_invalid() || GetAncestor(hwnd, GA_ROOT) != hwnd {
            return (0, 0);
        }
        let thread = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (thread, pid)
    }
}
