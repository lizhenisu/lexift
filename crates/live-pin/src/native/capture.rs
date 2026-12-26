//! Only the validated top-level window is captured. A clipped window pin
//! follows its original client-area coordinates across moves and DPI changes.
use super::{
    arrival::{Notice, Subscription},
    runtime,
    transport::{Slot as Shared, Target},
};
use crate::{Failure, Geometry, POOL_SIZE, Pause, Request, Slot, protocol::Message};
use lexift_capture::Rect;
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{E_BOUNDS, E_FAIL, HMODULE, HWND, POINT, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Dxgi::{Common::*, IDXGIDevice},
            Gdi::ClientToScreen,
        },
        System::{
            Performance::*,
            WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop, *},
        },
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{Error, HRESULT, HSTRING, Interface, Result as NativeResult, RuntimeName},
};
const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const PERIOD: Duration = Duration::from_nanos(33_333_333);
const STARTUP: Duration = Duration::from_secs(3);

fn unavailable(_: Error) -> Failure {
    Failure::Unavailable
}
fn bad() -> Error {
    Error::from_hresult(E_FAIL)
}
fn now() -> NativeResult<i64> {
    let (mut counter, mut frequency) = (0, 0);
    // SAFETY: QPC outputs are independent initialized i64 values.
    unsafe {
        QueryPerformanceCounter(&mut counter)?;
        QueryPerformanceFrequency(&mut frequency)?;
    }
    if frequency <= 0 {
        return Err(bad());
    }
    Ok((i128::from(counter) * 10_000_000 / i128::from(frequency)) as i64)
}
fn geometry(hwnd: HWND) -> Option<Geometry> {
    let (mut frame, mut client, mut anchor) = (RECT::default(), RECT::default(), POINT::default());
    // SAFETY: Window functions validate HWND. The DWM output type and size
    // exactly match DWMWA_EXTENDED_FRAME_BOUNDS.
    let dpi = unsafe {
        GetClientRect(hwnd, &mut client).ok()?;
        if !ClientToScreen(hwnd, &mut anchor).as_bool() {
            return None;
        }
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut frame).cast(),
            size_of_val(&frame) as u32,
        )
        .ok()?;
        GetDpiForWindow(hwnd)
    };
    Some(Geometry {
        frame: Rect::new(frame.left, frame.top, frame.right, frame.bottom),
        client: Rect::new(
            anchor.x,
            anchor.y,
            anchor.x.checked_add(client.right)?,
            anchor.y.checked_add(client.bottom)?,
        ),
        dpi,
    })
}
fn minimized(hwnd: HWND) -> bool {
    // SAFETY: These queries never access a process's private memory.
    unsafe { IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Matches the successful RoInitialize on this worker only.
        unsafe { RoUninitialize() }
    }
}
struct Source {
    events: Option<Subscription>,
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    runtime: IDirect3DDevice,
    staging: Option<(ID3D11Texture2D, [u32; 2])>,
    extent: SizeInt32,
    notice: Arc<Notice>,
}
impl Drop for Source {
    fn drop(&mut self) {
        self.events.take();
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
fn extent(slot: Slot) -> SizeInt32 {
    SizeInt32 {
        Width: slot.surface.right,
        Height: slot.surface.bottom,
    }
}
impl Source {
    fn open(hwnd: HWND, slot: Slot, target: &Target) -> NativeResult<Self> {
        let (mut device, mut context) = (None, None);
        // SAFETY: Valid D3D11 output pointers, BGRA support, local device context.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let device = device.ok_or_else(bad)?;
        let context = context.ok_or_else(bad)?;
        let dxgi: IDXGIDevice = device.cast()?;
        // SAFETY: The DXGI interface belongs to this worker's device.
        let runtime: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        runtime::keep_code_loaded()?;
        // SAFETY: MTA lifetime encloses all factory, session and callback handles.
        let interop: IGraphicsCaptureItemInterop =
            unsafe { RoGetActivationFactory(&HSTRING::from(GraphicsCaptureItem::NAME))? };
        if !target.current() {
            return Err(bad());
        }
        // SAFETY: HWND/PID/thread identity belongs to the validated request.
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(hwnd)? };
        let size = item.Size()?;
        if size != extent(slot) || !target.current() {
            return Err(bad());
        }
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &runtime,
            FORMAT,
            POOL_SIZE as i32,
            size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        session.SetIsBorderRequired(false)?;
        if session.MinUpdateInterval().is_ok() {
            session.SetMinUpdateInterval(windows::Foundation::TimeSpan { Duration: 0 })?;
        }
        let owner = thread::current();
        let notice = Notice::new(move || owner.unpark());
        let events = Subscription::new(&pool, &item, &notice)?;
        if !target.current() {
            return Err(bad());
        }
        session.StartCapture()?;
        Ok(Self {
            events: Some(events),
            session,
            pool,
            device,
            context,
            runtime,
            staging: None,
            extent: size,
            notice,
        })
    }
    fn prepare(&mut self, slot: Slot) -> NativeResult<()> {
        let size = extent(slot);
        if size != self.extent {
            self.pool
                .Recreate(&self.runtime, FORMAT, POOL_SIZE as i32, size)?;
            self.extent = size;
        }
        let shape = [slot.crop.width(), slot.crop.height()];
        if self.staging.as_ref().is_some_and(|s| s.1 == shape) {
            return Ok(());
        }
        self.staging = None;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: shape[0],
            Height: shape[1],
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
        let mut texture = None;
        // SAFETY: Budget and physical crop were validated before allocation.
        unsafe {
            self.device
                .CreateTexture2D(&desc, None, Some(&mut texture))?;
        }
        self.staging = Some((texture.ok_or_else(bad)?, shape));
        Ok(())
    }
    fn latest(&self) -> NativeResult<Option<Direct3D11CaptureFrame>> {
        let mut latest = None;
        for _ in 0..POOL_SIZE {
            match self.pool.TryGetNextFrame() {
                Ok(frame) => {
                    if let Some(older) = latest.replace(frame) {
                        older.Close()?;
                    }
                }
                Err(e) if matches!(e.code(), HRESULT(0) | E_BOUNDS) => break,
                Err(e) => return Err(e),
            }
        }
        Ok(latest)
    }
    fn sample(&self, slot: Slot, out: &mut [u8], fresh: i64) -> NativeResult<bool> {
        let Some(frame) = self.latest()? else {
            return Ok(false);
        };
        let result = (|| {
            if frame.ContentSize()? != self.extent || frame.SystemRelativeTime()?.Duration < fresh {
                return Ok(false);
            }
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            // SAFETY: WGC was configured for BGRA8 D3D11 textures.
            let source: ID3D11Texture2D = unsafe { access.GetInterface()? };
            let (target, [width, height]) = self.staging.as_ref().ok_or_else(bad)?;
            let stride = *width as usize * 4;
            if out.len() != stride * (*height as usize) {
                return Err(bad());
            }
            let b = slot.crop;
            let area = D3D11_BOX {
                left: b.left as u32,
                top: b.top as u32,
                right: b.right as u32,
                bottom: b.bottom as u32,
                front: 0,
                back: 1,
            };
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            // SAFETY: Output descriptor and source interface live on this worker.
            unsafe {
                source.GetDesc(&mut desc);
            }
            if desc.Width < area.right
                || desc.Height < area.bottom
                || desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
            {
                return Err(bad());
            }
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            // SAFETY: A bounded crop is copied to a matching staging texture.
            // Map blocks until complete. No pointer survives the single Unmap.
            unsafe {
                self.context
                    .CopySubresourceRegion(target, 0, 0, 0, 0, &source, 0, Some(&area));
                self.context
                    .Map(target, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                let valid = !mapped.pData.is_null() && mapped.RowPitch as usize >= stride;
                if valid {
                    for (y, row) in out.chunks_exact_mut(stride).enumerate() {
                        std::ptr::copy_nonoverlapping(
                            mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize),
                            row.as_mut_ptr(),
                            stride,
                        );
                    }
                }
                self.context.Unmap(target, 0);
                if !valid {
                    return Err(bad());
                }
                self.device.GetDeviceRemovedReason()?;
            }
            Ok(true)
        })();
        frame.Close()?;
        result
    }
}

pub(super) fn run(
    request: Request,
    target: &Target,
    shared: &mut Shared,
    stopping: impl Fn() -> bool,
    mut send: impl FnMut(Message) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let hwnd = HWND(target.token as _);
    // SAFETY: Dedicated short-lived worker. No app or third-party UI is hosted
    // on its thread. Physical coordinates are required for the entire stream.
    unsafe {
        // A DPI-unaware thread can return -1. Only null means failure.
        if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            .0
            .is_null()
        {
            return Err(Failure::Unavailable);
        }
        RoInitialize(RO_INIT_MULTITHREADED).map_err(unavailable)?;
    }
    let _apartment = Apartment;
    if !target.current() || minimized(hwnd) {
        return Err(Failure::Changed);
    }
    let initial = geometry(hwnd).ok_or(Failure::Changed)?;
    let region = initial.accept(request)?;
    let first = region.project(initial, 0).map_err(|_| Failure::Limit)?;
    let mut fresh = now().map_err(unavailable)?;
    if stopping() {
        return Err(Failure::Cancelled);
    }
    let mut source = Source::open(hwnd, first, target).map_err(unavailable)?;
    let start = Instant::now();
    let mut deadline = start;
    let mut previous = 0;
    let mut confirmed = Some(Ok(first));
    loop {
        if stopping() {
            return Err(Failure::Cancelled);
        }
        if !target.current() || !source.notice.consume() {
            return Ok(());
        }
        if previous == 0 && start.elapsed() > STARTUP {
            return Err(Failure::Unavailable);
        }
        let state = if minimized(hwnd) {
            Err(Pause::Minimized)
        } else {
            region.project(geometry(hwnd).ok_or(Failure::Changed)?, previous)
        };
        if confirmed != Some(state) {
            confirmed = Some(state);
            fresh = now().map_err(unavailable)?;
            if let Err(reason) = state {
                send(Message::Pause(reason))?;
            }
        }
        let Ok(slot) = state else {
            // A minimized or shrunken window may stop generating arrivals.
            // Recheck identity/geometry at low frequency until restoration.
            thread::park_timeout(Duration::from_millis(200));
            continue;
        };
        source.prepare(slot).map_err(unavailable)?;
        let moment = Instant::now();
        if moment < deadline {
            thread::park_timeout(deadline - moment);
            continue;
        }
        if stopping() {
            return Err(Failure::Cancelled);
        }
        if !source
            .sample(slot, shared.writable(slot.bytes)?, fresh)
            .map_err(unavailable)?
        {
            // FrameArrived and Closed wake this wait. Bound the wait for a
            // minimize or DPI change on a source with entirely static content.
            thread::park_timeout(Duration::from_millis(150));
            continue;
        }
        if !target.current()
            || minimized(hwnd)
            || geometry(hwnd).and_then(|g| region.project(g, previous).ok()) != Some(slot)
        {
            continue;
        }
        if stopping() {
            return Err(Failure::Cancelled);
        }
        previous = slot.bytes;
        deadline = (deadline + PERIOD).max(moment + PERIOD / 2);
        send(Message::Frame(slot.crop.width(), slot.crop.height()))?;
    }
}
