//! Only called AFTER the fresh-station and non-input desktop checks. The
//! interactive keyboard, user windows and user clipboard are never targeted.
use super::{
    super::{
        image::tests::{PIXELS, PNG, transparent_v5},
        restore::{Owner, Writer},
        *,
    },
    station::Verified,
};
use std::{error::Error as StdError, ptr::null, sync::mpsc};
use windows_sys::{
    Win32::{System::Threading::GetCurrentProcessId, UI::WindowsAndMessaging::*},
    core::w,
};

type Outcome = Result<(), Box<dyn StdError>>;
const ORIGINAL: &str = " \tLexift 中文\r\nfixture \u{3000}";
const TEMP: &str = "Lexift controlled selection";
const LATEST: &str = "independent newer fixture";
const UNICODE: u32 = CF_UNICODETEXT as u32;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn text(value: &str) -> Vec<u8> {
    wide(value).into_iter().flat_map(u16::to_le_bytes).collect()
}

fn register(_session: &Verified, name: &str) -> u32 {
    // SAFETY: The name is a terminated literal fixture in the attested station.
    let id = unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) };
    assert!(id >= 0xc000);
    id
}

fn publish(_session: &Verified, owner: &Owner, items: &[(u32, Vec<u8>)]) -> Result<u32, Error> {
    let mut staged = items
        .iter()
        .map(|(format, bytes)| Prepared::global(*format, bytes))
        .collect::<Result<Vec<_>, _>>()?;
    let mut guard = Open::acquire(owner.0)?;
    guard.clear()?;
    for item in &mut staged {
        guard.put(item)?;
    }
    drop(guard);
    version().ok_or(Error::Unavailable)
}

fn assert_text(stamp: u32, expected: &str) -> Result<(), Error> {
    assert!(
        matches!(snapshot(stamp)?,Some(Snapshot::Text(body)) if body==expected),
        "unexpected text"
    );
    Ok(())
}

struct Edit(HWND);
impl Edit {
    fn new(_session: &Verified, body: &str) -> Self {
        // SAFETY: EDIT copies the provided text on our own thread. This
        // message-only window is inside the attested non-interactive station.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("EDIT"),
                wide(body).as_ptr(),
                ES_MULTILINE as u32,
                0,
                0,
                320,
                160,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!hwnd.is_null());
        Self(hwnd)
    }

    fn copy(&self) {
        const EM_SETSEL: u32 = 0x00b1;
        // SAFETY: Direct standard edit messages only, no SendInput or hooks.
        unsafe {
            SendMessageW(self.0, EM_SETSEL, 0, -1);
            SendMessageW(self.0, WM_COPY, 0, 0);
        }
    }

    fn assert_paste(&self, expected: &str) {
        let mut buffer = [0u16; 256];
        // SAFETY: This is a fresh EDIT on this thread with a bounded output.
        unsafe {
            SendMessageW(self.0, WM_PASTE, 0, 0);
            let count = GetWindowTextW(self.0, buffer.as_mut_ptr(), buffer.len() as i32);
            assert!(
                count >= 0
                    && buffer[..count as usize]
                        .iter()
                        .copied()
                        .eq(expected.encode_utf16()),
                "edit paste mismatch"
            );
        }
    }
}
impl Drop for Edit {
    fn drop(&mut self) {
        // SAFETY: Same-thread private fixture.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

pub(super) fn competing_copy(session: &Verified) -> Outcome {
    let owner = Owner::new()?;
    publish(session, &owner, &[(UNICODE, text(LATEST))])?;
    Ok(())
}

fn locked(stamp: u32) -> Outcome {
    let (ready, on_ready) = mpsc::sync_channel(1);
    let (release, on_release) = mpsc::sync_channel(1);
    let child = thread::spawn(move || {
        let _verified = Verified::child().unwrap();
        let owner = Owner::new().unwrap();
        let _lock = Open::acquire(owner.0).unwrap();
        ready.send(()).unwrap();
        on_release.recv_timeout(Duration::from_secs(2)).unwrap();
    });
    on_ready.recv_timeout(Duration::from_secs(2))?;
    let result = snapshot(stamp);
    release.send(())?;
    child.join().unwrap();
    assert!(matches!(result, Err(Error::Busy)));
    assert_text(stamp, ORIGINAL)?;
    Ok(())
}

pub(super) fn exercise(session: &Verified) -> Outcome {
    // A new station must have an empty clipboard. Reject unexpected content
    // without reading any payload or assuming that it belongs to a fixture.
    assert!(Open::acquire(null_mut())?.formats()?.is_empty());
    let owner = Owner::new()?;
    let source = Edit::new(session, TEMP);
    // SAFETY: Scalar process ID, used only as the expected copy owner.
    let pid = unsafe { GetCurrentProcessId() };
    let html = register(session, "HTML Format");
    let rtf = register(session, "Rich Text Format");
    let png = register(session, "PNG");
    let custom = register(session, "LexiftNext.Test.Unsupported");
    let excluded = register(session, "ExcludeClipboardContentFromMonitorProcessing");

    let rich = [
        (html, b"<p>synthetic</p>\0".to_vec()),
        (rtf, b"{\\rtf1 fixture}\0".to_vec()),
        (UNICODE, text(ORIGINAL)),
    ];
    let first = publish(session, &owner, &rich)?;
    assert_text(first, ORIGINAL)?;
    assert_eq!(version(), Some(first));
    locked(first)?;
    session.record("real-busy-and-read-retry")?;
    let saved = backup(first)?;
    assert!(saved.verify(first));
    drop(owner);
    source.copy();
    let copied = copied_version(first, pid)?.ok_or(Error::Changed)?;
    assert_text(copied, TEMP)?;
    assert!(copied_text(copied, pid)?.is_some_and(|value| value == TEMP));
    assert!(!saved.verify(first));
    let _ = saved.restore_if_current(copied, pid)?;
    let current = version().ok_or(Error::Unavailable)?;
    assert_text(current, ORIGINAL)?;
    {
        let guard = Open::acquire(null_mut())?;
        let list = guard.formats()?;
        for (format, expected) in &rich {
            assert!(list.iter().any(|(id, _)| id == format));
            assert!(guard.bytes(*format, 1024)?.starts_with(expected));
        }
    }
    Edit::new(session, "").assert_paste(ORIGINAL);
    session.record("real-edit-copy-restore-and-paste")?;

    let owner = Owner::new()?;
    let empty = publish(session, &owner, &[])?;
    let saved = backup(empty)?;
    source.copy();
    let copied = copied_version(empty, pid)?.ok_or(Error::Changed)?;
    saved.restore_if_current(copied, pid)?;
    assert!(Open::acquire(null_mut())?.formats()?.is_empty());
    session.record("empty-restored")?;

    let files = publish(session, &owner, &[(CF_HDROP.into(), tests::file_list())])?;
    let saved = backup(files)?;
    source.copy();
    let temporary = copied_version(files, pid)?.ok_or(Error::Changed)?;
    saved.restore_if_current(temporary, pid)?;
    {
        let guard = Open::acquire(null_mut())?;
        tests::check_files(guard.handle(CF_HDROP.into())?);
    }
    session.record("unicode-file-list-restored")?;

    for (format, bytes) in [(png, PNG.to_vec()), (u32::from(CF_DIBV5), transparent_v5())] {
        let stamp = publish(session, &owner, &[(format, bytes)])?;
        let saved = backup(stamp)?;
        source.copy();
        let temporary = copied_version(stamp, pid)?.ok_or(Error::Changed)?;
        saved.restore_if_current(temporary, pid)?;
        let Some(Snapshot::Image(image)) = snapshot(version().ok_or(Error::Unavailable)?)? else {
            panic!("image missing after restore");
        };
        assert!(image.rgba()? == PIXELS, "restored image mismatch");
    }
    session.record("png-and-v5-pixels-restored")?;

    for (id, reason) in [(custom, Error::Unsupported), (excluded, Error::Sensitive)] {
        let stamp = publish(
            session,
            &owner,
            &[(id, vec![1; 4]), (UNICODE, text(ORIGINAL))],
        )?;
        assert!(matches!(backup(stamp),Err(e) if e==reason));
        assert_eq!(version(), Some(stamp));
        let guard = Open::acquire(null_mut())?;
        assert!(guard.bytes(id, 128)?.starts_with(&[1; 4]));
        assert!(guard.bytes(UNICODE, 1024)?.starts_with(&text(ORIGINAL)));
    }
    session.record("unknown-and-sensitive-preserved")?;

    // A delayed renderer that never supplies its advertised data must abort
    // capture, never count as an empty/complete backup.
    publish(session, &owner, &[(UNICODE, text(ORIGINAL))])?;
    {
        let guard = Open::acquire(owner.0)?;
        // SAFETY: The verified station's private STATIC deliberately provides
        // no WM_RENDERFORMAT response. Verify the advertisement by enumeration.
        unsafe {
            SetClipboardData(html, null_mut());
        }
        assert!(guard.formats()?.iter().any(|(format, _)| *format == html));
    }
    assert!(backup(version().ok_or(Error::Unavailable)?).is_err());
    assert_text(version().ok_or(Error::Unavailable)?, ORIGINAL)?;
    session.record("delayed-backup-rejected")?;

    let original = publish(session, &owner, &rich)?;
    let saved = backup(original)?;
    source.copy();
    let temporary = copied_version(original, pid)?.ok_or(Error::Changed)?;
    assert_eq!(
        saved.restore_if_current(temporary, pid.wrapping_add(1)),
        Err(Error::Changed)
    );
    // The peer can notify the previous owner synchronously. Retire the EDIT
    // before waiting for the peer, so it has no unpumped owner window.
    drop(source);
    session.run("clipboard::windows::native::competing_child")?;
    assert_eq!(
        saved.restore_if_current(temporary, pid),
        Err(Error::Changed)
    );
    assert_text(version().ok_or(Error::Unavailable)?, LATEST)?;
    session.record("competing-process-preserved")?;
    publish(session, &owner, &[])?;
    Ok(())
}
