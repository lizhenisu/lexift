//! Permit only this run's explicitly foreground test preview, with the
//! original synthetic source window still alive. No process enumeration.
use std::{
    ffi::OsString,
    fs,
    os::windows::{
        ffi::OsStringExt,
        fs::MetadataExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    time::Duration,
};
use windows::{
    Graphics::SizeInt32,
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::ClientToScreen,
        },
        System::Threading::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{Error, PWSTR, Result},
};

fn deny() -> Error {
    Error::from_hresult(E_ACCESSDENIED)
}

fn plain(path: &Path) -> Result<fs::Metadata> {
    let meta = path.symlink_metadata().map_err(|_| deny())?;
    if meta.file_attributes() & 0x400 != 0 {
        return Err(deny());
    }
    Ok(meta)
}

fn owned(hwnd: HWND, pid: u32) -> Result<u32> {
    let mut who = 0;
    // SAFETY: Check only the two supplied fixture windows.
    unsafe {
        let tid = GetWindowThreadProcessId(hwnd, Some(&mut who));
        if pid == 0
            || who != pid
            || tid == 0
            || GetAncestor(hwnd, GA_ROOT) != hwnd
            || !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
        {
            return Err(deny());
        }
        Ok(tid)
    }
}

pub struct Fixture {
    pub window: HWND,
    owner: OwnedHandle,
    pid: u32,
    thread: u32,
    card: HWND,
    source: u32,
    client: RECT,
    top: i32,
    stage_height: i32,
    pub duration: Duration,
    pub sample_limit: u32,
    pub frame_limit: u32,
}
impl Fixture {
    pub fn parse() -> Result<Self> {
        let args: Vec<_> = std::env::args().skip(1).collect();
        let (identity, extra) = args.split_at_checked(10).ok_or_else(deny)?;
        let [
            id,
            prefix,
            pid,
            hwnd,
            source,
            card,
            top,
            height,
            frames,
            fps,
        ] = identity
        else {
            return Err(deny());
        };
        if std::env::var("LEXIFT_RECORDING_FIXTURE").as_deref() != Ok("controlled")
            || id.len() != 32
            || prefix.len() != 12
            || !id
                .bytes()
                .chain(prefix.bytes())
                .all(|b| b.is_ascii_hexdigit())
        {
            return Err(deny());
        }
        let pid = pid.parse().map_err(|_| deny())?;
        let source = source.parse().map_err(|_| deny())?;
        let window = HWND(hwnd.parse::<isize>().map_err(|_| deny())? as _);
        let card = HWND(card.parse::<isize>().map_err(|_| deny())? as _);
        let thread = owned(window, pid)?;
        owned(card, source)?;
        let top = top.parse().map_err(|_| deny())?;
        let stage_height: i32 = height.parse().map_err(|_| deny())?;
        let frames: u64 = frames.parse().map_err(|_| deny())?;
        let fps: u64 = fps.parse().map_err(|_| deny())?;
        if pid == source || !matches!(fps, 30 | 60) {
            return Err(deny());
        }
        let (sample_limit, marker) = match extra {
            [] if (fps * 2..=fps * 6).contains(&frames) => (2048, None),
            [seconds] if seconds == "12" && fps == 60 && (720..=900).contains(&frames) => {
                (5120, Some("observe-12"))
            }
            [seconds] if seconds == "600" && fps == 60 && (36000..=36180).contains(&frames) => {
                (196608, Some("observe-600"))
            }
            _ => return Err(deny()),
        };
        let target = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .ok_or_else(deny)?
            .join("target");
        let ready = target.join("m3/profiles").join(id).join("ready");
        let host = target.join("m14/bin").join(format!("host-{prefix}.exe"));
        for dir in ready
            .ancestors()
            .skip(1)
            .take(4)
            .chain(host.ancestors().skip(1).take(3))
        {
            if !plain(dir)?.is_dir() {
                return Err(deny());
            }
        }
        if let Some(marker) = marker
            && !plain(&ready.with_file_name(marker))?.is_dir()
        {
            return Err(deny());
        }
        if !plain(&host)?.is_file()
            || plain(&ready)?.len() > 12
            || fs::read_to_string(ready).map_err(|_| deny())? != pid.to_string()
        {
            return Err(deny());
        }
        let mut client = RECT::default();
        // SAFETY: Keep the original process handle alive for this run and
        // compare its executable with the fixture already hashed by the driver.
        let owner = unsafe {
            let h = OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            )?;
            let owner = OwnedHandle::from_raw_handle(h.0);
            let mut name = vec![0u16; 32768];
            let mut count = name.len() as u32;
            QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_FORMAT(0),
                PWSTR(name.as_mut_ptr()),
                &mut count,
            )?;
            let actual = PathBuf::from(OsString::from_wide(&name[..count as usize]));
            if fs::canonicalize(actual).map_err(|_| deny())?
                != fs::canonicalize(host).map_err(|_| deny())?
            {
                return Err(deny());
            }
            GetClientRect(window, &mut client)?;
            let dpi = GetDpiForWindow(window);
            if !matches!(dpi, 96 | 120)
                || top != (dpi * 40 / 96) as i32
                || !(800..=1400).contains(&client.right)
                || !(620..=1120).contains(&client.bottom)
                || !(400..=900).contains(&stage_height)
                || top + stage_height > client.bottom - 95
            {
                return Err(deny());
            }
            let mut title = [0u16; 96];
            let n = GetWindowTextW(window, &mut title).max(0) as usize;
            let title = String::from_utf16(&title[..n]).map_err(|_| deny())?;
            if !matches!(
                title.as_str(),
                "Lexift Next · Recording preview" | "Lexift Next · 录制预览"
            ) {
                return Err(deny());
            }
            let mut class = [0u16; 64];
            let n = GetClassNameW(card, &mut class).max(0) as usize;
            if !class[..n]
                .iter()
                .copied()
                .eq("LexiftNextRecorderFixture".encode_utf16())
            {
                return Err(deny());
            }
            owner
        };
        let guard = Self {
            window,
            owner,
            pid,
            thread,
            card,
            source,
            client,
            top,
            stage_height,
            duration: Duration::from_millis(frames * 1000 / fps + 950),
            sample_limit,
            frame_limit: frames as u32,
        };
        guard.check()?;
        Ok(guard)
    }

    pub fn check(&self) -> Result<()> {
        let mut now = RECT::default();
        let mut affinity = u32::MAX;
        // SAFETY: Only validate identities and geometry. No screen read.
        unsafe {
            if WaitForSingleObject(HANDLE(self.owner.as_raw_handle()), 0) != WAIT_TIMEOUT
                || GetForegroundWindow() != self.window
                || owned(self.window, self.pid)? != self.thread
                || GetClientRect(self.window, &mut now).is_err()
                || now != self.client
                || GetWindowDisplayAffinity(self.window, &mut affinity).is_err()
                || affinity != WDA_NONE.0
            {
                return Err(deny());
            }
        }
        owned(self.card, self.source)?;
        Ok(())
    }

    pub fn image(&self, size: SizeInt32) -> Result<(f64, f64, f64)> {
        self.check()?;
        let mut rect = RECT::default();
        let mut extended = RECT::default();
        let mut origin = POINT::default();
        // SAFETY: The DWM rectangle and client origin belong to the
        // approved window. Only a matching WGC item size may be sampled.
        unsafe {
            GetWindowRect(self.window, &mut rect)?;
            ClientToScreen(self.window, &mut origin).ok()?;
            DwmGetWindowAttribute(
                self.window,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut extended).cast(),
                size_of::<RECT>() as u32,
            )?;
        }
        let client = RECT {
            left: origin.x,
            top: origin.y,
            right: origin.x + self.client.right,
            bottom: origin.y + self.client.bottom,
        };
        let outer = [extended, client, rect]
            .into_iter()
            .find(|r| r.right - r.left == size.Width && r.bottom - r.top == size.Height)
            .ok_or_else(deny)?;
        let w = f64::from(self.client.right);
        let h = f64::from(self.stage_height);
        let scale = (w / 640.).min(h / 360.);
        Ok((
            f64::from(origin.x - outer.left) + (w - 640. * scale) / 2.,
            f64::from(origin.y - outer.top + self.top) + (h - 360. * scale) / 2.,
            scale,
        ))
    }
}
