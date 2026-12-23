//! No system clipboard access. Only the guarded opt-in suites exercise
//! USER32 clipboard APIs. These tests use the production algorithms on a local
//! store, real moveable allocations, memory-only GDI objects and hidden HWNDs.
use super::*;
use crate::clipboard::{
    current,
    image::tests::{PIXELS, PNG, transparent_v5},
};
use std::cell::Cell;
use windows_sys::Win32::{
    Graphics::Gdi::*,
    System::Threading::GetCurrentProcessId,
    UI::WindowsAndMessaging::{IsWindow, IsWindowVisible},
};

type Item = (u32, Kind, Vec<u8>);
const UNICODE: u32 = CF_UNICODETEXT as u32;
const HTML: u32 = 0xc001;
const RICH: u32 = 0xc002;
const PIC: u32 = 0xc003;
const PID: u32 = 42;

#[test]
fn destination_paste_checks_version_exclusions_and_single_file_before_use() {
    use destination::read::{capture, decode};
    let kind = u32::from(CF_HDROP);
    let mut store = Fixture::new(vec![text("ordinary")]);
    assert!(
        matches!(decode(capture(&store,77).unwrap()),Ok(Some(Paste::Text(s))) if s=="ordinary")
    );
    store.changed_on = Some(UNICODE);
    assert_eq!(capture(&store, 77).err(), Some(Error::Changed));
    let mut excluded = Fixture::new(vec![text("synthetic"), (HTML, Kind::Excluded, vec![1])]);
    excluded.fail_on = Some(UNICODE);
    assert_eq!(capture(&excluded, 77).err(), Some(Error::Sensitive));
    let mut data = file_list();
    let try_drop = |data: &[u8]| {
        let files = Fixture::new(vec![
            text("not a fallback"),
            (kind, Kind::Global, data.to_vec()),
        ]);
        decode(capture(&files, 77)?)
    };
    assert_eq!(try_drop(&data).err(), Some(Error::Invalid));
    data.truncate(20 + 2 * PATHS[0].encode_utf16().count() + 2);
    assert_eq!(try_drop(&data).err(), Some(Error::Invalid));
    data.extend([0, 0]);
    assert!(matches!(try_drop(&data),Ok(Some(Paste::File(s))) if s==PATHS[0]));
    for offset in [0_u32, 18, 21, u32::MAX] {
        data[..4].copy_from_slice(&offset.to_le_bytes());
        assert_eq!(try_drop(&data).err(), Some(Error::Invalid));
    }
    data.truncate(20);
    data[..4].copy_from_slice(&20_u32.to_le_bytes());
    data[16] = 0;
    data.extend_from_slice(b"C:\\Sample\\plain.jpg\0\0");
    assert!(matches!(try_drop(&data),Ok(Some(Paste::File(s))) if s==r"C:\Sample\plain.jpg"));
    assert!(!local_output_directory(std::path::Path::new(
        r"\\server\share\not-read"
    )));
    #[cfg(feature = "native-tests")]
    assert_eq!(destination_paste(77).err(), Some(Error::Unavailable));
}

#[test]
fn history_never_materializes_excluded_text_or_any_image() {
    for (kind, data) in [
        (Kind::Excluded, vec![1]),
        (Kind::Permission, vec![0; 4]),
        (Kind::Permission, vec![1]),
    ] {
        let mut store = Fixture::new(vec![text("synthetic"), (HTML, kind, data)]);
        store.fail_on = Some(UNICODE);
        assert_eq!(history_bytes(&store, 77, 50).err(), Some(Error::Sensitive));
    }
    let mut image = Fixture::new(vec![(PIC, Kind::Png, vec![42])]);
    image.fail_on = Some(PIC);
    assert!(history_bytes(&image, 77, 50).unwrap().is_none());
    assert_eq!(image.reads.get(), 0);
    let mut text_only = Fixture::new(rich());
    let bytes = history_bytes(&text_only, 77, 150).unwrap();
    assert!(history_decode(bytes, 150).unwrap().is_some());
    assert_eq!(text_only.reads.get(), 1);
    text_only.changed_on = Some(UNICODE);
    assert_eq!(
        history_bytes(&text_only, 77, 150).err(),
        Some(Error::Changed)
    );
}

#[test]
fn history_accepts_padded_allocations_but_never_truncates_utf16_or_utf8() {
    let mut padded = text("文").2;
    padded.resize(1024 * 1024, 0xf1);
    let memory = Prepared::global(UNICODE, &padded).unwrap();
    let bytes = medium::unicode_prefix(memory.raw(), 3).unwrap();
    assert_eq!(bytes.len(), 4);
    assert!(history_decode(Some(bytes), 3).unwrap().is_some());
    let bytes = medium::unicode_prefix(memory.raw(), 2).unwrap();
    assert_eq!(history_decode(Some(bytes), 2).err(), Some(Error::TooLarge));
    let too_long = Prepared::global(UNICODE, &text("one two").2).unwrap();
    assert_eq!(
        medium::unicode_prefix(too_long.raw(), 3).err(),
        Some(Error::TooLarge)
    );
}

#[cfg(feature = "native-tests")]
#[test]
fn history_and_image_writes_are_closed_to_interactive_tests() {
    assert_eq!(history_text(77, 20).err(), Some(Error::Unavailable));
    assert_eq!(
        write_private_text_if_checked(77, "synthetic", || panic!()).err(),
        Some(Error::Unavailable)
    );
    assert_eq!(
        write_text_if_checked(77, "synthetic", || panic!()).err(),
        Some(Error::Unavailable)
    );
    assert_eq!(
        write_image_if_checked(77, 1, 1, &[0; 4], &[], || panic!()).err(),
        Some(Error::Unavailable)
    );
}

fn text(value: &str) -> Item {
    let encoded = value
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    (UNICODE, Kind::Text, encoded)
}
fn rich() -> Vec<Item> {
    vec![
        (HTML, registered("HTML Format"), b"<p>one</p>\0".to_vec()),
        (
            RICH,
            registered("Rich Text Format"),
            br"{\rtf1 one}".to_vec(),
        ),
        text("  中🙂\r\n e\u{301}\t"),
    ]
}

const PATHS: [&str; 2] = [r"C:\Lexift fixture\中文 A.txt", r"C:\Lexift fixture\B.png"];

pub(super) fn file_list() -> Vec<u8> {
    // DROPFILES + double-NUL terminated Unicode list. The synthetic paths
    // are metadata only. No file is opened, created or passed to a shell.
    let mut result = vec![0; 20];
    result[..4].copy_from_slice(&20u32.to_le_bytes());
    result[16..20].copy_from_slice(&1u32.to_le_bytes());
    for path in PATHS {
        result.extend(path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    result.extend([0, 0]);
    result
}

pub(super) fn check_files(raw: HANDLE) {
    use windows_sys::Win32::UI::Shell::DragQueryFileW;
    // SAFETY: Only the private fixture's well-formed HDROP is passed here,
    // with a fixed destination and no retained handle or filesystem access.
    unsafe {
        assert_eq!(
            DragQueryFileW(raw, u32::MAX, null_mut(), 0),
            PATHS.len() as u32
        );
        for (index, path) in PATHS.iter().enumerate() {
            let mut buffer = [0u16; 128];
            let count = DragQueryFileW(raw, index as u32, buffer.as_mut_ptr(), buffer.len() as u32);
            assert!(
                buffer[..count as usize]
                    .iter()
                    .copied()
                    .eq(path.encode_utf16())
            );
        }
    }
}

#[test]
fn native_file_drop_bytes_round_trip_after_original_allocation_is_freed() {
    let source = Prepared::global(CF_HDROP.into(), &file_list()).unwrap();
    let detached = Prepared::capture(CF_HDROP.into(), Kind::Global, source.raw(), 1024).unwrap();
    drop(source);
    check_files(detached.raw());
}

struct Fixture {
    private: private::Last,
    stamp: Cell<Option<u32>>,
    pid: Option<u32>,
    items: Vec<Item>,
    reads: Cell<usize>,
    changed_on: Option<u32>,
    fail_on: Option<u32>,
    clears: usize,
    fail_clear: bool,
    fail_writes: usize,
    busy: bool,
    fail_item_once: Option<u32>,
}
impl Fixture {
    fn new(items: Vec<Item>) -> Self {
        Self {
            private: private::Last::empty(),
            stamp: Cell::new(Some(77)),
            pid: Some(PID),
            items,
            reads: Cell::new(0),
            changed_on: None,
            fail_on: None,
            clears: 0,
            fail_clear: false,
            fail_writes: 0,
            busy: false,
            fail_item_once: None,
        }
    }
    fn publish(&mut self, items: Vec<Item>, pid: Option<u32>) {
        self.items = items;
        self.pid = pid;
        self.bump();
    }
    fn bump(&self) {
        self.stamp
            .set(self.stamp.get().map(|n| n.wrapping_add(5).max(1)));
    }
    fn assert_equivalent(&self, expected: &[Item]) {
        assert_eq!(self.items.len(), expected.len());
        for ((id, _, bytes), (expected_id, _, expected_bytes)) in self.items.iter().zip(expected) {
            assert_eq!(id, expected_id);
            assert!(bytes.starts_with(expected_bytes));
            assert!(bytes[expected_bytes.len()..].iter().all(|b| *b == 0));
        }
    }
}
impl Access for Fixture {
    fn stamp(&self) -> Option<u32> {
        self.stamp.get()
    }
    fn source(&self) -> Option<u32> {
        self.pid
    }
    fn formats(&self) -> Result<Vec<(u32, Kind)>, Error> {
        if self.busy {
            return Err(Error::Busy);
        }
        Ok(self.items.iter().map(|(id, k, _)| (*id, *k)).collect())
    }
    fn bytes(&self, id: u32, max: usize) -> Result<Vec<u8>, Error> {
        self.reads.set(self.reads.get() + 1);
        if Some(id) == self.fail_on {
            return Err(Error::Unavailable);
        }
        if Some(id) == self.changed_on {
            self.bump();
        }
        let (_, _, data) = self
            .items
            .iter()
            .find(|(n, _, _)| *n == id)
            .ok_or(Error::Invalid)?;
        if data.len() > max {
            return Err(Error::TooLarge);
        }
        Ok(data.clone())
    }
    fn prepare(&self, id: u32, _kind: Kind, max: usize) -> Result<Prepared, Error> {
        Prepared::global(id, &self.bytes(id, max)?)
    }
}
impl restore::Writer for Fixture {
    fn private(&self) -> &private::Last {
        &self.private
    }
    fn clear(&mut self) -> Result<(), Error> {
        if self.fail_clear {
            return Err(Error::WriteFailed);
        }
        self.clears += 1;
        self.publish(Vec::new(), None);
        Ok(())
    }
    fn put(&mut self, block: &mut Prepared) -> Result<(), Error> {
        if self.fail_item_once == Some(block.id) {
            self.fail_item_once = None;
            return Err(Error::WriteFailed);
        }
        if self.fail_writes > 0 {
            self.fail_writes -= 1;
            return Err(Error::WriteFailed);
        }
        let bytes = medium::global_bytes(block.raw(), block.size + 64)?;
        self.items.push((block.id, Kind::Global, bytes));
        self.bump();
        Ok(())
    }
}

#[test]
fn fake_write_rechecks_activity_after_staging_all_delayed_formats() {
    let mut station = Fixture::new(rich());
    let mut output = [restore::unicode("new").unwrap()];
    let checked = Cell::new(false);
    let result = restore::write_if(&mut station, 77, &mut output, || {
        checked.set(true);
        false
    });
    assert!(checked.get());
    assert_eq!(result, Err(Error::Changed));
    assert_eq!(station.reads.get(), rich().len());
    assert_eq!(station.clears, 0);
    station.assert_equivalent(&rich());
    station.changed_on = Some(HTML);
    assert_eq!(
        restore::write_if(&mut station, 77, &mut output, || panic!(
            "stale version approved"
        )),
        Err(Error::Changed)
    );
}

#[test]
fn fake_write_only_publishes_plain_unicode_and_preserves_crlf() {
    for value in ["\u{3000} text 🚀\r\n中\t  ", "", "  \t\r\n"] {
        let mut station = Fixture::new(rich());
        let mut output = [restore::unicode(value).unwrap()];
        let changed = restore::write(&mut station, 77, &mut output).unwrap();
        assert_ne!(changed, 77);
        assert_eq!(station.stamp(), Some(changed));
        station.assert_equivalent(&[text(value)]);
        assert_eq!(station.clears, 1);
    }
    assert!(matches!(restore::unicode("x\0y"), Err(Error::Invalid)));
    let oversized = "🚀".repeat(MAX_TEXT_UNITS / 2 + 1);
    assert!(matches!(restore::unicode(&oversized), Err(Error::TooLarge)));
}

#[test]
fn fake_write_declines_busy_changed_and_partially_readable_originals() {
    for error in [
        Error::Busy,
        Error::Changed,
        Error::Unavailable,
        Error::WriteFailed,
    ] {
        let mut station = Fixture::new(rich());
        match error {
            Error::Busy => station.busy = true,
            Error::Changed => station.changed_on = Some(RICH),
            Error::Unavailable => station.fail_on = Some(UNICODE),
            Error::WriteFailed => station.fail_clear = true,
            _ => unreachable!(),
        }
        let mut output = [restore::unicode("new").unwrap()];
        assert_eq!(restore::write(&mut station, 77, &mut output), Err(error));
        station.assert_equivalent(&rich());
        assert_eq!(station.clears, 0);
    }
    let mut station = Fixture::new(rich());
    station.publish(vec![text("other")], Some(PID + 1));
    let mut output = [restore::unicode("new").unwrap()];
    assert_eq!(
        restore::write(&mut station, 77, &mut output),
        Err(Error::Changed)
    );
    station.assert_equivalent(&[text("other")]);
    assert_eq!(station.reads.get(), 0);
    assert_eq!(station.clears, 0);
}

#[test]
fn fake_write_aborts_unknown_or_sensitive_formats_before_payload_access() {
    for (kind, error) in [
        (Kind::Unknown, Error::Unsupported),
        (Kind::Excluded, Error::Sensitive),
        (Kind::Permission, Error::Sensitive),
    ] {
        let mut original = rich();
        original.push((0xc004, kind, vec![0; 4]));
        let mut station = Fixture::new(original.clone());
        station.fail_on = Some(HTML);
        let mut output = [restore::unicode("new").unwrap()];
        assert_eq!(restore::write(&mut station, 77, &mut output), Err(error));
        assert_eq!(station.reads.get(), usize::from(kind == Kind::Permission));
        station.assert_equivalent(&original);
        assert_eq!(station.clears, 0);
    }
}

#[test]
fn fake_write_partial_failure_rolls_back_all_media_under_the_same_lock() {
    let mut station = Fixture::new(rich());
    let mut output = [
        Prepared::global(0xc005, &[1, 2, 3, 4]).unwrap(),
        restore::unicode("new").unwrap(),
    ];
    station.fail_item_once = Some(UNICODE);
    assert_eq!(
        restore::write(&mut station, 77, &mut output),
        Err(Error::WriteFailed)
    );
    station.assert_equivalent(&rich());
    assert_eq!(station.clears, 2);
    let mut station = Fixture::new(rich());
    let mut output = [restore::unicode("new").unwrap()];
    station.fail_writes = 3;
    assert_eq!(
        restore::write(&mut station, 77, &mut output),
        Err(Error::RestoreFailed)
    );
    station.assert_equivalent(&rich()[1..]);
    assert_eq!(station.clears, 2);
}

#[test]
#[cfg(feature = "native-tests")]
fn fake_unarmed_test_process_has_no_live_access() {
    assert_eq!(live::permit(), Err(Error::Unavailable));
    assert!(!live::copy_target(PID, 42));
    assert!(matches!(
        live::write_prefix(77, "new"),
        Err(Error::Unavailable)
    ));
}

#[test]
fn fake_snapshot_preserves_unicode_and_only_decodes_the_chosen_source() {
    let mut station = Fixture::new(rich());
    let Some(Snapshot::Text(body)) = decode(read(&station, 77).unwrap()).unwrap() else {
        panic!("no Unicode")
    };
    assert!(body == "  中🙂\r\n e\u{301}\t");
    assert_eq!(format!("{:?}", Snapshot::Text(body)), "Text([redacted])");
    assert_eq!(station.reads.get(), 1);
    station
        .items
        .push((CF_DIBV5.into(), Kind::Dib, transparent_v5()));
    station.items.push((PIC, registered("PNG"), PNG.to_vec()));
    station.fail_on = Some(CF_DIBV5.into());
    let Some(Snapshot::Image(image)) = decode(read(&station, 77).unwrap()).unwrap() else {
        panic!("no PNG")
    };
    assert_eq!(station.reads.get(), 2);
    assert_eq!(image.rgba().unwrap(), PIXELS);
    assert_eq!(station.stamp(), Some(77));
    assert_eq!(station.clears, 0);
}

#[test]
fn fake_requested_copy_checks_the_owner_and_ignores_image_payloads() {
    let mut items = rich();
    items.insert(0, (PIC, Kind::Png, PNG.to_vec()));
    let mut station = Fixture::new(items);
    station.fail_on = Some(PIC);
    assert!(matches!(
        selection_bytes(&station, 77, PID + 1),
        Err(Error::Changed)
    ));
    assert!(matches!(
        selection_bytes(&station, 78, PID),
        Err(Error::Changed)
    ));
    assert_eq!(station.reads.get(), 0);
    let bytes = selection_bytes(&station, 77, PID).unwrap().unwrap();
    assert!(
        decode_text(&bytes)
            .unwrap()
            .is_some_and(|s| s == "  中🙂\r\n e\u{301}\t")
    );
    assert_eq!(station.reads.get(), 1);
    station.changed_on = Some(UNICODE);
    assert!(matches!(
        selection_bytes(&station, 77, PID),
        Err(Error::Changed)
    ));
}

#[test]
fn fake_invalid_text_boundaries_never_yield_partial_content() {
    for bytes in [vec![1], vec![65, 0], vec![0, 216, 0, 0]] {
        assert_eq!(
            decode(Some(Raw::Text(Zeroizing::new(bytes)))).unwrap_err(),
            Error::Invalid
        );
    }
    let oversized = Fixture::new(vec![text(&"x".repeat(MAX_TEXT_UNITS + 1))]);
    assert_eq!(
        decode(read(&oversized, 77).unwrap()).unwrap_err(),
        Error::TooLarge
    );
    let padded = Fixture::new(vec![(
        UNICODE,
        Kind::Text,
        vec![65, 0, 0, 0, 0xff, 0xff, 0xff],
    )]);
    assert!(matches!(decode(read(&padded,77).unwrap()), Ok(Some(Snapshot::Text(s))) if s=="A"));
}

#[test]
fn fake_complete_backup_survives_source_drop_and_restores_order_once() {
    let mut items = rich();
    items.extend([
        (PIC, registered("image/png"), PNG.to_vec()),
        (CF_DIBV5.into(), Kind::Dib, transparent_v5()),
        (CF_HDROP.into(), Kind::Global, file_list()),
    ]);
    for expected in [items, Vec::new()] {
        let backup = capture(&Fixture::new(expected.clone()), 77).unwrap();
        assert!(current(backup.sequence, 77, Some(77)));
        let mut destination = Fixture::new(Vec::new());
        destination.publish(vec![text("temporary")], Some(PID));
        let observed = copied(&destination, 77, PID).unwrap().unwrap();
        let (destination, backup) = thread::spawn(move || {
            let restored = restore::replace(&mut destination, &backup, observed, PID).unwrap();
            assert_eq!(destination.stamp(), Some(restored));
            (destination, backup)
        })
        .join()
        .unwrap();
        destination.assert_equivalent(&expected);
        assert_eq!(destination.clears, 1);
        assert!(backup.prepared.lock().unwrap().is_none());
    }
}

#[test]
fn fake_forbidden_partial_and_unreadable_delayed_data_abort_before_copy() {
    for (id, kind, payload, error) in [
        (0x200, Kind::Unknown, vec![1], Error::Unsupported),
        (
            0xc011,
            registered("Vendor private format"),
            vec![1],
            Error::Unsupported,
        ),
        (
            0xc012,
            registered("ExcludeClipboardContentFromMonitorProcessing"),
            vec![1],
            Error::Sensitive,
        ),
        (
            0xc013,
            registered("CanIncludeInClipboardHistory"),
            vec![0; 4],
            Error::Sensitive,
        ),
        (
            0xc014,
            registered("CanUploadToCloudClipboard"),
            vec![0; 2],
            Error::Sensitive,
        ),
    ] {
        let mut items = rich();
        items.push((id, kind, payload));
        let source = Fixture::new(items.clone());
        assert!(matches!(capture(&source,77), Err(e) if e==error));
        if error == Error::Sensitive {
            assert!(matches!(read(&source, 77), Err(Error::Sensitive)));
        }
        source.assert_equivalent(&items);
        assert_eq!(source.clears, 0);
    }
    let mut source = Fixture::new(rich());
    source.fail_on = Some(RICH);
    assert!(matches!(capture(&source, 77), Err(Error::Unavailable)));
    assert_eq!(source.reads.get(), 2);
    source.assert_equivalent(&rich());
    source.fail_on = None;
    source.changed_on = Some(HTML);
    assert!(matches!(capture(&source, 77), Err(Error::Changed)));
    assert_eq!(source.clears, 0);
    assert!(!current(77, 77, source.stamp()));
}

#[test]
fn fake_new_version_identical_bytes_or_wrong_owner_never_overwrite() {
    let mut station = Fixture::new(rich());
    let backup = capture(&station, 77).unwrap();
    assert_eq!(copied(&station, 77, PID), Ok(None));
    assert!(!current(77, 78, Some(78)));
    assert!(!current(0, 0, Some(0)));
    for owner in [None, Some(PID + 1)] {
        station.publish(vec![text("same")], owner);
        assert_eq!(copied(&station, 77, PID), Err(Error::Changed));
        let observed = station.stamp().unwrap();
        assert_eq!(
            restore::replace(&mut station, &backup, observed, PID),
            Err(Error::Changed)
        );
    }
    station.publish(vec![text("same")], Some(PID));
    let copied = copied(&station, 77, PID).unwrap().unwrap();
    station.publish(vec![text("same")], Some(PID));
    assert_eq!(
        restore::replace(&mut station, &backup, copied, PID),
        Err(Error::Changed)
    );
    station.assert_equivalent(&[text("same")]);
    assert!(backup.prepared.lock().unwrap().is_some());
    assert_eq!(station.clears, 0);
    station.stamp.set(None);
    assert!(matches!(read(&station, 77), Err(Error::Unavailable)));
}

#[test]
fn fake_clear_failure_can_retry_and_partial_publish_is_reported() {
    for failures in [0, 1, 2] {
        let mut station = Fixture::new(rich());
        let backup = capture(&station, 77).unwrap();
        station.publish(vec![text("temporary")], Some(PID));
        let stamp = station.stamp().unwrap();
        station.fail_clear = true;
        assert_eq!(
            restore::replace(&mut station, &backup, stamp, PID),
            Err(Error::RestoreFailed)
        );
        station.assert_equivalent(&[text("temporary")]);
        station.fail_clear = false;
        station.fail_writes = failures;
        let outcome = restore::replace(&mut station, &backup, stamp, PID);
        if failures < 2 {
            assert!(outcome.is_ok());
            station.assert_equivalent(&rich());
        } else {
            assert_eq!(outcome, Err(Error::RestoreFailed));
            station.assert_equivalent(&rich()[1..]);
        }
        assert_eq!(station.clears, 1);
    }
}

#[test]
fn native_moveable_memory_and_hidden_owner_without_clipboard() {
    for _ in 0..100 {
        let owner = restore::Owner::new().unwrap();
        let hwnd = owner.0;
        let mut pid = 0;
        // SAFETY: These queries inspect only the test's own message-only HWND.
        unsafe {
            assert_ne!(GetWindowThreadProcessId(hwnd, &mut pid), 0);
            assert_eq!(pid, GetCurrentProcessId());
            assert_eq!(IsWindowVisible(hwnd), 0);
        }
        let data = Prepared::global(UNICODE, &[1, 2, 3, 4, 5]).unwrap();
        assert_eq!(medium::global_bytes(data.raw(), 2), Err(Error::TooLarge));
        let copy = Prepared::capture(UNICODE, Kind::Text, data.raw(), 128).unwrap();
        drop(data);
        assert!(
            medium::global_bytes(copy.raw(), 128)
                .unwrap()
                .starts_with(&[1, 2, 3, 4, 5])
        );
        drop(owner);
        // SAFETY: IsWindow checks the retired handle without dereferencing.
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    }
}

#[test]
fn native_detached_gdi_bitmap_and_palette_survive_source_release() {
    // SAFETY: All objects are private memory-only fixtures. The supplied
    // uncompressed header describes exactly two 32-bit pixels and one row.
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 2,
                biHeight: -1,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut ptr = null_mut();
        let source = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        assert!(!source.is_null() && !ptr.is_null());
        let pixels = [12u8, 34, 56, 0, 65, 43, 21, 128];
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), ptr.cast(), pixels.len());
        let duplicate = Prepared::capture(CF_BITMAP.into(), Kind::Bitmap, source, 1024);
        assert_ne!(DeleteObject(source), 0);
        let duplicate = duplicate.unwrap();
        let mut bitmap = BITMAP::default();
        assert_eq!(
            GetObjectW(
                duplicate.raw(),
                size_of::<BITMAP>() as i32,
                (&raw mut bitmap).cast()
            ),
            size_of::<BITMAP>() as i32
        );
        assert_eq!(
            (bitmap.bmWidth, bitmap.bmHeight, bitmap.bmBitsPixel),
            (2, 1, 32)
        );
        assert!(!bitmap.bmBits.is_null());
        let saved = std::slice::from_raw_parts(bitmap.bmBits.cast::<u8>(), 8);
        assert_eq!(saved, pixels);
        let table = LOGPALETTE {
            palVersion: 0x300,
            palNumEntries: 1,
            palPalEntry: [PALETTEENTRY {
                peRed: 20,
                peGreen: 80,
                peBlue: 100,
                peFlags: 0,
            }],
        };
        let original = CreatePalette(&table);
        assert!(!original.is_null());
        let copied = Prepared::capture(CF_PALETTE.into(), Kind::Palette, original, 64);
        assert_ne!(DeleteObject(original), 0);
        let mut entry = PALETTEENTRY::default();
        assert_eq!(
            GetPaletteEntries(copied.unwrap().raw(), 0, 1, &mut entry),
            1
        );
        assert_eq!((entry.peRed, entry.peGreen, entry.peBlue), (20, 80, 100));
    }
}

#[test]
fn private_copy_prepares_all_exclusions_before_any_credential_bytes() {
    let (receipt, mut staged) = private::stage("only a fixture").unwrap();
    assert_eq!(staged.len(), 4);
    let ids = staged.iter().map(|b| b.id).collect::<Vec<_>>();
    assert!(ids[..3].iter().all(|&id| id >= 0xc000));
    assert_ne!(ids[0], ids[1]);
    assert_ne!(ids[1], ids[2]);
    assert_eq!(ids[3], UNICODE);
    let mut memory = Fixture::new(rich());
    restore::write(&mut memory, 77, &mut staged).unwrap();
    memory.assert_equivalent(&[
        (ids[0], Kind::Excluded, receipt.tag.to_vec()),
        (ids[1], Kind::Permission, 0u32.to_le_bytes().to_vec()),
        (ids[2], Kind::Permission, 0u32.to_le_bytes().to_vec()),
        text("only a fixture"),
    ]);
    assert_eq!(validate_secret(&"a".repeat(2560)), Ok(()));
    for invalid in ["", "in\0valid", &"x".repeat(2561)] {
        assert_eq!(validate_secret(invalid), Err(Error::Invalid));
    }
    for invalid in ["", "in\0valid"] {
        assert!(matches!(private::stage(invalid), Err(Error::Invalid)));
    }
}

#[test]
fn private_copy_failure_in_each_format_rolls_back_without_exposing_text() {
    for index in 0..4 {
        let (_, mut staged) = private::stage("synthetic").unwrap();
        let mut memory = Fixture::new(rich());
        memory.fail_item_once = Some(staged[index].id);
        assert_eq!(
            restore::write(&mut memory, 77, &mut staged),
            Err(Error::WriteFailed)
        );
        memory.assert_equivalent(&rich());
    }
}

// Registering the three public names and allocating movable HGLOBALs
// does not open or replace any system clipboard contents.
#[test]
fn private_text_pin_blocks_fresh_history_listeners_even_for_long_input() {
    let payload = "汉字AB".repeat(8192);
    assert_eq!(payload.len(), 64 * 1024);
    let (_, mut output) = private::stage(&payload).unwrap();
    let mut incoming = Fixture::new(rich());
    let stamp = restore::write_if(&mut incoming, 77, &mut output, || true).unwrap();
    assert_eq!(incoming.items.len(), 4);
    for (format, kind, _) in &mut incoming.items {
        *kind = format_kind(*format).unwrap();
    }
    assert_eq!(incoming.items[0].1, Kind::Excluded);
    assert_eq!(incoming.items[1].1, Kind::Permission);
    assert_eq!(incoming.items[2].1, Kind::Permission);
    assert_eq!(incoming.items[3].1, Kind::Text);
    assert!(incoming.items[3].2.starts_with(&text(&payload).2));
    // No in-process temporary sequence or service survives in this reader.
    incoming.reads.set(0);
    incoming.fail_on = Some(UNICODE);
    assert_eq!(
        history_bytes(&incoming, stamp, 65536).err(),
        Some(Error::Sensitive)
    );
    assert_eq!(incoming.reads.get(), 0);
    incoming.fail_on = None;
    incoming.publish(vec![text("replacement")], Some(PID));
    let next = incoming.stamp().unwrap();
    assert_ne!(next, stamp);
    assert!(
        history_decode(history_bytes(&incoming, next, 65536).unwrap(), 65536)
            .unwrap()
            .is_some()
    );
}

#[test]
fn private_copy_cancellation_or_competing_writer_never_clears_the_original() {
    let mut delayed = Fixture::new(rich());
    let (_, mut output) = private::stage("synthetic private sample").unwrap();
    assert_eq!(
        restore::write_if(&mut delayed, 77, &mut output, || false),
        Err(Error::Changed)
    );
    assert!(delayed.reads.get() > 0);
    assert_eq!(delayed.clears, 0);
    delayed.assert_equivalent(&rich());
    delayed.changed_on = Some(UNICODE);
    assert_eq!(
        restore::write_if(&mut delayed, 77, &mut output, || panic!("version changed")),
        Err(Error::Changed)
    );
    assert_eq!(delayed.clears, 0);
    delayed.publish(vec![text("replacement")], Some(341));
    assert_eq!(
        restore::write_if(&mut delayed, 77, &mut output, || true),
        Err(Error::Changed)
    );
    assert_eq!(delayed.clears, 0);
    delayed.assert_equivalent(&[text("replacement")]);
}

fn classify_publication(station: &mut Fixture) {
    for (id, kind, _) in &mut station.items {
        *kind = format_kind(*id).unwrap();
    }
}

fn replace_with_private(station: &mut Fixture, text: &str) -> u32 {
    let before = station.stamp().unwrap();
    let (receipt, mut blocks) = private::stage(text).unwrap();
    let current = private::publish(station, before, receipt, &mut blocks, || true).unwrap();
    classify_publication(station);
    current
}

#[test]
fn only_explicit_replacement_can_back_up_our_own_private_text() {
    let mut station = Fixture::new(rich());
    let mut last = None;
    for payload in ["first", "first", "another window"] {
        let stamp = replace_with_private(&mut station, payload);
        let receipt = station.private.get(stamp).unwrap();
        assert_ne!(last, Some(receipt.tag));
        last = Some(receipt.tag);
        assert_eq!(capture(&station, stamp).err(), Some(Error::Sensitive));
        assert_eq!(read(&station, stamp).err(), Some(Error::Sensitive));
        assert_eq!(
            history_bytes(&station, stamp, 1024).err(),
            Some(Error::Sensitive)
        );
        assert_eq!(
            destination::read::capture(&station, stamp).err(),
            Some(Error::Sensitive)
        );
        assert!(station.items[3].2.starts_with(&text(payload).2));
    }
    let stamp = station.stamp().unwrap();
    station.items.push((
        CF_LOCALE.into(),
        Kind::Global,
        1033u32.to_le_bytes().to_vec(),
    ));
    station.items.push((CF_TEXT.into(), Kind::Global, vec![0]));
    station
        .items
        .push((CF_OEMTEXT.into(), Kind::Global, vec![0]));
    let mut public = [restore::unicode("ordinary").unwrap()];
    let new = restore::write(&mut station, stamp, &mut public).unwrap();
    assert!(station.private.get(stamp).is_none() && station.private.get(new).is_none());
    station.assert_equivalent(&[text("ordinary")]);
}

#[test]
fn foreign_replays_and_unknown_formats_are_rejected_before_plaintext_reads() {
    for case in 0..6 {
        let mut station = Fixture::new(rich());
        let version = replace_with_private(&mut station, "prior");
        let clears = station.clears;
        match case {
            0 => station.items[0].2[8] ^= 1,
            1 => station.items[1].2[0] = 1,
            2 => station.items[2].2[0] = 1,
            3 => station.items.push((PIC, Kind::Png, vec![1])),
            4 => station.bump(),
            _ => station.private.replace(None),
        }
        let now = station.stamp().unwrap();
        assert!(case != 4 || now != version);
        station.fail_on = Some(UNICODE);
        let mut output = [restore::unicode("do not publish").unwrap()];
        assert_eq!(
            restore::write(&mut station, now, &mut output),
            Err(Error::Sensitive)
        );
        assert_eq!(station.clears, clears);
    }
}

#[test]
fn protected_rollback_reissues_its_receipt_and_stops_on_lost_marker() {
    let mut station = Fixture::new(rich());
    let stamp = replace_with_private(&mut station, "first");
    let original = station.items.clone();
    station.fail_item_once = Some(UNICODE);
    let mut next = [restore::unicode("ordinary").unwrap()];
    assert_eq!(
        restore::write(&mut station, stamp, &mut next),
        Err(Error::WriteFailed)
    );
    classify_publication(&mut station);
    station.assert_equivalent(&original);
    let restored = station.stamp().unwrap();
    assert_ne!(restored, stamp);
    assert!(station.private.get(restored).is_some());
    assert_eq!(
        history_bytes(&station, restored, 1024).err(),
        Some(Error::Sensitive)
    );
    let stamp = replace_with_private(&mut station, "second");
    // Fail the replacement and both attempts to recover its exclusion tag.
    station.fail_writes = 3;
    assert_eq!(
        restore::write(&mut station, stamp, &mut next),
        Err(Error::RestoreFailed)
    );
    assert!(station.private.get(stamp).is_none());
    assert!(station.items.is_empty());
}

#[test]
fn close_alias_reconciliation_requires_the_same_owner_data_and_version() {
    for protected in [false, true] {
        let mut station = Fixture::new(vec![text("original")]);
        let stamp = if protected {
            replace_with_private(&mut station, "original")
        } else {
            77
        };
        let receipt = station.private.get(stamp);
        station.items.push((CF_TEXT.into(), Kind::Global, vec![1]));
        station.bump();
        let after = station.stamp().unwrap();
        let validate = |owner: &dyn Fn() -> bool, value: &str| {
            private::verify_release(&station, after, owner, receipt, Some(value))
        };
        assert_eq!(validate(&|| true, "original"), Ok(()));
        station.reads.set(0);
        assert_eq!(validate(&|| false, "original"), Err(Error::Changed));
        assert_eq!(station.reads.get(), 0);
        assert_eq!(validate(&|| true, "changed"), Err(Error::Changed));
        let active = Cell::new(true);
        assert_eq!(
            validate(&|| active.replace(false), "original"),
            Err(Error::Changed)
        );
        assert_eq!(
            private::verify_release(&station, stamp, || true, receipt, Some("original")),
            Err(Error::Changed)
        );
        station.changed_on = Some(UNICODE);
        assert_eq!(
            private::verify_release(&station, after, || true, receipt, Some("original")),
            Err(Error::Changed)
        );
    }
}

#[test]
fn restored_aliases_are_for_attribution_only_and_must_keep_the_owner() {
    let mut station = Fixture::new(vec![text("original")]);
    let original = station.formats().unwrap();
    station.fail_on = Some(UNICODE);
    station
        .items
        .push((CF_LOCALE.into(), Kind::Global, vec![0; 4]));
    station.items.push((CF_TEXT.into(), Kind::Global, vec![0]));
    station.bump();
    let seq = station.stamp().unwrap();
    assert!(restore::confirm_restoration(&station, seq, &original, || true).is_ok());
    assert_eq!(
        restore::confirm_restoration(&station, seq, &original, || false),
        Err(Error::Changed)
    );
    assert_eq!(
        restore::confirm_restoration(&station, 77, &original, || true),
        Err(Error::Changed)
    );
    let prior = Cell::new(true);
    assert_eq!(
        restore::confirm_restoration(&station, seq, &original, || prior.replace(false)),
        Err(Error::Changed)
    );
    station.items.push((PIC, Kind::Png, vec![0]));
    assert_eq!(
        restore::confirm_restoration(&station, seq, &original, || true),
        Err(Error::Changed)
    );
    station.items = vec![(CF_LOCALE.into(), Kind::Global, vec![0; 4])];
    assert_eq!(
        restore::confirm_restoration(&station, seq, &original, || true),
        Err(Error::Changed)
    );
    assert_eq!(station.clears, 0);
    assert_eq!(station.reads.get(), 0);
}
