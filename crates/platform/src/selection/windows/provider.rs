//! UIA interfaces are created, consumed and released on the helper's MTA
//! thread. Nothing in this module writes to the clipboard or changes focus.
use super::{
    Error, Foreground, MAX_UNITS, Operation, SelectionSnapshot, SelectionTarget, allowed, copy,
    identity,
};
mod bounds;
mod chromium;
mod editable;
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        UI::Accessibility::{
            CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomationElement,
            IUIAutomationTextPattern, IUIAutomationTextRange, UIA_E_ELEMENTNOTAVAILABLE,
            UIA_E_TIMEOUT, UIA_TextPatternId,
        },
    },
    core::IUnknown,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor};

const MAX_ANCESTORS: usize = 12;
const MAX_RANGES: i32 = 32;

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Each successful CoInitializeEx is balanced on this thread.
        unsafe { CoUninitialize() };
    }
}

fn classify(error: windows::core::Error) -> Error {
    match error.code().0 as u32 {
        UIA_E_ELEMENTNOTAVAILABLE => Error::Stale,
        UIA_E_TIMEOUT => Error::Timeout,
        0x80070005 => Error::Protected,
        _ => Error::Unavailable,
    }
}

fn screen(element: &IUIAutomationElement, target: SelectionTarget) -> Result<(), Error> {
    // SAFETY: This element belongs to the current MTA. Query identity and
    // password state only, never the control's Value, Name or document text.
    unsafe {
        if element.CurrentProcessId().map_err(classify)? as u32 != target.process {
            return Err(Error::Stale);
        }
        let hwnd = element.CurrentNativeWindowHandle().map_err(classify)?.0;
        if !hwnd.is_null()
            && (!identity(hwnd as isize).is_some_and(|(pid, _)| pid == target.process)
                || GetAncestor(hwnd, GA_ROOT) as isize != target.root)
        {
            return Err(Error::Stale);
        }
        if element
            .CurrentIsPassword()
            .map_err(|_| Error::Protected)?
            .as_bool()
        {
            return Err(Error::Protected);
        }
        if !element.CurrentIsEnabled().map_err(classify)?.as_bool() {
            return Err(Error::Unavailable);
        }
    }
    Ok(())
}

fn selection(
    pattern: &IUIAutomationTextPattern,
    geometry: bool,
    validate: impl Fn(&IUIAutomationTextRange) -> Result<(), Error>,
) -> Result<Option<SelectionSnapshot>, Error> {
    // SAFETY: COM owns the collection. The count and each returned BSTR are
    // bounded before conversion. A failed range invalidates the entire result.
    unsafe {
        let ranges = pattern.GetSelection().map_err(classify)?;
        let count = ranges.Length().map_err(classify)?;
        if count < 0 {
            return Err(Error::Unavailable);
        }
        if count > MAX_RANGES {
            return Err(Error::TooLarge);
        }
        let mut remaining = MAX_UNITS;
        let mut value = String::new();
        let mut bounds = bounds::Bounds::default();
        for index in 0..count {
            let range = ranges.GetElement(index).map_err(classify)?;
            validate(&range)?;
            // Request two extra units to detect truncation at a surrogate pair.
            let text = range.GetText((remaining + 2) as i32).map_err(classify)?;
            if text.is_empty() {
                continue;
            }
            if geometry {
                bounds.capture(&range)?;
            }
            let newline = usize::from(!value.is_empty());
            remaining = remaining
                .checked_sub(text.len() + newline)
                .ok_or(Error::TooLarge)?;
            if text.contains(&0) {
                return Err(Error::Unavailable);
            }
            if newline != 0 {
                value.push('\n');
            }
            value.push_str(&String::from_utf16(&text).map_err(|_| Error::Unavailable)?);
        }
        Ok((!value.is_empty()).then_some(SelectionSnapshot {
            text: value,
            rects: bounds.finish()?,
        }))
    }
}

fn still_active(target: SelectionTarget, owner: u32, geometry: bool) -> bool {
    if geometry {
        target.is_foreground()
    } else {
        allowed(target, owner)
    }
}

pub(super) fn editable(target: SelectionTarget) -> Result<Vec<i32>, Error> {
    editable::check(target)
}

fn client() -> Result<(Apartment, IUIAutomation), Error> {
    // SAFETY: The dedicated process owns a single MTA for this query. The
    // returned guard is held until every local COM interface has dropped.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(classify)?;
        let apartment = Apartment;
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation8, None::<&IUnknown>, CLSCTX_INPROC_SERVER)
                .or_else(|_| {
                    CoCreateInstance(&CUIAutomation, None::<&IUnknown>, CLSCTX_INPROC_SERVER)
                })
                .map_err(classify)?;
        Ok((apartment, automation))
    }
}

pub(super) fn query(
    target: SelectionTarget,
    owner: u32,
    operation: Operation,
) -> Result<Option<SelectionSnapshot>, Error> {
    let geometry = operation == Operation::ReadBounds;
    let check_only = !matches!(operation, Operation::Read | Operation::ReadBounds);
    let standard = copy::plain_edit(target)?;
    if check_only && !standard && chromium::supported(target) {
        // A virtual document found below a browser widget is never a
        // substitute for an exact keyboard target in a copy operation.
        return Err(Error::Protected);
    }
    // SAFETY: The isolated worker has not initialized COM elsewhere. All
    // obtained interfaces are local variables dropped before Apartment.
    unsafe {
        // The newer proxy exposes TextPattern for standard Win32 EDIT. Keep
        // the legacy client only for systems missing the newer COM class.
        let (_apartment, automation) = client()?;
        // Resolve the original native root first. Some Chromium providers
        // become available only after their top-level HWND has been probed.
        let root = automation
            .ElementFromHandle(HWND(target.root as _))
            .map_err(classify)?;
        screen(&root, target)?;
        if !check_only && chromium::supported(target) {
            return chromium::read(&automation, &root, target, owner, geometry);
        }
        let anchor = automation
            .ElementFromHandle(HWND(target.focus as _))
            .map_err(classify)?;
        screen(&anchor, target)?;
        if check_only && !standard {
            validate_copy_control(&automation, &anchor, target, operation)?;
        }
        if !still_active(target, owner, geometry) {
            return Err(Error::Stale);
        }
        let mut element = anchor.clone();
        if Foreground::capture().is_some_and(|source| source.identity().0 == target.root)
            && let Ok(focused) = automation.GetFocusedElement()
            && focused.CurrentProcessId().map_err(classify)? as u32 == target.process
        {
            screen(&focused, target)?;
            element = focused;
        }
        let walker = automation.RawViewWalker().map_err(classify)?;
        let mut candidate = None;
        let mut anchored = false;
        for _ in 0..MAX_ANCESTORS {
            screen(&element, target)?;
            anchored |= automation
                .CompareElements(&element, &anchor)
                .map_err(classify)?
                .as_bool();
            if !check_only && candidate.is_none() {
                match element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
                    Ok(pattern) => candidate = Some(pattern),
                    Err(e) => match classify(e) {
                        Error::Unavailable => {}
                        other => return Err(other),
                    },
                }
            }
            if automation
                .CompareElements(&element, &root)
                .map_err(classify)?
                .as_bool()
            {
                if !anchored || !still_active(target, owner, geometry) {
                    return Err(Error::Stale);
                }
                return match candidate {
                    Some(pattern) => selection(&pattern, geometry, |range| {
                        if geometry {
                            screen(&range.GetEnclosingElement().map_err(classify)?, target)?;
                            if !target.is_foreground() {
                                return Err(Error::Stale);
                            }
                        }
                        Ok(())
                    }),
                    None if check_only => Ok(None),
                    None => Err(Error::Unavailable),
                };
            }
            element = walker.GetParentElement(&element).map_err(classify)?;
        }
    }
    Err(Error::Stale)
}

/// Nonstandard controls may opt in only through a directly identified native
/// Edit or Document. Verify a real, nonempty range without reading its text.
fn validate_copy_control(
    automation: &IUIAutomation,
    anchor: &IUIAutomationElement,
    target: SelectionTarget,
    operation: Operation,
) -> Result<(), Error> {
    use windows::Win32::{
        System::Variant::VT_BOOL,
        UI::Accessibility::{
            TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start,
            UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_IsPasswordPropertyId,
        },
    };

    // SAFETY: We query only the native anchor resolved on this worker's MTA.
    // Refuse virtual descendants, missing protection metadata, ambiguous
    // ranges and an active control that differs from the original anchor.
    unsafe {
        let role = anchor.CurrentControlType().map_err(classify)?;
        if anchor.CurrentNativeWindowHandle().map_err(classify)?.0 as isize != target.focus
            || (role != UIA_EditControlTypeId && role != UIA_DocumentControlTypeId)
            || !anchor
                .CurrentIsKeyboardFocusable()
                .map_err(classify)?
                .as_bool()
            || anchor.CurrentIsOffscreen().map_err(classify)?.as_bool()
        {
            return Err(Error::Protected);
        }
        let password = anchor
            .GetCurrentPropertyValueEx(UIA_IsPasswordPropertyId, true)
            .map_err(|_| Error::Protected)?;
        if automation
            .CheckNotSupported(&password)
            .map_err(|_| Error::Protected)?
            .as_bool()
            || password.vt() != VT_BOOL
            || bool::try_from(&password).map_err(|_| Error::Protected)?
        {
            return Err(Error::Protected);
        }
        if operation == Operation::ConfirmFocus
            && (Foreground::capture().and_then(super::capture) != Some(target)
                || !anchor
                    .CurrentHasKeyboardFocus()
                    .map_err(classify)?
                    .as_bool()
                || !automation
                    .CompareElements(anchor, &automation.GetFocusedElement().map_err(classify)?)
                    .map_err(classify)?
                    .as_bool())
        {
            return Err(Error::Stale);
        }
        let pattern = anchor
            .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .map_err(classify)?;
        let ranges = pattern.GetSelection().map_err(classify)?;
        if ranges.Length().map_err(classify)? != 1 {
            return Err(Error::Unavailable);
        }
        let range = ranges.GetElement(0).map_err(classify)?;
        if range
            .CompareEndpoints(
                TextPatternRangeEndpoint_Start,
                &range,
                TextPatternRangeEndpoint_End,
            )
            .map_err(classify)?
            >= 0
        {
            return Err(Error::Unavailable);
        }
        let enclosing = range.GetEnclosingElement().map_err(classify)?;
        screen(&enclosing, target)?;
        if !automation
            .CompareElements(&enclosing, anchor)
            .map_err(classify)?
            .as_bool()
        {
            return Err(Error::Protected);
        }
    }
    Ok(())
}
