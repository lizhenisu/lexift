//! Metadata-only proof for one foreground paste attempt. Never request
//! Value, Name, TextPattern.GetText or a document's descendants.
use super::*;
use windows::Win32::{
    System::{
        Com::SAFEARRAY,
        Ole::{
            SafeArrayDestroy, SafeArrayGetDim, SafeArrayGetElement, SafeArrayGetElemsize,
            SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayGetVartype,
        },
        Variant::{VT_BOOL, VT_I4},
    },
    UI::Accessibility::{
        IUIAutomationValuePattern, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
        UIA_IsPasswordPropertyId, UIA_IsReadOnlyAttributeId, UIA_TextEditPatternId,
        UIA_ValuePatternId,
    },
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ES_READONLY, GWL_STYLE, GetWindowLongW};

struct Runtime(*mut SAFEARRAY);
impl Drop for Runtime {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Sole owner of the array returned by GetRuntimeId.
            unsafe {
                let _ = SafeArrayDestroy(self.0);
            }
        }
    }
}
impl Runtime {
    fn words(self) -> Result<Vec<i32>, Error> {
        // SAFETY: Verify one-dimensional i32 storage before reading. Every
        // output has the exact validated element width, bounded to 128.
        unsafe {
            if self.0.is_null()
                || SafeArrayGetDim(self.0) != 1
                || SafeArrayGetElemsize(self.0) != size_of::<i32>() as u32
                || SafeArrayGetVartype(self.0).ok() != Some(VT_I4)
            {
                return Err(Error::Protected);
            }
            let lower = SafeArrayGetLBound(self.0, 1).map_err(classify)?;
            let upper = SafeArrayGetUBound(self.0, 1).map_err(classify)?;
            let n = i64::from(upper) - i64::from(lower) + 1;
            if !(1..=super::super::MAX_RUNTIME as i64).contains(&n) {
                return Err(Error::Protected);
            }
            let mut words = Vec::with_capacity(n as usize);
            for index in lower..=upper {
                let mut value = 0i32;
                SafeArrayGetElement(self.0, &index, (&raw mut value).cast()).map_err(classify)?;
                words.push(value);
            }
            Ok(words)
        }
    }
}

fn writable(element: &IUIAutomationElement) -> Result<(), Error> {
    // SAFETY: On the helper MTA, inspect only read-only metadata. A provider
    // exposing ValuePattern must explicitly say false. For a rich editor the
    // selection must be a single range with an unambiguous false attribute.
    unsafe {
        if let Ok(value) =
            element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
        {
            if !value.CurrentIsReadOnly().map_err(classify)?.as_bool() {
                return Ok(());
            }
        } else {
            let editor = element
                .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextEditPatternId)
                .map_err(|_| Error::Protected)?;
            let ranges = editor.GetSelection().map_err(classify)?;
            if ranges.Length().map_err(classify)? == 1 {
                let read_only = ranges
                    .GetElement(0)
                    .map_err(classify)?
                    .GetAttributeValue(UIA_IsReadOnlyAttributeId)
                    .map_err(classify)?;
                if read_only.vt() == VT_BOOL && bool::try_from(&read_only).ok() == Some(false) {
                    return Ok(());
                }
            }
        }
    }
    Err(Error::Protected)
}

pub(super) fn check(target: SelectionTarget) -> Result<Vec<i32>, Error> {
    if !target.is_foreground() {
        return Err(Error::Stale);
    }
    let standard = copy::plain_edit(target)?;
    // SAFETY: Only a known Win32 Edit control is queried for ES_READONLY.
    if standard && unsafe { GetWindowLongW(target.focus as _, GWL_STYLE) } & ES_READONLY != 0 {
        return Err(Error::Protected);
    }
    let (_apartment, automation) = super::client()?;
    // SAFETY: The worker has one MTA. Every interface stays inside it and
    // is dropped before the apartment. Reject ambiguous virtual descendants
    // unless both the focused native anchor and original root are ancestors.
    unsafe {
        let root = automation
            .ElementFromHandle(HWND(target.root as _))
            .map_err(classify)?;
        let anchor = automation
            .ElementFromHandle(HWND(target.focus as _))
            .map_err(classify)?;
        let focused = automation.GetFocusedElement().map_err(classify)?;
        screen(&focused, target)?;
        let role = focused.CurrentControlType().map_err(classify)?;
        if !matches!(role,r if r==UIA_EditControlTypeId || r==UIA_DocumentControlTypeId)
            || !focused
                .CurrentHasKeyboardFocus()
                .map_err(classify)?
                .as_bool()
            || !focused
                .CurrentIsKeyboardFocusable()
                .map_err(classify)?
                .as_bool()
            || focused.CurrentIsOffscreen().map_err(classify)?.as_bool()
        {
            return Err(Error::Protected);
        }
        let password = focused
            .GetCurrentPropertyValueEx(UIA_IsPasswordPropertyId, true)
            .map_err(classify)?;
        if password.vt() != VT_BOOL || bool::try_from(&password).ok() != Some(false) {
            return Err(Error::Protected);
        }
        let walker = automation.RawViewWalker().map_err(classify)?;
        let mut item = focused.clone();
        let mut anchored = false;
        for _ in 0..MAX_ANCESTORS {
            screen(&item, target)?;
            anchored |= automation
                .CompareElements(&item, &anchor)
                .map_err(classify)?
                .as_bool();
            if automation
                .CompareElements(&item, &root)
                .map_err(classify)?
                .as_bool()
            {
                if !anchored {
                    return Err(Error::Stale);
                }
                writable(&focused)?;
                let id = Runtime(focused.GetRuntimeId().map_err(classify)?).words()?;
                if !automation
                    .CompareElements(&focused, &automation.GetFocusedElement().map_err(classify)?)
                    .map_err(classify)?
                    .as_bool()
                    || !target.is_foreground()
                {
                    return Err(Error::Stale);
                }
                return Ok(id);
            }
            item = walker.GetParentElement(&item).map_err(classify)?;
        }
    }
    Err(Error::Stale)
}
