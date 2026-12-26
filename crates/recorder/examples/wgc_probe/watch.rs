use super::{
    arrival::Notice,
    capture::{Device, qpc_100ns},
    data, deny, fail, guarded,
};
use lexift_capture::Rect;
use std::{
    io::Write,
    sync::mpsc::sync_channel,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
    core::Result,
};

fn command(bounds: RECT, mode: usize) -> Result<()> {
    let hwnd = guarded::window(bounds)?;
    let mut answer = 0;
    // SAFETY: Fixed command on the sole pre-authorized passive test window.
    unsafe {
        if SendMessageTimeoutW(
            hwnd,
            0x8371,
            WPARAM(mode),
            LPARAM(0),
            SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            600,
            Some(&mut answer),
        )
        .0 == 0
            || answer != 1
        {
            return Err(deny());
        }
    }
    Ok(())
}

pub(super) fn run(pid: u32, handle: isize) -> Result<()> {
    guarded::init(pid, handle)?;
    let hwnd = HWND(handle as _);
    let mut bounds = RECT::default();
    // SAFETY: Geometry only. The production guard authorizes the actual read.
    unsafe {
        GetWindowRect(hwnd, &mut bounds)?;
        if GetDpiForWindow(hwnd) != 120 {
            return Err(deny());
        }
    }
    if guarded::window(bounds)? != hwnd {
        return Err(deny());
    }
    let region = Rect::new(
        bounds.left,
        bounds.top,
        bounds.left.checked_add(1920).ok_or_else(deny)?,
        bounds.top.checked_add(1080).ok_or_else(deny)?,
    );
    let screen = Rect::new(bounds.left, bounds.top, bounds.right, bounds.bottom);
    let device = Device::new(
        region,
        screen,
        true,
        || Ok(()),
        #[cfg(feature = "prepare-profile")]
        None,
        #[cfg(feature = "adapter-profile")]
        None,
    )?;
    command(bounds, 1)?;
    let (notify, wake) = sync_channel(1);
    let notice = Notice::new(move || {
        let _ = notify.try_send(());
    });
    let grant = qpc_100ns()?;
    let target = device.bind()?;
    let mut stream = device.start(notice, grant, &target)?;
    let texture = stream.texture_bytes();
    let mut bgra = vec![0u8; 1920 * 1080 * 4];
    let mut samples = Vec::new();
    let stop = Instant::now() + Duration::from_secs(12);
    while Instant::now() < stop {
        if wake.recv_timeout(Duration::from_secs(1)).is_err() {
            return Err(fail());
        }
        if let Some(timing) = stream.read(&mut bgra, grant)? {
            if samples.len() >= 8192
                || !timing.read_ms.is_finite()
                || timing.received > Instant::now()
            {
                return Err(fail());
            }
            let sample = data::measure(&bgra)?;
            samples.push((timing.source_100ns, sample));
        }
    }
    stream.close()?;
    command(bounds, 0)?;
    if samples.len() < 60 {
        return Err(fail());
    }
    // No frame data is retained. Write observations only after the WGC
    // session has closed so console latency cannot alter frame selection.
    println!("samples {} {texture}", samples.len());
    let mut line = Vec::with_capacity(900);
    for (time, (id, values)) in samples {
        line.clear();
        write!(line, "raw {time} {id} ").map_err(|_| fail())?;
        for value in values {
            write!(line, "{value:03X}").map_err(|_| fail())?;
        }
        println!("{}", std::str::from_utf8(&line).map_err(|_| fail())?);
    }
    println!("passed release");
    Ok(())
}
