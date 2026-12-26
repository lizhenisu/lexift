//! Capture only a guarded preview HWND. Keep one staging surface. The
//! readback exposes a decoded number and a flash bit, never an image.
use crate::{
    activation,
    arrival::{Notice, Subscription},
    fixture::Fixture,
    runtime,
};
use std::{
    io::Write,
    sync::mpsc::{RecvTimeoutError, sync_channel},
    time::{Duration, Instant},
};
use windows::{
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{E_BOUNDS, E_FAIL, HMODULE},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::*, IDXGIDevice},
        },
        System::{
            Performance::*,
            WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop, *},
        },
        UI::HiDpi::*,
    },
    core::*,
};

fn failed() -> Error {
    Error::from_hresult(E_FAIL)
}

struct Apartment(DPI_AWARENESS_CONTEXT);
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: The initialized MTA is the main thread of this test process.
        unsafe {
            RoUninitialize();
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}

struct Session {
    stream: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.stream.Close();
        let _ = self.pool.Close();
    }
}

struct Readback {
    context: ID3D11DeviceContext,
    staging: ID3D11Texture2D,
    area: D3D11_BOX,
    scale: f64,
}
impl Readback {
    fn new(
        context: ID3D11DeviceContext,
        device: &ID3D11Device,
        size: SizeInt32,
        fixture: &Fixture,
    ) -> Result<Self> {
        let (x, y, scale) = fixture.image(size)?;
        let left = x.round() as u32;
        let top = y.round() as u32;
        let width = (640. * scale).round() as u32;
        let height = (226. * scale).round() as u32;
        if x < 0.
            || y < 0.
            || left + width > size.Width as u32
            || top + height > size.Height as u32
            || !(1.0..=2.3).contains(&scale)
        {
            return Err(failed());
        }
        let area = D3D11_BOX {
            left,
            top,
            front: 0,
            right: left + width,
            bottom: top + height,
            back: 1,
        };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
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
        // SAFETY: Bounded, read-only texture with the same pixel format as WGC.
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut staging))?;
        }
        Ok(Self {
            context,
            staging: staging.ok_or_else(failed)?,
            area,
            scale,
        })
    }

    fn read(&self, frame: &Direct3D11CaptureFrame) -> Result<(u32, bool)> {
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: The pool size and region are checked before every copy.
        unsafe {
            let texture: ID3D11Texture2D = access.GetInterface()?;
            let mut description = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut description);
            if description.Width < self.area.right
                || description.Height < self.area.bottom
                || description.Format != DXGI_FORMAT_B8G8R8A8_UNORM
            {
                return Err(failed());
            }
            self.context.CopySubresourceRegion(
                &self.staging,
                0,
                0,
                0,
                0,
                &texture,
                0,
                Some(&self.area),
            );
            self.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        }
        let proof = self.proof(&mapped);
        // SAFETY: proof borrows the mapping synchronously and retains no pixels.
        unsafe {
            self.context.Unmap(&self.staging, 0);
        }
        proof
    }
    fn proof(&self, mapped: &D3D11_MAPPED_SUBRESOURCE) -> Result<(u32, bool)> {
        let w = self.area.right - self.area.left;
        let h = self.area.bottom - self.area.top;
        if mapped.pData.is_null() || mapped.RowPitch < w * 4 || mapped.RowPitch > 64 * 1024 {
            return Err(failed());
        }
        let pixel = |x: u32, y: u32| -> Result<[u8; 3]> {
            let x = (f64::from(x) * self.scale).round() as u32;
            let y = (f64::from(y) * self.scale).round() as u32;
            if x >= w || y >= h {
                return Err(failed());
            }
            let offset = (y * mapped.RowPitch + x * 4) as usize;
            // SAFETY: BGRA mapping and both coordinates were validated.
            let p = unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>().add(offset), 3) };
            Ok([p[2], p[1], p[0]])
        };
        for (x, channel) in [(201, 0), (330, 1), (465, 2)] {
            for (i, b) in pixel(x, 105)?.iter().enumerate() {
                if (i == channel && *b < 182) || (i != channel && *b > 76) {
                    return Err(failed());
                }
            }
        }
        let binary = |x, y| -> Result<bool> {
            let rgb = pixel(x, y)?;
            if rgb.iter().all(|v| *v > 200) {
                Ok(true)
            } else if rgb.iter().all(|v| *v < 55) {
                Ok(false)
            } else {
                Err(failed())
            }
        };
        let mut id = 0u32;
        for i in 0..18 {
            let a = binary(16 + 32 * i, 23)?;
            if a != binary(106 + 24 * i, 214)? {
                return Err(failed());
            }
            id |= u32::from(a) << i;
        }
        Ok((id, binary(72, 105)?))
    }
}

fn stamp() -> Result<i64> {
    let (mut tick, mut frequency) = (0, 0);
    // SAFETY: QPC and WGC SystemRelativeTime share the system counter.
    unsafe {
        QueryPerformanceCounter(&mut tick)?;
        QueryPerformanceFrequency(&mut frequency)?;
    }
    Ok((i128::from(tick) * 10_000_000 / i128::from(frequency)) as i64)
}

pub fn run(
    first_frame: impl FnOnce(std::sync::Arc<Notice>),
    cancelled: impl Fn() -> bool,
) -> Result<()> {
    let mut first_frame = Some(first_frame);
    // SAFETY: Single-purpose helper with a private MTA and dedicated device.
    let _apt = unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
        let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if previous.0.is_null() {
            RoUninitialize();
            return Err(failed());
        }
        Apartment(previous)
    };
    let target = Fixture::parse()?;
    eprintln!("authorized");
    let (mut device, mut context) = (None, None);
    // SAFETY: Owned device and native COM projections remain on this thread.
    let (device, context, winrt) = unsafe {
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
        let device = device.ok_or_else(failed)?;
        let dxgi: IDXGIDevice = device.cast()?;
        let winrt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
        (device, context.ok_or_else(failed)?, winrt)
    };
    runtime::keep_code_loaded()?;
    target.check()?;
    // SAFETY: The sole approved HWND is checked immediately before requesting
    // its item. There is no path to a desktop or display capture.
    let item: GraphicsCaptureItem = unsafe {
        let api: IGraphicsCaptureItemInterop =
            RoGetActivationFactory(&HSTRING::from(GraphicsCaptureItem::NAME))?;
        api.CreateForWindow(target.window)?
    };
    let size = item.Size()?;
    if !(800..=1500).contains(&size.Width) || !(620..=1200).contains(&size.Height) {
        return Err(failed());
    }
    let readback = Readback::new(context, &device, size, &target)?;
    eprintln!("surface");
    let pool =
        activation::create_pool(&winrt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
    let session = Session {
        stream: pool.CreateCaptureSession(&item)?,
        pool,
    };
    session.stream.SetIsCursorCaptureEnabled(false)?;
    session.stream.SetIsBorderRequired(false)?;
    if session.stream.MinUpdateInterval().is_ok() {
        session
            .stream
            .SetMinUpdateInterval(windows::Foundation::TimeSpan { Duration: 0 })?;
    }
    let (tx, rx) = sync_channel(1);
    let notice = Notice::new(move || {
        let _ = tx.try_send(());
    });
    let _subscription = Subscription::new(&session.pool, &item, &notice)?;
    target.check()?;
    let opened = stamp()?;
    session.stream.StartCapture()?;
    eprintln!("started");
    let mut until = Instant::now() + Duration::from_secs(3);
    let mut last = None;
    let mut count = 0;
    let mut samples = 0;
    while Instant::now() < until {
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(()) if notice.consume() && !cancelled() => {}
            Err(RecvTimeoutError::Timeout) => break,
            _ => return Err(failed()),
        }
        for _ in 0..2 {
            let frame = match session.pool.TryGetNextFrame() {
                Ok(frame) => frame,
                Err(error) if error.code() == HRESULT(0) || error.code() == E_BOUNDS => break,
                Err(error) => return Err(error),
            };
            let result = (|| {
                target.check()?;
                let time = frame.SystemRelativeTime()?.Duration;
                if time < opened {
                    return Ok(None);
                }
                if frame.ContentSize()? != size {
                    return Err(failed());
                }
                let proof = readback.read(&frame)?;
                target.check()?;
                Ok(Some((time, stamp()?, proof)))
            })();
            frame.Close()?;
            let Some((time, now, proof)) = result? else {
                continue;
            };
            samples += 1;
            if samples > target.sample_limit {
                return Err(failed());
            }
            if Some(proof) == last {
                continue;
            }
            if count >= target.frame_limit {
                return Err(failed());
            }
            let tag = if last.is_none() {
                if let Some(ready) = first_frame.take() {
                    ready(notice.clone());
                }
                until = Instant::now() + target.duration;
                "ready"
            } else {
                "show"
            };
            println!("{tag} {time} {now} {} {}", proof.0, u8::from(proof.1));
            std::io::stdout().flush().map_err(|_| failed())?;
            last = Some(proof);
            count += 1;
        }
    }
    target.check()?;
    if count < 8 {
        return Err(failed());
    }
    println!("done {samples} {count}");
    Ok(())
}
