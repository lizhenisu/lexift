//! Create a free-threaded frame pool without an apartment-global factory.
use windows::{
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, IDirect3D11CaptureFramePoolStatics2},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::System::WinRT::RoGetActivationFactory,
    core::{HSTRING, Interface, Result, RuntimeName},
};

/// The caller's capture backend owns an active apartment. Keep its factory local
/// to this call and use the published interface ABI, without a process-wide cache.
pub(crate) fn create_pool(
    device: &IDirect3DDevice,
    format: DirectXPixelFormat,
    buffers: i32,
    size: SizeInt32,
) -> Result<Direct3D11CaptureFramePool> {
    super::runtime::keep_code_loaded()?;
    unsafe {
        let factory: IDirect3D11CaptureFramePoolStatics2 =
            RoGetActivationFactory(&HSTRING::from(Direct3D11CaptureFramePool::NAME))?;
        let mut pool = core::ptr::null_mut();
        (factory.vtable().CreateFreeThreaded)(
            factory.as_raw(),
            device.as_raw(),
            format,
            buffers,
            size,
            &mut pool,
        )
        .ok()?;
        windows::core::Type::from_abi(pool)
    }
}
