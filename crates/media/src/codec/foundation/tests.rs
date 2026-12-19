use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn system() -> Result<Table> {
    Table::load(Library::open, Library::symbol)
}

#[test]
fn unavailable_images_leave_the_cache_retryable() {
    for missing in [Image::Platform, Image::ReadWrite] {
        let slot = Cache::default();
        let denied = slot.acquire(|| {
            Table::load(
                |image| {
                    if image == missing {
                        // SAFETY: This deliberately absent system-only test image
                        // cannot redirect resolution to a file in a user directory.
                        unsafe {
                            LoadLibraryExW(
                                w!("LexiftFixtureAbsentMedia.dll"),
                                None,
                                LOAD_LIBRARY_SEARCH_SYSTEM32,
                            )
                        }
                        .map(Library)
                    } else {
                        Library::open(image)
                    }
                },
                Library::symbol,
            )
        });
        assert!(denied.is_err());
        assert!(slot.ready.get().is_none());
        assert!(slot.acquire(system).is_ok());
    }
}

#[test]
fn each_import_is_required_before_any_table_can_be_observed() {
    for symbol in [
        c"MFStartup",
        c"MFShutdown",
        c"MFCreateAttributes",
        c"MFCreateMediaType",
        c"MFCreateMemoryBuffer",
        c"MFCreateSample",
        c"MFInitMediaTypeFromWaveFormatEx",
        c"MFTEnumEx",
        c"MFCreateSourceReaderFromURL",
        c"MFCreateSinkWriterFromURL",
    ] {
        let slot = Cache::default();
        let denied = slot.acquire(|| {
            Table::load(Library::open, |lib, name| {
                lib.symbol(if name == symbol {
                    c"LexiftFixtureAbsentEntry"
                } else {
                    name
                })
            })
        });
        assert!(denied.is_err(), "{symbol:?}");
        assert!(slot.ready.get().is_none());
        let first = slot.acquire(system).unwrap();
        let second = slot.acquire(|| panic!("loaded already")).unwrap();
        assert!(std::ptr::eq(first, second));
    }
}

#[test]
fn concurrent_first_use_loads_the_images_once() {
    let slot = Cache::default();
    let count = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                slot.acquire(|| {
                    count.fetch_add(1, Ordering::AcqRel);
                    system()
                })
                .unwrap();
            });
        }
    });
    assert_eq!(count.load(Ordering::Acquire), 1);
}

#[test]
fn successful_empty_interface_output_is_rejected() {
    // SAFETY: The null result must be rejected before constructing any COM object.
    let output = unsafe { create::<IMFSample>(|_| windows::Win32::Foundation::S_OK) };
    assert!(output.is_err_and(|error| error.code() == E_POINTER));
}

#[test]
fn mta_threads_can_reenter_release_and_reuse_real_factories() {
    for _ in 0..3 {
        let _runtime = crate::codec::Runtime::start().unwrap();
        let sample = sample().unwrap();
        let block = memory_buffer(256).unwrap();
        let attrs = attributes(1).unwrap();
        let media = media_type().unwrap();
        // SAFETY: These test-owned objects and buffers are confined to this MTA.
        unsafe {
            assert!(block.GetMaxLength().unwrap() >= 256);
            sample.AddBuffer(&block).unwrap();
            assert_eq!(sample.GetBufferCount().unwrap(), 1);
            attrs.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).unwrap();
            media
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                .unwrap();
            assert_eq!(media.GetGUID(&MF_MT_MAJOR_TYPE).unwrap(), MFMediaType_Audio);
        }
    }
}
