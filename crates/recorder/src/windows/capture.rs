//! An isolated monitor stream, never the per-window annotation sampling compositor.
use super::{
    Apartment, activation,
    arrival::{Notice, Subscription},
};
use lexift_capture::Rect;
use std::time::Instant;
use windows::{
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::*, IDXGIDevice},
            Gdi::*,
        },
        System::{
            Performance::*,
            WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop},
        },
        UI::HiDpi::*,
    },
    core::*,
};

pub fn qpc_100ns() -> Result<i64> {
    let mut counter = 0;
    let mut frequency = 0;
    unsafe {
        QueryPerformanceCounter(&mut counter)?;
        QueryPerformanceFrequency(&mut frequency)?;
    }
    Ok((i128::from(counter) * 10_000_000 / i128::from(frequency)) as i64)
}

/// Device-only preparation cannot open a capture target or acquire a frame.
pub struct Device {
    include_cursor: bool,
    staging: ID3D11Texture2D,
    context: ID3D11DeviceContext,
    device: ID3D11Device,
    winrt: IDirect3DDevice,
    monitor: HMONITOR,
    monitor_rect: windows::Win32::Foundation::RECT,
    roi: Rect,
    _apartment: Apartment,
    _dpi: Dpi,
}
/// A target is created only after an explicit command. It owns no pool,
/// frame or session and is confined to this worker and monitor.
pub(super) struct Target {
    item: GraphicsCaptureItem,
    // Identity only. Never recreate a handle from this value.
    monitor_identity: usize,
    bounds: windows::Win32::Foundation::RECT,
}
pub struct Capture<'a> {
    prepared: &'a Device,
    closed: bool,
    subscription: Option<Subscription>,
    _notice: std::sync::Arc<Notice>,
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    size: windows::Graphics::SizeInt32,
    opened: i64,
}
impl std::ops::Deref for Capture<'_> {
    type Target = Device;
    fn deref(&self) -> &Self::Target {
        self.prepared
    }
}
pub(super) struct Dpi(DPI_AWARENESS_CONTEXT);
impl Dpi {
    pub(super) fn physical() -> Result<Self> {
        // SAFETY: Only the calling worker thread changes. Reject failure
        // before resolving either a display or the controlled window.
        let before =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        // This API returns null on failure. -1 is the valid UNAWARE context.
        if before.0.is_null() {
            return Err(Error::from_hresult(
                windows::Win32::Foundation::E_ACCESSDENIED,
            ));
        }
        Ok(Self(before))
    }
}
impl Drop for Dpi {
    fn drop(&mut self) {
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}
pub struct Timing {
    pub source_100ns: i64,
    pub received: Instant,
    pub read_ms: f64,
}

// The independent raw-frame observer reuses this module. Keep its
// implementation free of recorder IPC and private worker state.
#[cfg(feature = "prepare-profile")]
pub(super) enum DeviceStep {
    Dpi,
    Apartment,
    Monitor,
    Device,
    Dxgi,
    WinRt,
    WgcLibrary,
    Staging,
}

#[cfg(feature = "prepare-profile")]
pub(super) trait DeviceObserver {
    fn approved(&self, monitor: Rect) -> bool;
    fn stamp(&mut self, step: DeviceStep);
}

// The independent raw observer never supplies an override, including
// --all-features. Only the authenticated producer can create this object.
#[cfg(feature = "adapter-profile")]
pub(super) trait AdapterExperiment {
    fn choose(
        &mut self,
        monitor: HMONITOR,
    ) -> Result<Option<windows::Win32::Graphics::Dxgi::IDXGIAdapter1>>;
    fn confirm(&mut self, monitor: HMONITOR, dxgi: &IDXGIDevice) -> Result<()>;
}

// Ask DXGI for the first local hardware device in its low-power order.
// Enumeration failure or lack of a suitable device preserves the implicit
// hardware path. The diagnostic override independently verifies its device.
#[cfg(not(feature = "adapter-profile"))]
fn minimum_power() -> Option<windows::Win32::Graphics::Dxgi::IDXGIAdapter1> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory2, DXGI_ADAPTER_FLAG_REMOTE, DXGI_ADAPTER_FLAG_SOFTWARE,
        DXGI_GPU_PREFERENCE_MINIMUM_POWER, IDXGIAdapter1, IDXGIFactory6,
    };
    // SAFETY: Enumerate COM objects owned by this thread only. No source
    // is opened and no machine identifiers are persisted.
    let factory: IDXGIFactory6 = unsafe { CreateDXGIFactory2(Default::default()) }.ok()?;
    for index in 0..32 {
        let adapter: IDXGIAdapter1 =
            unsafe { factory.EnumAdapterByGpuPreference(index, DXGI_GPU_PREFERENCE_MINIMUM_POWER) }
                .ok()?;
        let flags = unsafe { adapter.GetDesc1() }.ok()?.Flags;
        if flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 | DXGI_ADAPTER_FLAG_REMOTE.0) as u32 == 0 {
            return Some(adapter);
        }
    }
    None
}

// The first attempt drops all of its interfaces on failure. Retry at most
// once, without specifying an adapter, before any target has been opened.
#[cfg(any(not(feature = "adapter-profile"), test))]
fn prefer_then_default<A, T>(
    preferred: Option<&A>,
    mut create: impl FnMut(Option<&A>) -> Result<T>,
) -> Result<T> {
    if let Some(adapter) = preferred
        && let Ok(device) = create(Some(adapter))
    {
        return Ok(device);
    }
    create(None)
}

fn checked_display(roi: Rect, monitor_bounds: Rect) -> Result<(HMONITOR, MONITORINFO)> {
    let rect = windows::Win32::Foundation::RECT {
        left: roi.left,
        top: roi.top,
        right: roi.right,
        bottom: roi.bottom,
    };
    let monitor = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONULL) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if monitor.is_invalid()
        || !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool()
        || monitor_bounds
            != Rect::new(
                info.rcMonitor.left,
                info.rcMonitor.top,
                info.rcMonitor.right,
                info.rcMonitor.bottom,
            )
        || roi.left < info.rcMonitor.left
        || roi.top < info.rcMonitor.top
        || roi.right > info.rcMonitor.right
        || roi.bottom > info.rcMonitor.bottom
    {
        return Err(Error::from_hresult(
            windows::Win32::Foundation::E_INVALIDARG,
        ));
    }

    Ok((monitor, info))
}

impl Target {
    /// The command reader can bind an item after an explicit user Start
    /// while D3D is still initializing. The item is agile. No device context,
    /// frame pool or COM apartment guard is transferred between threads.
    pub(super) fn bind_requested(
        roi: Rect,
        bounds: Rect,
        expected: Option<HMONITOR>,
    ) -> Result<Self> {
        let _dpi = Dpi::physical()?;
        let _apartment = Apartment::new()?;
        let (monitor, info) = checked_display(roi, bounds)?;
        if expected.is_some_and(|handle| handle != monitor) {
            return Err(Error::from_hresult(
                windows::Win32::Foundation::E_ACCESSDENIED,
            ));
        }
        super::runtime::keep_code_loaded()?;
        Self::open(monitor, info)
    }

    fn open(monitor: HMONITOR, info: MONITORINFO) -> Result<Self> {
        let interop: IGraphicsCaptureItemInterop = unsafe {
            windows::Win32::System::WinRT::RoGetActivationFactory(&HSTRING::from(
                GraphicsCaptureItem::NAME,
            ))?
        };
        #[cfg(feature = "native-tests")]
        let item: GraphicsCaptureItem =
            unsafe { interop.CreateForWindow(super::guarded::window(info.rcMonitor)?)? };
        #[cfg(not(feature = "native-tests"))]
        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(monitor)? };
        Ok(Target {
            item,
            monitor_identity: monitor.0 as usize,
            bounds: info.rcMonitor,
        })
    }
}

impl Device {
    pub fn new(
        roi: Rect,
        monitor_bounds: Rect,
        clean: bool,
        on_selected: impl FnOnce() -> Result<()>,
        #[cfg(feature = "prepare-profile")] mut profile: Option<&mut dyn DeviceObserver>,
        #[cfg(feature = "adapter-profile")] mut experiment: Option<&mut dyn AdapterExperiment>,
    ) -> Result<Self> {
        let dpi = Dpi::physical()?;
        if roi.right <= roi.left
            || roi.bottom <= roi.top
            || (roi.right - roi.left) % 2 != 0
            || (roi.bottom - roi.top) % 2 != 0
        {
            return Err(Error::from_hresult(
                windows::Win32::Foundation::E_INVALIDARG,
            ));
        }
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut profile {
            profile.stamp(DeviceStep::Dpi);
        }
        let apartment = Apartment::new()?;
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut profile {
            profile.stamp(DeviceStep::Apartment);
        }
        let (monitor, info) = checked_display(roi, monitor_bounds)?;
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut profile {
            // This worker never reaches the ordinary WGC authorization.
            // Recheck the passive synthetic HWND at physical DPI here too.
            if !profile.approved(monitor_bounds) {
                return Err(Error::from_hresult(
                    windows::Win32::Foundation::E_ACCESSDENIED,
                ));
            }
            profile.stamp(DeviceStep::Monitor);
        }
        #[cfg(feature = "adapter-profile")]
        let explicit = match &mut experiment {
            Some(probe) => probe.choose(monitor)?,
            None => None,
        };
        #[cfg(not(feature = "adapter-profile"))]
        let preferred = minimum_power();
        on_selected()?;
        let open =
            move |adapter: Option<&windows::Win32::Graphics::Dxgi::IDXGIAdapter>| -> Result<_> {
                let mut device = None;
                let mut context = None;
                // SAFETY: The adapter is borrowed for this creation call. For
                // an explicit adapter, D3D11 requires DRIVER_TYPE_UNKNOWN.
                unsafe {
                    D3D11CreateDevice(
                        adapter,
                        if adapter.is_some() {
                            windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN
                        } else {
                            D3D_DRIVER_TYPE_HARDWARE
                        },
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        None,
                        Some(&mut context),
                    )?;
                }
                let fail = || Error::from_hresult(windows::Win32::Foundation::E_FAIL);
                let device = device.ok_or_else(fail)?;
                let context = context.ok_or_else(fail)?;
                #[cfg(feature = "prepare-profile")]
                if let Some(profile) = &mut profile {
                    profile.stamp(DeviceStep::Device);
                }
                let dxgi: IDXGIDevice = device.cast()?;
                #[cfg(feature = "adapter-profile")]
                if let Some(probe) = experiment {
                    probe.confirm(monitor, &dxgi)?;
                }
                #[cfg(feature = "prepare-profile")]
                if let Some(profile) = &mut profile {
                    profile.stamp(DeviceStep::Dxgi);
                }
                let winrt: IDirect3DDevice =
                    unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
                #[cfg(feature = "prepare-profile")]
                if let Some(profile) = &mut profile {
                    profile.stamp(DeviceStep::WinRt);
                }
                super::runtime::keep_code_loaded()?;
                #[cfg(feature = "prepare-profile")]
                if let Some(profile) = &mut profile {
                    profile.stamp(DeviceStep::WgcLibrary);
                }
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: (roi.right - roi.left) as u32,
                    Height: (roi.bottom - roi.top) as u32,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..Default::default()
                };
                let mut staging = None;
                unsafe {
                    device.CreateTexture2D(&desc, None, Some(&mut staging))?;
                }
                #[cfg(feature = "prepare-profile")]
                if let Some(profile) = &mut profile {
                    profile.stamp(DeviceStep::Staging);
                }
                Ok((staging.ok_or_else(fail)?, context, device, winrt))
            };
        #[cfg(not(feature = "adapter-profile"))]
        let graphics = prefer_then_default(preferred.as_deref(), open)?;
        #[cfg(feature = "adapter-profile")]
        let graphics = open(explicit.as_deref())?;
        let (staging, context, device, winrt) = graphics;
        Ok(Self {
            include_cursor: !clean && !cfg!(feature = "native-tests"),
            staging,
            context,
            device,
            winrt,
            monitor,
            monitor_rect: info.rcMonitor,
            roi,
            _apartment: apartment,
            _dpi: dpi,
        })
    }
    fn monitor_info(&self) -> Result<MONITORINFO> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !unsafe { GetMonitorInfoW(self.monitor, &mut info) }.as_bool()
            || self.monitor_rect != info.rcMonitor
        {
            return Err(Error::new(
                windows::Win32::Foundation::E_FAIL,
                "Recording monitor layout changed",
            ));
        }
        Ok(info)
    }

    pub(super) fn bind(&self) -> Result<Target> {
        let b = self.monitor_rect;
        Target::bind_requested(
            self.roi,
            Rect::new(b.left, b.top, b.right, b.bottom),
            Some(self.monitor),
        )
    }

    pub(super) fn start(
        &self,
        notice: std::sync::Arc<Notice>,
        grant: i64,
        target: &Target,
    ) -> Result<Capture<'_>> {
        let info = self.monitor_info()?;
        if target.monitor_identity != self.monitor.0 as usize || target.bounds != info.rcMonitor {
            return Err(Error::from_hresult(
                windows::Win32::Foundation::E_ACCESSDENIED,
            ));
        }
        #[cfg(feature = "native-tests")]
        super::guarded::window(info.rcMonitor)?;
        let item = &target.item;
        let size = item.Size()?;
        if size.Width != info.rcMonitor.right - info.rcMonitor.left
            || size.Height != info.rcMonitor.bottom - info.rcMonitor.top
        {
            return Err(Error::from_hresult(
                windows::Win32::Foundation::E_INVALIDARG,
            ));
        }
        let pool = activation::create_pool(
            &self.winrt,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )?;
        let session = pool.CreateCaptureSession(item)?;
        session.SetIsCursorCaptureEnabled(self.include_cursor)?;
        if session.IsCursorCaptureEnabled()? != self.include_cursor {
            return Err(Error::from_hresult(
                windows::Win32::Foundation::E_ACCESSDENIED,
            ));
        }
        session.SetIsBorderRequired(false)?;
        if session.MinUpdateInterval().is_ok() {
            session.SetMinUpdateInterval(windows::Foundation::TimeSpan { Duration: 0 })?;
        }
        let subscription = Subscription::new(&pool, item, &notice)?;
        let mut stream = Capture {
            prepared: self,
            closed: false,
            subscription: Some(subscription),
            _notice: notice,
            session,
            pool,
            size,
            opened: 0,
        };
        stream.authorize(grant)?;
        Ok(stream)
    }
}

impl Capture<'_> {
    /// The first grant starts the session. A later grant for the same
    /// immutable item replaces the pool's backing surfaces in place.
    /// No checked-out frame may span this method: read and refresh run
    /// serially on the single producer, and read always closes its frame.
    pub fn authorize(&mut self, grant: i64) -> Result<()> {
        if self.closed || !self._notice.consume() {
            return Err(Error::from_hresult(windows::Win32::Foundation::RO_E_CLOSED));
        }
        let denied = || Error::from_hresult(windows::Win32::Foundation::E_ACCESSDENIED);
        let now = qpc_100ns()?;
        if grant <= self.opened || grant > now {
            return Err(denied());
        }
        if self.opened == 0 {
            self.session.StartCapture()?;
            self.opened = now;
        } else {
            #[cfg(feature = "native-tests")]
            super::guarded::window(self.monitor_rect)?;
            // Recreate discards all queued frames. Keep the same source,
            // cursor policy and one subscription. Also reject arrivals
            // timestamped before the replacement actually completed.
            self.pool.Recreate(
                &self.winrt,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                2,
                self.size,
            )?;
            let after = qpc_100ns()?;
            if after < now {
                return Err(denied());
            }
            self.opened = after;
        }
        Ok(())
    }

    pub fn texture_bytes(&self) -> u64 {
        ((self.size.Width as u64 * self.size.Height as u64) * 2
            + (self.roi.right - self.roi.left) as u64 * (self.roi.bottom - self.roi.top) as u64)
            * 4
    }

    pub fn close(&mut self) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        self.subscription.take();
        let session = self.session.Close();
        let pool = self.pool.Close();
        session.and(pool)
    }

    pub fn read(&self, out: &mut [u8], fresh_after: i64) -> Result<Option<Timing>> {
        // Re-arm the coalesced FrameArrived wake before draining. Otherwise only
        // the first callback wakes the worker and timeout polling limits real FPS.
        if !self._notice.consume() {
            return Err(Error::from_hresult(windows::Win32::Foundation::RO_E_CLOSED));
        }
        #[cfg(feature = "native-tests")]
        super::guarded::window(self.monitor_rect)?;
        unsafe {
            self.device.GetDeviceRemovedReason()?;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !unsafe { GetMonitorInfoW(self.monitor, &mut info) }.as_bool()
            || info.rcMonitor != self.monitor_rect
        {
            return Err(Error::new(
                windows::Win32::Foundation::E_FAIL,
                "Recording monitor layout changed",
            ));
        }
        let mut latest = None;
        for _ in 0..2 {
            match self.pool.TryGetNextFrame() {
                Ok(f) => {
                    if let Some(old) = latest.replace(f) {
                        let _: Result<()> = old.Close();
                    }
                }
                // WinRT's nullable frame is projected as an S_OK error by windows-rs.
                Err(e)
                    if e.code() == HRESULT(0)
                        || e.code() == windows::Win32::Foundation::E_BOUNDS =>
                {
                    break;
                }
                Err(e) => return Err(e),
            }
        }
        let Some(frame) = latest else { return Ok(None) };
        let result = (|| {
            let time = frame.SystemRelativeTime()?.Duration;
            if time < self.opened.max(fresh_after) {
                return Ok(None);
            }
            if frame.ContentSize()? != self.size {
                return Err(Error::new(
                    windows::Win32::Foundation::E_FAIL,
                    "Recording dimensions changed",
                ));
            }
            let received = Instant::now();
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            let source: ID3D11Texture2D = unsafe { access.GetInterface()? };
            let x = (self.roi.left - self.monitor_rect.left) as u32;
            let y = (self.roi.top - self.monitor_rect.top) as u32;
            let width = (self.roi.right - self.roi.left) as usize;
            let height = (self.roi.bottom - self.roi.top) as usize;
            if out.len() != width * height * 4 {
                return Err(Error::from_hresult(
                    windows::Win32::Foundation::E_INVALIDARG,
                ));
            }
            let area = D3D11_BOX {
                left: x,
                top: y,
                front: 0,
                right: x + width as u32,
                bottom: y + height as u32,
                back: 1,
            };
            unsafe {
                self.context.CopySubresourceRegion(
                    &self.staging,
                    0,
                    0,
                    0,
                    0,
                    &source,
                    0,
                    Some(&area),
                );
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                self.context
                    .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                if mapped.pData.is_null() || (mapped.RowPitch as usize) < width * 4 {
                    self.context.Unmap(&self.staging, 0);
                    return Err(Error::from_hresult(windows::Win32::Foundation::E_FAIL));
                }
                // SAFETY: Texture dimensions, pitch, destination and region
                // are validated; this worker exclusively owns the map.
                for row in 0..height {
                    std::ptr::copy_nonoverlapping(
                        mapped
                            .pData
                            .cast::<u8>()
                            .add(row * mapped.RowPitch as usize),
                        out.as_mut_ptr().add(row * width * 4),
                        width * 4,
                    );
                }
                self.context.Unmap(&self.staging, 0);
            }
            Ok(Some(Timing {
                source_100ns: time,
                received,
                read_ms: received.elapsed().as_secs_f64() * 1000.,
            }))
        })();
        let close = frame.Close();
        result.and_then(|v| close.map(|_| v))
    }
}
impl Drop for Capture<'_> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
mod policy_tests {
    use super::prefer_then_default;
    use windows::Win32::Foundation::E_FAIL;

    #[test]
    fn physical_coordinates_restore_both_thread_contexts() {
        use super::Dpi;
        use windows::Win32::UI::HiDpi::*;

        std::thread::spawn(|| {
            // SAFETY: Change only this private thread, which owns no windows.
            let old = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE) };
            assert!(!old.0.is_null());
            let _restore = Dpi(old);
            let check = |expected| {
                // SAFETY: Read-only comparison of the current thread context.
                assert!(unsafe {
                    AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), expected).as_bool()
                });
            };
            check(DPI_AWARENESS_CONTEXT_UNAWARE);
            {
                let _device = Dpi::physical().unwrap();
                check(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                {
                    let _target = Dpi::physical().unwrap();
                    check(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                }
                check(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            }
            check(DPI_AWARENESS_CONTEXT_UNAWARE);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn optional_hardware_falls_back_once_before_streaming() {
        for (candidate, works, implicit, expected, success) in [
            (None, true, true, vec![None], true),
            (None, false, false, vec![None], false),
            (Some(3), true, false, vec![Some(3)], true),
            (Some(3), false, true, vec![Some(3), None], true),
            (Some(3), false, false, vec![Some(3), None], false),
        ] {
            let mut attempts = Vec::new();
            let result = prefer_then_default(candidate.as_ref(), |choice| {
                attempts.push(choice.copied());
                if choice.map_or(implicit, |_| works) {
                    Ok(())
                } else {
                    Err(windows::core::Error::from_hresult(E_FAIL))
                }
            });
            assert_eq!(result.is_ok(), success);
            assert_eq!(attempts, expected);
        }
    }
}
