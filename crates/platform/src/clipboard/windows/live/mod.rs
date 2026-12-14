//! Test builds fail closed. Only a private station worker or the holder of
//! a fresh, explicitly granted live-test control mapping may access Windows.
#[cfg(test)]
mod guardian;
#[cfg(test)]
mod samples;
mod shared;
#[cfg(test)]
mod witness;

use super::Prepared;
use super::{Access, Error, Kind, Open, raw_stamp};
use shared::{CLOSED, COPY, DRAIN_COPY, Mapping, READY, RESTORED, SEALED_RESTORE, SEALED_WRITE};
use shared::{ROLLED_BACK, WRITE_SELECTION, WRITE_TEXT, WRITE_TRIM, WRITTEN};
use std::{
    ptr::null_mut,
    sync::{OnceLock, atomic::Ordering::SeqCst},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM},
        System::{
            DataExchange::{GetClipboardOwner, RegisterClipboardFormatW},
            Ole::*,
            Threading::GetCurrentProcessId,
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GA_ROOT, GetAncestor, GetClassNameW, GetWindowThreadProcessId,
        },
    },
    core::w,
};

static SESSION: OnceLock<Mapping> = OnceLock::new();
#[cfg(test)]
static PRIVATE_STATION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const SELECTION: &str = "  测试 β🚀  ";
const RICH: &str = "\u{3000}  Lexift demo\r\n示例 文本\t42  \u{3000}";

fn expected_text(phase: u32) -> Result<&'static str, Error> {
    match phase {
        WRITE_TEXT => Ok(RICH),
        WRITE_TRIM => Ok(RICH.trim()),
        WRITE_SELECTION => Ok(SELECTION),
        _ => Err(Error::Unavailable),
    }
}

fn markers(session: &Mapping, round: u32) -> Result<Vec<Prepared>, Error> {
    let ids = marker_ids()?;
    Ok(vec![
        Prepared::global(ids[1], &1u32.to_le_bytes())?,
        Prepared::global(ids[2], &0u32.to_le_bytes())?,
        Prepared::global(ids[3], &0u32.to_le_bytes())?,
        Prepared::global(ids[0], &session.marker(round))?,
    ])
}

pub(super) fn before_write(expected: u32, text: &str) -> Result<(), Error> {
    if let Some(session) = scope()? {
        valid(
            expected_text(session.phase())? == text
                && expected != 0
                && expected == session.control().stamp.load(SeqCst)
                && matches_lease(session),
        )?;
    }
    Ok(())
}

pub(super) fn write_prefix(expected: u32, text: &str) -> Result<Vec<Prepared>, Error> {
    before_write(expected, text)?;
    scope()?.map_or_else(
        || Ok(Vec::new()),
        |session| markers(session, session.round()),
    )
}

pub(super) fn after_write(
    guard: &Open,
    hwnd: HWND,
    expected: u32,
    result: &Result<u32, Error>,
) -> Result<(), Error> {
    if let Some(session) = scope()?
        && raw_stamp() != Some(expected)
    {
        let current = raw_stamp().ok_or(Error::Changed)?;
        valid(owner() == hwnd && owns(hwnd, pid()))?;
        marker_matches(guard, session)?;
        let phase = if result.is_ok() { WRITTEN } else { ROLLED_BACK };
        session.record_owner(hwnd, pid(), current, phase);
    }
    Ok(())
}

/// Windows may create text aliases on CloseClipboard. Only reconcile a
/// different stamp during this *specific* lock release, with the same live
/// owning HWND, round marker and exact, ordered synthetic objects. Nothing
/// on this path is ever used for the user's original media.
pub(super) fn close_sample(guard: Open, hwnd: HWND, stamp: u32) -> Result<u32, Error> {
    let Some(session) = scope()? else {
        return Ok(stamp);
    };
    let ids = |lock: &Open| -> Result<Vec<u32>, Error> {
        let mut result = Vec::new();
        for (id, _) in lock.formats()? {
            if ![CF_TEXT, CF_LOCALE, CF_OEMTEXT]
                .into_iter()
                .any(|a| id == u32::from(a))
            {
                result.push(id);
            }
        }
        Ok(result)
    };
    valid(
        matches_lease(session)
            && raw_stamp() == Some(stamp)
            && owner() == hwnd
            && owns(hwnd, pid()),
    )?;
    marker_matches(&guard, session)?;
    let formats = ids(&guard)?;
    valid(formats.len() <= 8)?;
    let payload = formats
        .iter()
        .map(|id| guard.bytes(*id, 256 * 1024))
        .collect::<Result<Vec<_>, _>>()?;
    drop(guard);
    let after = raw_stamp().ok_or(Error::Unavailable)?;
    if after == stamp {
        return handoff(session, stamp);
    }
    let lock = Open::raw_acquire(null_mut())?;
    valid(owner() == hwnd && owns(hwnd, pid()) && raw_stamp() == Some(after))?;
    marker_matches(&lock, session)?;
    valid(ids(&lock)? == formats)?;
    for (format, bytes) in formats.into_iter().zip(payload) {
        valid(lock.bytes(format, 256 * 1024)? == bytes)?;
    }
    valid(owner() == hwnd && owns(hwnd, pid()) && raw_stamp() == Some(after))?;
    session
        .control()
        .stamp
        .compare_exchange(stamp, after, SeqCst, SeqCst)
        .map_err(|_| Error::Changed)?;
    drop(lock);
    handoff(session, after)
}

fn handoff(session: &Mapping, stamp: u32) -> Result<u32, Error> {
    if session.guardian {
        return Ok(stamp);
    }
    let phase = session.phase();
    let sealed = match phase {
        WRITTEN => SEALED_WRITE,
        RESTORED => SEALED_RESTORE,
        _ => return Err(Error::Changed),
    };
    let state = session.control();
    let round = session.round();
    valid(matches_lease(session) && state.owner_pid.load(SeqCst) == pid())?;
    state
        .phase
        .compare_exchange(phase, sealed, SeqCst, SeqCst)
        .map_err(|_| Error::Changed)?;
    session.wait_for_handoff()?;
    valid(
        session.phase() == READY
            && session.round() != round
            && state.owner.load(SeqCst) == state.guardian.load(SeqCst)
            && state.owner_pid.load(SeqCst) == state.guardian_pid.load(SeqCst)
            && matches_lease(session),
    )?;
    Ok(stamp)
}

fn valid(allowed: bool) -> Result<(), Error> {
    if allowed { Ok(()) } else { Err(Error::Changed) }
}
fn pid() -> u32 {
    // SAFETY: Read only the caller's process ID.
    unsafe { GetCurrentProcessId() }
}
fn owns(hwnd: HWND, expected: u32) -> bool {
    let mut actual = 0;
    // SAFETY: Windows resolves the opaque handle, no window data is read.
    !hwnd.is_null()
        && expected != 0
        && unsafe { GetWindowThreadProcessId(hwnd, &mut actual) } != 0
        && actual == expected
}
fn owner() -> HWND {
    // SAFETY: Used to compare identity only. No ownership transfer.
    unsafe { GetClipboardOwner() }
}
fn marker_ids() -> Result<[u32; 4], Error> {
    static IDS: OnceLock<[u32; 4]> = OnceLock::new();
    let ids = *IDS.get_or_init(|| {
        // SAFETY: All format names are fixed NUL-terminated literals.
        unsafe {
            [
                RegisterClipboardFormatW(w!("LexiftNext.Test.Live.v1")),
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
                RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
                RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
            ]
        }
    });
    valid(ids.iter().all(|id| *id >= 0xc000))?;
    Ok(ids)
}

#[cfg(test)]
pub(super) fn allow_private_station() {
    // Called only in an isolated child after the independent station checks.
    PRIVATE_STATION.store(true, SeqCst);
}

fn scope() -> Result<Option<&'static Mapping>, Error> {
    #[cfg(test)]
    if PRIVATE_STATION.load(SeqCst) {
        return Ok(None);
    }
    let session = SESSION.get().ok_or(Error::Unavailable)?;
    if !session.guardian {
        let state = session.control();
        valid(
            !matches!(session.phase(), CLOSED | DRAIN_COPY)
                && state.app.load(SeqCst) == pid()
                && owns(
                    state.guardian.load(SeqCst) as HWND,
                    state.guardian_pid.load(SeqCst),
                ),
        )?;
    }
    Ok(Some(session))
}

pub(super) fn permit() -> Result<(), Error> {
    scope().map(|_| ())
}

fn matches_lease(session: &Mapping) -> bool {
    let state = session.control();
    let hwnd = owner();
    raw_stamp() == Some(state.stamp.load(SeqCst))
        && hwnd == state.owner.load(SeqCst) as HWND
        && owns(hwnd, state.owner_pid.load(SeqCst))
}

fn matches_edit(session: &Mapping) -> bool {
    let state = session.control();
    let hwnd = owner();
    let observed = state.copied.load(SeqCst);
    let edit = state.edit.load(SeqCst) as HWND;
    let root = state.edit_root.load(SeqCst) as HWND;
    let source = state.source.load(SeqCst);
    (session.phase() == COPY || (session.guardian && session.phase() == DRAIN_COPY))
        && (hwnd == edit || hwnd == root)
        && owns(edit, source) && owns(root, source)
        // SAFETY: Both handles must still belong to the designated process.
        && unsafe { GetAncestor(edit, GA_ROOT) } == root
        && raw_stamp().is_some_and(|current| {
            current != state.stamp.load(SeqCst) && (observed == 0 || observed == current)
        })
}

pub(super) fn version() -> Option<u32> {
    let session = scope().ok()?;
    if let Some(state) = session
        && !state.guardian
        && !matches_lease(state)
        && !matches_edit(state)
    {
        return None;
    }
    raw_stamp()
}

fn marker_matches(guard: &Open, session: &Mapping) -> Result<(), Error> {
    let ids = marker_ids()?;
    let marker = guard.bytes(ids[0], 96)?;
    let round = session.round();
    valid(
        round != 0
            && marker.starts_with(&session.marker(round))
            && marker[32..].iter().all(|&b| b == 0),
    )?;
    for (id, word) in ids[1..].iter().zip([1u32, 0, 0]) {
        let bytes = guard.bytes(*id, 64)?;
        valid(bytes.get(..4) == Some(&word.to_le_bytes()))?;
    }
    Ok(())
}

fn temporary_matches(guard: &Open, session: &Mapping) -> Result<(), Error> {
    valid(matches_edit(session))?;
    let ids = guard.formats()?;
    valid(ids.iter().all(|(id, _)| {
        [CF_UNICODETEXT, CF_TEXT, CF_OEMTEXT, CF_LOCALE]
            .into_iter()
            .any(|fmt| *id == u32::from(fmt))
    }))?;
    let captured = zeroize::Zeroizing::new(guard.bytes(CF_UNICODETEXT.into(), 128)?);
    let expected: Vec<u8> = SELECTION
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    valid(captured.starts_with(&expected) && matches_edit(session))
}

/// After the clipboard is locked, require both the exact object and the
/// session marker. An app attached to this test cannot inspect a new writer.
pub(super) fn check_open(guard: &Open) -> Result<(), Error> {
    if let Some(session) = scope()?
        && !session.guardian
    {
        if matches_lease(session) {
            marker_matches(guard, session)?;
        } else {
            temporary_matches(guard, session)?;
        }
    }
    Ok(())
}

pub(super) fn adjust_formats(guard: &Open, list: &mut [(u32, Kind)]) -> Result<(), Error> {
    let Some(session) = scope()? else {
        return Ok(());
    };
    // The guardian handles an unmodified original through normal product
    // policy. History exclusions on unmarked data are never bypassed.
    if session.guardian && session.phase() == 0 {
        return Ok(());
    }
    let ids = marker_ids()?;
    if list.iter().any(|(id, _)| *id == ids[0]) && matches_lease(session) {
        marker_matches(guard, session)?;
        for (id, kind) in list {
            if ids.contains(id) {
                *kind = Kind::Global;
            }
        }
    }
    Ok(())
}

pub(in crate::clipboard) fn authorize() -> Result<(), Error> {
    let session = Mapping::attach(false)?;
    let state = session.control();
    valid(
        session.phase() == READY
            && state.app.load(SeqCst) == 0
            && owns(
                state.guardian.load(SeqCst) as HWND,
                state.guardian_pid.load(SeqCst),
            )
            && state.guardian.load(SeqCst) == state.owner.load(SeqCst),
    )?;
    let guard = Open::raw_acquire(null_mut())?;
    valid(matches_lease(&session))?;
    marker_matches(&guard, &session)?;
    state
        .app
        .compare_exchange(0, pid(), SeqCst, SeqCst)
        .map_err(|_| Error::Unavailable)?;
    SESSION.set(session).map_err(|_| Error::Unavailable)
}

pub(in crate::clipboard) fn copy_target(process: u32, edit: isize) -> bool {
    let Ok(Some(session)) = scope() else {
        return false;
    };
    let state = session.control();
    !session.guardian
        && session.phase() == COPY
        && state.source.load(SeqCst) == process
        && state.edit.load(SeqCst) == edit
        && owns(edit as HWND, process)
        && matches_lease(session)
}

pub(super) fn before_restore(guard: &Open, stamp: u32, source: u32) -> Result<(), Error> {
    if let Some(session) = scope()?
        && !session.guardian
    {
        let state = session.control();
        valid(
            state.source.load(SeqCst) == source
                && state.copied.load(SeqCst) == stamp
                && raw_stamp() == Some(stamp),
        )?;
        temporary_matches(guard, session)?;
    }
    Ok(())
}

pub(super) fn observed_copy(stamp: u32, source: u32) -> Result<(), Error> {
    if let Some(session) = scope()?
        && !session.guardian
    {
        let state = session.control();
        valid(
            matches_edit(session)
                && source == state.source.load(SeqCst)
                && raw_stamp() == Some(stamp),
        )?;
        let previous = state
            .copied
            .compare_exchange(0, stamp, SeqCst, SeqCst)
            .unwrap_or_else(|v| v);
        valid(previous == 0 || previous == stamp)?;
    }
    Ok(())
}

pub(super) fn after_restore(guard: &Open, hwnd: HWND, stamp: u32) -> Result<(), Error> {
    if let Some(session) = scope()?
        && !session.guardian
    {
        valid(
            session.phase() == COPY
                && owner() == hwnd
                && owns(hwnd, pid())
                && raw_stamp() == Some(stamp),
        )?;
        marker_matches(guard, session)?;
        session.record_owner(hwnd, pid(), stamp, RESTORED);
    }
    Ok(())
}

/// Borrow only our own persistent shell HWND, so the guardian can still
/// verify ownership after a temporary panel and its worker have retired.
pub(super) fn writer_window() -> Result<Option<HWND>, Error> {
    let Some(session) = SESSION.get() else {
        return Ok(None);
    };
    if session.guardian {
        let hwnd = session.control().guardian.load(SeqCst) as HWND;
        return Ok((!hwnd.is_null() && owns(hwnd, pid())).then_some(hwnd));
    }
    permit()?;
    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> i32 {
        let mut actual = 0;
        // SAFETY: EnumWindows runs synchronously. Inspect class names only
        // for this process and store one verified result in the caller's slot.
        unsafe {
            let thread = GetWindowThreadProcessId(hwnd, &mut actual);
            if actual != pid() || thread == 0 {
                return 1;
            }
            let mut class = [0u16; 96];
            let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            if n > 0
                && class[..n as usize]
                    .iter()
                    .copied()
                    .eq(format!("LexiftNext.Shell.{thread}").encode_utf16())
            {
                *(param as *mut HWND) = hwnd;
                return 0;
            }
        }
        1
    }
    let mut hwnd = null_mut();
    // SAFETY: The callback can only write this stack slot during enumeration.
    unsafe {
        EnumWindows(Some(visit), (&raw mut hwnd) as LPARAM);
    }
    valid(owns(hwnd, pid()))?;
    Ok(Some(hwnd))
}
