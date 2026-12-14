//! Chromium can attach its virtual Document only after the initial root
//! probe. Resolve a single visible document inside that exact native window.
use super::{Error, SelectionSnapshot, SelectionTarget, classify, screen, selection, still_active};
use std::{thread, time::Duration};
use windows::Win32::{
    System::Variant::VARIANT,
    UI::Accessibility::{
        IUIAutomation, IUIAutomationCondition, IUIAutomationElement, IUIAutomationTextPattern,
        TreeScope_Descendants, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId,
        UIA_TextPatternId,
    },
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;

fn class(hwnd: isize) -> String {
    let mut buffer = [0_u16; 64];
    // SAFETY: Window class only, never the title or document contents.
    let count = unsafe { GetClassNameW(hwnd as _, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..count.max(0) as usize])
}

pub(super) fn supported(target: SelectionTarget) -> bool {
    class(target.root).starts_with("Chrome_WidgetWin_")
        && (target.focus == target.root || class(target.focus) == "Chrome_RenderWidgetHostHWND")
}

fn document(
    root: &IUIAutomationElement,
    condition: &IUIAutomationCondition,
    target: SelectionTarget,
) -> Result<Option<IUIAutomationElement>, Error> {
    // SAFETY: Request only Document nodes within this verified source root.
    // No text is read during candidate selection.
    unsafe {
        let docs = root
            .FindAll(TreeScope_Descendants, condition)
            .map_err(classify)?;
        let count = docs.Length().map_err(classify)?;
        if !(0..=12).contains(&count) {
            return Err(Error::Unavailable);
        }
        let frame = root.CurrentBoundingRectangle().map_err(classify)?;
        let mut chosen = None;
        for index in 0..count {
            let doc = docs.GetElement(index).map_err(classify)?;
            if doc.CurrentProcessId().map_err(classify)? as u32 != target.process
                || doc.CurrentIsOffscreen().map_err(classify)?.as_bool()
            {
                continue;
            }
            let rect = doc.CurrentBoundingRectangle().map_err(classify)?;
            if rect.left.max(frame.left) >= rect.right.min(frame.right)
                || rect.top.max(frame.top) >= rect.bottom.min(frame.bottom)
            {
                continue;
            }
            screen(&doc, target)?;
            if chosen.is_some() {
                return Err(Error::Unavailable);
            }
            chosen = Some(doc);
        }
        Ok(chosen)
    }
}

fn verify_path(
    automation: &IUIAutomation,
    mut node: IUIAutomationElement,
    ancestor: &IUIAutomationElement,
    target: SelectionTarget,
) -> Result<(), Error> {
    // SAFETY: Every enclosing UIA node must pass the ownership and password
    // checks. Never walk above the native root or follow a detached range.
    unsafe {
        let walker = automation.RawViewWalker().map_err(classify)?;
        for _ in 0..32 {
            screen(&node, target)?;
            if automation
                .CompareElements(&node, ancestor)
                .map_err(classify)?
                .as_bool()
            {
                return Ok(());
            }
            if node.CurrentNativeWindowHandle().map_err(classify)?.0 as isize == target.root {
                return Err(Error::Stale);
            }
            node = walker.GetParentElement(&node).map_err(classify)?;
        }
    }
    Err(Error::Stale)
}

pub(super) fn read(
    automation: &IUIAutomation,
    root: &IUIAutomationElement,
    target: SelectionTarget,
    owner: u32,
    geometry: bool,
) -> Result<Option<SelectionSnapshot>, Error> {
    // SAFETY: All interfaces stay in the worker MTA. Revalidate native
    // identity and document membership both before and after reading.
    unsafe {
        if root.CurrentNativeWindowHandle().map_err(classify)?.0 as isize != target.root {
            return Err(Error::Stale);
        }
        let condition = automation
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_DocumentControlTypeId.0),
            )
            .map_err(classify)?;
        for attempt in 0..6 {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(40));
            }
            if !still_active(target, owner, geometry) {
                return Err(Error::Stale);
            }
            if let Some(doc) = document(root, &condition, target)? {
                verify_path(automation, doc.clone(), root, target)?;
                let pattern = doc
                    .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                    .map_err(classify)?;
                let text = selection(&pattern, geometry, |range| {
                    let enclosing = range.GetEnclosingElement().map_err(classify)?;
                    verify_path(automation, enclosing, &doc, target)?;
                    still_active(target, owner, geometry)
                        .then_some(())
                        .ok_or(Error::Stale)
                })?;
                let current = document(root, &condition, target)?.ok_or(Error::Stale)?;
                if !still_active(target, owner, geometry)
                    || !automation
                        .CompareElements(&doc, &current)
                        .map_err(classify)?
                        .as_bool()
                {
                    return Err(Error::Stale);
                }
                return Ok(text);
            }
        }
    }
    Err(Error::Unavailable)
}
