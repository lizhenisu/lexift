//! A bounded single-frame readback from this probe's own parent card.
//! No picker, source token input, monitor capture or cursor is accepted.
use super::{AREA, Card, Check, INSET, PIXELS, SIZE, STRIDE, cards, require};
use std::time::{Duration, Instant};
use windows::{
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
            GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{E_BOUNDS, FreeLibrary, HMODULE, HWND},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                IDXGIDevice,
            },
        },
        System::{
            LibraryLoader::{
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN,
                GetModuleHandleExW, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
            },
            WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop, *},
        },
    },
    core::{HRESULT, HSTRING, Interface, PCWSTR, RuntimeName, w},
};

const EXTENT: SizeInt32 = SizeInt32 {
    Width: SIZE.0,
    Height: SIZE.1,
};
pub(super) struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: One successful initialization on the same UI thread.
        unsafe { RoUninitialize() };
    }
}
impl Apartment {
    pub(super) fn open() -> Check<Self> {
        // SAFETY: One short-lived probe process. Keep the system WGC code
        // mapped through asynchronous teardown; no device or callbacks leak.
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).map_err(|_| "wgc-apartment")?;
            let owner = Self;
            let module = LoadLibraryExW(
                w!("GraphicsCapture.dll"),
                None,
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
            .map_err(|_| "wgc-module")?;
            let mut pinned = HMODULE::default();
            let pin = GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                PCWSTR(module.0.cast()),
                &mut pinned,
            );
            FreeLibrary(module).map_err(|_| "wgc-module")?;
            pin.map_err(|_| "wgc-module")?;
            require(pinned == module, "wgc-module")?;
            require(
                GraphicsCaptureSession::IsSupported().map_err(|_| "wgc-api")?,
                "wgc-unsupported",
            )?;
            Ok(owner)
        }
    }

    pub(super) fn read(&self, card: &Card) -> Check<Vec<u8>> {
        let (mut device, mut context) = (None, None);
        // SAFETY: The graphics device and immediate context are local to
        // this function. No adapter, shared handle or caller-supplied DLL.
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
            )
            .map_err(|_| "wgc-device")?;
        }
        let device = device.ok_or("wgc-device")?;
        let context = context.ok_or("wgc-context")?;
        let dxgi: IDXGIDevice = device.cast().map_err(|_| "wgc-dxgi")?;
        // SAFETY: The device and factory are created in this apartment.
        let runtime: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .and_then(|base| base.cast())
            .map_err(|_| "wgc-runtime")?;
        let interop: IGraphicsCaptureItemInterop =
            unsafe { RoGetActivationFactory(&HSTRING::from(GraphicsCaptureItem::NAME)) }
                .map_err(|_| "wgc-factory")?;
        let owner = card.checked()?;
        // SAFETY: This exact non-null, fixed-size card and all its children
        // were created and just revalidated on this process's current thread.
        let item: GraphicsCaptureItem =
            unsafe { interop.CreateForWindow(HWND(owner)) }.map_err(|_| "wgc-item")?;
        require(item.Size().ok() == Some(EXTENT), "wgc-size")?;
        require(card.checked()? == owner, "card-replaced")?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &runtime,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            EXTENT,
        )
        .map_err(|_| "wgc-pool")?;
        let mut capture = Capture {
            pool,
            session: None,
            closed: false,
        };
        let session = capture
            .pool
            .CreateCaptureSession(&item)
            .map_err(|_| "wgc-session")?;
        capture.session = Some(session.clone());
        session
            .SetIsCursorCaptureEnabled(false)
            .map_err(|_| "wgc-cursor")?;
        require(
            session.IsCursorCaptureEnabled().ok() == Some(false),
            "wgc-cursor",
        )?;
        require(card.checked()? == owner, "card-replaced")?;
        session.StartCapture().map_err(|_| "wgc-start")?;
        let frame = capture.frame(card)?;
        let result = pixels(card, &device, &context, &frame);
        frame.Close().map_err(|_| "wgc-frame-close")?;
        capture.close()?;
        result
    }
}

struct Capture {
    pool: Direct3D11CaptureFramePool,
    session: Option<GraphicsCaptureSession>,
    closed: bool,
}
impl Drop for Capture {
    fn drop(&mut self) {
        if !self.closed {
            let _ = self.close();
        }
    }
}
impl Capture {
    fn close(&mut self) -> Check<()> {
        let session = self
            .session
            .take()
            .is_none_or(|value| value.Close().is_ok());
        let pool = self.pool.Close().is_ok();
        self.closed = true;
        require(session && pool, "wgc-close")
    }
    fn frame(&self, card: &Card) -> Check<Direct3D11CaptureFrame> {
        let deadline = Instant::now() + Duration::from_secs(3);
        // No background poller survives the one-shot probe. Pump our own UI
        // queue and fence the compositor on each bounded admission attempt.
        for _ in 0..180 {
            cards::settle()?;
            card.checked()?;
            if Instant::now() >= deadline {
                break;
            }
            match self.pool.TryGetNextFrame() {
                Ok(frame) => return Ok(frame),
                Err(error) if matches!(error.code(), HRESULT(0) | E_BOUNDS) => {
                    std::thread::sleep(Duration::from_millis(6));
                }
                Err(_) => return Err("wgc-frame"),
            }
        }
        Err("wgc-timeout")
    }
}

fn pixels(
    card: &Card,
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    frame: &Direct3D11CaptureFrame,
) -> Check<Vec<u8>> {
    card.checked()?;
    require(frame.ContentSize().ok() == Some(EXTENT), "wgc-resize")?;
    let access: IDirect3DDxgiInterfaceAccess = frame
        .Surface()
        .and_then(|surface| surface.cast())
        .map_err(|_| "wgc-access")?;
    // SAFETY: This free-threaded pool supplies D3D11 BGRA8 textures only.
    let source: ID3D11Texture2D = unsafe { access.GetInterface() }.map_err(|_| "wgc-texture")?;
    let mut original = D3D11_TEXTURE2D_DESC::default();
    unsafe { source.GetDesc(&mut original) };
    require(
        original.Width == SIZE.0 as u32
            && original.Height == SIZE.1 as u32
            && original.Format == DXGI_FORMAT_B8G8R8A8_UNORM
            && original.SampleDesc.Count == 1,
        "wgc-description",
    )?;
    let region = AREA.offset(INSET);
    let area = D3D11_BOX {
        left: region.left as u32,
        top: region.top as u32,
        right: region.right as u32,
        bottom: region.bottom as u32,
        front: 0,
        back: 1,
    };
    let desc = D3D11_TEXTURE2D_DESC {
        Width: AREA.width(),
        Height: AREA.height(),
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
    let mut bitmap = None;
    let mut output = vec![0; PIXELS * 4];
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: Fixed-size validated ROI and staging texture. Every pixel is
    // copied before unmapping. Alpha is preserved and the pitch is bounded.
    unsafe {
        device
            .CreateTexture2D(&desc, None, Some(&mut bitmap))
            .map_err(|_| "wgc-staging")?;
        let target = bitmap.ok_or("wgc-staging")?;
        context.CopySubresourceRegion(&target, 0, 0, 0, 0, &source, 0, Some(&area));
        context
            .Map(&target, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .map_err(|_| "wgc-map")?;
        let pitch = mapped.RowPitch as usize;
        let valid = !mapped.pData.is_null() && (STRIDE..=65536).contains(&pitch);
        if valid {
            for (y, row) in output.as_chunks_mut::<STRIDE>().0.iter_mut().enumerate() {
                std::ptr::copy_nonoverlapping(
                    mapped.pData.cast::<u8>().add(y * pitch),
                    row.as_mut_ptr(),
                    STRIDE,
                );
            }
        }
        context.Unmap(&target, 0);
        require(valid, "wgc-stride")?;
        device
            .GetDeviceRemovedReason()
            .map_err(|_| "wgc-device-lost")?;
    }
    card.checked()?;
    for pixel in output.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(output)
}
