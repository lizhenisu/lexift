//! Media Foundation is an optional Windows component. The process must be
//! able to reach its tray, screenshot tools and settings without the feature
//! pack. Resolve the fixed ABI on first media use, on a worker MTA only.
//!
//! Keep exactly two successful system image references for process lifetime.
//! No COM object, stream, sample, startup token or decoder is global. A failed
//! attempt releases every acquired module and leaves the cache retryable.
use std::{
    ffi::{CStr, c_void},
    sync::{Mutex, OnceLock},
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_NOINTERFACE, E_POINTER, HMODULE},
        Media::{Audio::WAVEFORMATEX, MediaFoundation::*},
        System::{
            Com::CoTaskMemFree,
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32},
        },
    },
    core::{Error, GUID, HRESULT, Interface, PCSTR, PCWSTR, Result, w},
};

#[cfg(test)]
mod tests;
#[cfg(test)]
use tests::references::{free as FreeLibrary, load as LoadLibraryExW};
#[cfg(not(test))]
use windows::Win32::{Foundation::FreeLibrary, System::LibraryLoader::LoadLibraryExW};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Image {
    Platform,
    ReadWrite,
}

struct Library(HMODULE);
// SAFETY: HMODULE is a process-wide module reference. The shared library
// has no thread-local state, is immutable, and owns one loader reference.
unsafe impl Send for Library {}
// SAFETY: Concurrent symbol lookups never mutate or release this reference.
unsafe impl Sync for Library {}
impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: Exactly one matching successful LoadLibraryExW.
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

type Raw = *mut c_void;
type Out = *mut Raw;
type Proc = unsafe extern "system" fn() -> isize;
impl Library {
    fn open(image: Image) -> Result<Self> {
        let name = match image {
            Image::Platform => w!("mfplat.dll"),
            Image::ReadWrite => w!("mfreadwrite.dll"),
        };
        // SAFETY: Fixed, terminated system DLL names, no current directory.
        unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.map(Self)
    }
    fn symbol(&self, name: &CStr) -> Result<Proc> {
        // SAFETY: Name is terminated and this module reference is live.
        unsafe { GetProcAddress(self.0, PCSTR(name.as_ptr().cast())) }
            .ok_or_else(|| Error::from_hresult(E_NOINTERFACE))
    }
}

// Match the Windows SDK declarations projected by windows 0.62.2.
// Raw is a borrowed COM interface pointer. Out receives one owned reference.
type StartupFn = unsafe extern "system" fn(u32, u32) -> HRESULT;
type ShutdownFn = unsafe extern "system" fn() -> HRESULT;
type AttributesFn = unsafe extern "system" fn(Out, u32) -> HRESULT;
type FactoryFn = unsafe extern "system" fn(Out) -> HRESULT;
type BufferFn = unsafe extern "system" fn(u32, Out) -> HRESULT;
type WaveFn = unsafe extern "system" fn(Raw, *const WAVEFORMATEX, u32) -> HRESULT;
type EnumFn = unsafe extern "system" fn(
    GUID,
    u32,
    *const MFT_REGISTER_TYPE_INFO,
    *const MFT_REGISTER_TYPE_INFO,
    *mut Out,
    *mut u32,
) -> HRESULT;
type ReaderFn = unsafe extern "system" fn(PCWSTR, Raw, Out) -> HRESULT;
type WriterFn = unsafe extern "system" fn(PCWSTR, Raw, Raw, Out) -> HRESULT;

struct Table {
    startup: StartupFn,
    shutdown: ShutdownFn,
    attributes: AttributesFn,
    media_type: FactoryFn,
    buffer: BufferFn,
    sample: FactoryFn,
    wave: WaveFn,
    enumerate: EnumFn,
    reader: ReaderFn,
    writer: WriterFn,
    _images: [Library; 2],
}

impl Table {
    fn load(
        open: impl Fn(Image) -> Result<Library>,
        lookup: impl Fn(&Library, &CStr) -> Result<Proc>,
    ) -> Result<Self> {
        let platform = open(Image::Platform)?;
        let streams = open(Image::ReadWrite)?;
        macro_rules! entry {
            ($library:ident,$name:literal,$signature:ty) => {{
                let address = lookup(&$library, $name)?;
                // SAFETY: Each entry below pairs an exact SDK name with its
                // extern-system ABI. The table owns both images for all calls.
                unsafe { std::mem::transmute::<Proc, $signature>(address) }
            }};
        }
        Ok(Self {
            startup: entry!(platform, c"MFStartup", StartupFn),
            shutdown: entry!(platform, c"MFShutdown", ShutdownFn),
            attributes: entry!(platform, c"MFCreateAttributes", AttributesFn),
            media_type: entry!(platform, c"MFCreateMediaType", FactoryFn),
            buffer: entry!(platform, c"MFCreateMemoryBuffer", BufferFn),
            sample: entry!(platform, c"MFCreateSample", FactoryFn),
            wave: entry!(platform, c"MFInitMediaTypeFromWaveFormatEx", WaveFn),
            enumerate: entry!(platform, c"MFTEnumEx", EnumFn),
            reader: entry!(streams, c"MFCreateSourceReaderFromURL", ReaderFn),
            writer: entry!(streams, c"MFCreateSinkWriterFromURL", WriterFn),
            _images: [platform, streams],
        })
    }
}

#[derive(Default)]
struct Cache {
    ready: OnceLock<Table>,
    first: Mutex<()>,
}
impl Cache {
    fn acquire(&self, load: impl FnOnce() -> Result<Table>) -> Result<&Table> {
        if let Some(table) = self.ready.get() {
            return Ok(table);
        }
        let _guard = self.first.lock().map_err(|_| Error::from_hresult(E_FAIL))?;
        if let Some(table) = self.ready.get() {
            return Ok(table);
        }
        let table = load()?;
        Ok(self.ready.get_or_init(|| table))
    }
}

static CACHE: Cache = Cache {
    ready: OnceLock::new(),
    first: Mutex::new(()),
};
fn active() -> Result<&'static Table> {
    CACHE
        .ready
        .get()
        .ok_or_else(|| Error::from_hresult(MF_E_PLATFORM_NOT_INITIALIZED))
}

pub(super) struct Startup(ShutdownFn);
impl Startup {
    pub(super) fn new() -> crate::Result<Self> {
        Self::using(Library::open)
    }
    #[cfg(feature = "native-tests")]
    pub(super) fn missing_for_test() -> crate::Result<Self> {
        Self::using(|image| match image {
            Image::Platform => Library::open(image),
            Image::ReadWrite => {
                // SAFETY: A deliberately absent, fixed system-only library.
                unsafe {
                    LoadLibraryExW(
                        w!("LexiftFixtureAbsentMedia.dll"),
                        None,
                        LOAD_LIBRARY_SEARCH_SYSTEM32,
                    )
                }
                .map(Library)
            }
        })
    }
    fn using(open: impl Fn(Image) -> Result<Library>) -> crate::Result<Self> {
        let api = CACHE
            .acquire(|| Table::load(open, Library::symbol))
            .map_err(|_| crate::Error::MediaUnavailable)?;
        // SAFETY: Runtime entered the MTA before this point. No token is
        // issued if startup fails, hence no unpaired shutdown.
        unsafe { (api.startup)(MF_VERSION, MFSTARTUP_FULL) }
            .ok()
            .map_err(|_| crate::Error::Unavailable)?;
        Ok(Self(api.shutdown))
    }
}
impl Drop for Startup {
    fn drop(&mut self) {
        // SAFETY: Balanced on the owning MTA, after its last interface.
        let _ = unsafe { (self.0)() };
    }
}

/// # Safety
/// A successful call must return one owning COM reference for exactly T.
unsafe fn create<T: Interface>(invoke: impl FnOnce(Out) -> HRESULT) -> Result<T> {
    let mut raw = std::ptr::null_mut();
    invoke(&mut raw).ok()?;
    if raw.is_null() {
        return Err(Error::from_hresult(E_POINTER));
    }
    // SAFETY: The factory supplies the reference requested by this caller.
    Ok(unsafe { T::from_raw(raw) })
}

pub(crate) fn attributes(size: u32) -> Result<IMFAttributes> {
    let factory = active()?.attributes;
    // SAFETY: MFCreateAttributes returns IMFAttributes**.
    unsafe { create(|out| factory(out, size)) }
}
pub fn media_type() -> Result<IMFMediaType> {
    let factory = active()?.media_type;
    // SAFETY: MFCreateMediaType returns IMFMediaType**.
    unsafe { create(|out| factory(out)) }
}
pub fn sample() -> Result<IMFSample> {
    let factory = active()?.sample;
    // SAFETY: MFCreateSample returns IMFSample**.
    unsafe { create(|out| factory(out)) }
}
pub fn memory_buffer(size: u32) -> Result<IMFMediaBuffer> {
    let factory = active()?.buffer;
    // SAFETY: MFCreateMemoryBuffer returns IMFMediaBuffer**.
    unsafe { create(|out| factory(size, out)) }
}
/// # Safety
/// The complete variable-length WAVEFORMATEX must be readable for size bytes.
pub unsafe fn initialize_wave(
    kind: &IMFMediaType,
    format: *const WAVEFORMATEX,
    size: u32,
) -> Result<()> {
    let set = active()?.wave;
    // SAFETY: The caller verified the source format and owns the destination.
    unsafe { set(kind.as_raw(), format, size) }.ok()
}
/// # Safety
/// The terminated URL must identify the caller's protected private file.
pub(crate) unsafe fn reader(url: PCWSTR) -> Result<IMFSourceReader> {
    let factory = active()?.reader;
    // SAFETY: No custom attributes. The factory returns IMFSourceReader**.
    unsafe { create(|out| factory(url, std::ptr::null_mut(), out)) }
}
/// # Safety
/// The terminated URL must identify the caller's own staging destination.
pub(crate) unsafe fn writer(url: PCWSTR, attrs: &IMFAttributes) -> Result<IMFSinkWriter> {
    let factory = active()?.writer;
    // SAFETY: No external byte stream. The factory returns IMFSinkWriter**.
    unsafe { create(|out| factory(url, std::ptr::null_mut(), attrs.as_raw(), out)) }
}

pub(crate) fn encoders(
    input: &MFT_REGISTER_TYPE_INFO,
    output: &MFT_REGISTER_TYPE_INFO,
) -> Result<Vec<IMFActivate>> {
    let enumerate = active()?.enumerate;
    let mut list = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: MFTEnumEx allocates an array of owned IMFActivate references
    // through CoTaskMemAlloc. Transfer each non-null reference exactly once.
    unsafe {
        enumerate(
            MFT_CATEGORY_VIDEO_ENCODER,
            (MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER).0 as u32,
            input,
            output,
            &mut list,
            &mut count,
        )
        .ok()?;
        if list.is_null() && count > 0 {
            return Err(Error::from_hresult(E_POINTER));
        }
        let all = (0..count as usize)
            .filter_map(|i| {
                let ptr = *list.add(i);
                (!ptr.is_null()).then(|| IMFActivate::from_raw(ptr))
            })
            .collect();
        CoTaskMemFree(Some(list.cast()));
        Ok(all)
    }
}

#[cfg(test)]
pub(crate) fn image_buffer(w: u32, h: u32, fourcc: u32, inverted: bool) -> Result<IMFMediaBuffer> {
    type Buffer2d = unsafe extern "system" fn(u32, u32, u32, windows::core::BOOL, Out) -> HRESULT;
    let address = active()?._images[0].symbol(c"MFCreate2DMediaBuffer")?;
    // SAFETY: The stride-only test uses the SDK's IMFMediaBuffer** factory.
    unsafe {
        let factory = std::mem::transmute::<Proc, Buffer2d>(address);
        create(|out| factory(w, h, fourcc, inverted.into(), out))
    }
}
