//! Embedded read-only documents can expose a parent provider and a separate
//! text provider. Resolve a single chain, never search sibling frames for text.
use super::super::bounds::Bounds;
use super::{
    Error, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, SelectionTarget,
    UIA_DocumentControlTypeId, UIA_TextPatternId, classify, screen,
};
use windows::Win32::{
    System::Variant::VT_BOOL,
    UI::Accessibility::{
        IUIAutomationTextRange, UIA_GroupControlTypeId, UIA_IsReadOnlyAttributeId,
        UIA_PaneControlTypeId, UIA_TextControlTypeId,
    },
};

fn require(ok: bool) -> Result<(), Error> {
    ok.then_some(()).ok_or(Error::Unavailable)
}

fn same(
    ui: &IUIAutomation,
    a: &IUIAutomationElement,
    b: &IUIAutomationElement,
) -> Result<bool, Error> {
    // SAFETY: All elements and the client belong to this helper MTA.
    Ok(unsafe { ui.CompareElements(a, b) }
        .map_err(classify)?
        .as_bool())
}

// A cold provider can publish its Document nodes first, then both
// mirrored selections on a later UIA snapshot. Only an entirely empty
// set can use the caller's existing bounded attach retry. A single
// selection or ambiguous frame must never trigger a best-effort read.
fn pair(counts: &[i32]) -> Result<Option<[usize; 2]>, Error> {
    require((2..=12).contains(&counts.len()))?;
    let mut pair = [0; 2];
    let mut used = 0;
    for (i, count) in counts.iter().enumerate() {
        match count {
            0 => (),
            1 if used < 2 => {
                pair[used] = i;
                used += 1;
            }
            _ => return Err(Error::Unavailable),
        }
    }
    match used {
        0 => Ok(None),
        2 => Ok(Some(pair)),
        _ => Err(Error::Unavailable),
    }
}

/// Windows' native UIA client sees both copies of the same PDF selection.
/// The two providers must be direct parent and child in the control view.
/// Every other visible document must be an ancestor with an empty selection.
pub(super) fn resolve(
    ui: &IUIAutomation,
    docs: &[IUIAutomationElement],
    target: SelectionTarget,
) -> Result<Option<(usize, usize)>, Error> {
    // SAFETY: Only the callers' screened, in-process Document elements.
    unsafe {
        let mut counts = Vec::with_capacity(docs.len());
        for doc in docs {
            require(doc.CurrentFrameworkId().map_err(classify)? == "Chrome")?;
            let pattern = doc
                .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                .map_err(classify)?;
            counts.push(
                pattern
                    .GetSelection()
                    .map_err(classify)?
                    .Length()
                    .map_err(classify)?,
            );
        }
        let Some([a, b]) = pair(&counts)? else {
            return Ok(None);
        };
        let controls = ui.ControlViewWalker().map_err(classify)?;
        let (chosen, mirror) = if same(
            ui,
            &controls.GetParentElement(&docs[b]).map_err(classify)?,
            &docs[a],
        )? {
            (a, b)
        } else if same(
            ui,
            &controls.GetParentElement(&docs[a]).map_err(classify)?,
            &docs[b],
        )? {
            (b, a)
        } else {
            return Err(Error::Unavailable);
        };
        require(!same(ui, &docs[chosen], &docs[mirror])?)?;
        let walker = ui.RawViewWalker().map_err(classify)?;
        let mut seen = vec![false; docs.len()];
        seen[mirror] = true;
        let mut node = docs[chosen].clone();
        for _ in 0..32 {
            screen(&node, target)?;
            if node.CurrentControlType().map_err(classify)? == UIA_DocumentControlTypeId {
                for (i, doc) in docs.iter().enumerate() {
                    if same(ui, &node, doc)? {
                        require(!seen[i])?;
                        seen[i] = true;
                    }
                }
                if seen.iter().all(|v| *v) {
                    return Ok(Some((chosen, mirror)));
                }
            }
            if node.CurrentNativeWindowHandle().map_err(classify)?.0 as isize == target.root {
                break;
            }
            node = walker.GetParentElement(&node).map_err(classify)?;
        }
    }
    Err(Error::Unavailable)
}

fn boxes(range: &IUIAutomationTextRange) -> Result<Vec<crate::Rect>, Error> {
    // SAFETY: Read only physical rectangles and the explicit read-only flag.
    let flag = unsafe { range.GetAttributeValue(UIA_IsReadOnlyAttributeId) }.map_err(classify)?;
    if flag.vt() != VT_BOOL || bool::try_from(&flag).ok() != Some(true) {
        return Err(Error::Protected);
    }
    let mut bounds = Bounds::default();
    bounds.capture(range)?;
    let rects = bounds.finish()?;
    require(!rects.is_empty())?;
    Ok(rects)
}

#[derive(Default, Clone, Copy)]
struct Bridge {
    own: bool,
    chromium: bool,
    pane: bool,
    group: bool,
    visible: bool,
    password: bool,
    native: bool,
    control: bool,
    content: bool,
    focusable: bool,
    focused: bool,
    enabled: bool,
}

impl Bridge {
    fn inspect(link: &IUIAutomationElement, target: SelectionTarget) -> Result<Self, Error> {
        // SAFETY: Inspect only structural properties on the UIA helper MTA.
        unsafe {
            let kind = link.CurrentControlType().map_err(classify)?;
            Ok(Self {
                own: link.CurrentProcessId().map_err(classify)? as u32 == target.process,
                chromium: link.CurrentFrameworkId().map_err(classify)? == "Chrome",
                pane: kind == UIA_PaneControlTypeId,
                group: kind == UIA_GroupControlTypeId,
                visible: !link.CurrentIsOffscreen().map_err(classify)?.as_bool(),
                password: link
                    .CurrentIsPassword()
                    .map_err(|_| Error::Protected)?
                    .as_bool(),
                native: !link
                    .CurrentNativeWindowHandle()
                    .map_err(classify)?
                    .0
                    .is_null(),
                control: link.CurrentIsControlElement().map_err(classify)?.as_bool(),
                content: link.CurrentIsContentElement().map_err(classify)?.as_bool(),
                focusable: link
                    .CurrentIsKeyboardFocusable()
                    .map_err(classify)?
                    .as_bool(),
                focused: link.CurrentHasKeyboardFocus().map_err(classify)?.as_bool(),
                enabled: link.CurrentIsEnabled().map_err(classify)?.as_bool(),
            })
        }
    }
    fn inert(self) -> bool {
        self.non_control() && self.pane && !self.group && !self.enabled
    }
    fn inline_group(self) -> bool {
        self.non_control() && !self.pane && self.group && self.enabled
    }
    fn non_control(self) -> bool {
        self.own
            && self.chromium
            && self.visible
            && !self.password
            && !self.native
            && !self.control
            && !self.content
            && !self.focusable
            && !self.focused
    }
}

/// Chrome's PDF viewer has an inert, non-control Pane between two enabled
/// Document providers. This link must not be treated as a text source.
/// Require independent agreement of the raw path, control parent, selected
/// text element and both providers' physical selection before any GetText.
pub(super) fn verify(
    ui: &IUIAutomation,
    range: &IUIAutomationTextRange,
    outer: &IUIAutomationElement,
    mirror: &IUIAutomationElement,
    target: SelectionTarget,
) -> Result<(), Error> {
    let rects = boxes(range)?;
    // SAFETY: Bounded walks from the requested range, on the original MTA.
    // Each active element passes exactly the ordinary ownership, enabled,
    // password and HWND checks. Reject detached or intermediary controls.
    unsafe {
        let raw = ui.RawViewWalker().map_err(classify)?;
        let leaf = range.GetEnclosingElement().map_err(classify)?;
        let mut inner = leaf.clone();
        for depth in 0..16 {
            screen(&inner, target)?;
            require(
                !inner.CurrentIsOffscreen().map_err(classify)?.as_bool()
                    && inner
                        .CurrentNativeWindowHandle()
                        .map_err(classify)?
                        .0
                        .is_null(),
            )?;
            let kind = inner.CurrentControlType().map_err(classify)?;
            if kind == UIA_DocumentControlTypeId {
                break;
            }
            require(if depth == 0 {
                kind == UIA_TextControlTypeId || kind == UIA_GroupControlTypeId
            } else {
                kind == UIA_GroupControlTypeId
            })?;
            inner = raw.GetParentElement(&inner).map_err(classify)?;
        }
        require(
            inner.CurrentControlType().map_err(classify)? == UIA_DocumentControlTypeId
                && !same(ui, &inner, outer)?
                && same(ui, &inner, mirror)?,
        )?;
        let inner_focusable = inner
            .CurrentIsKeyboardFocusable()
            .map_err(classify)?
            .as_bool();
        require(
            outer
                .CurrentIsKeyboardFocusable()
                .map_err(classify)?
                .as_bool(),
        )?;
        for doc in [&inner, outer] {
            screen(doc, target)?;
            require(
                doc.CurrentFrameworkId().map_err(classify)? == "Chrome"
                    && doc.CurrentIsControlElement().map_err(classify)?.as_bool()
                    && !doc.CurrentIsOffscreen().map_err(classify)?.as_bool()
                    && doc
                        .CurrentNativeWindowHandle()
                        .map_err(classify)?
                        .0
                        .is_null(),
            )?;
            let frame = doc.CurrentBoundingRectangle().map_err(classify)?;
            require(rects.iter().any(|r| {
                r.x().saturating_add(r.width()) > frame.left
                    && r.y().saturating_add(r.height()) > frame.top
                    && r.x() < frame.right
                    && r.y() < frame.bottom
            }))?;
        }
        let link = raw.GetParentElement(&inner).map_err(classify)?;
        if !Bridge::inspect(&link, target)?.inert() {
            return Err(Error::Protected);
        }
        let parent = raw.GetParentElement(&link).map_err(classify)?;
        // In Edge the inner content document is not focusable. It is
        // wrapped by one additional non-control Group. Require both facts
        // together, with the very same control-view parent as in Chrome.
        if inner_focusable {
            require(same(ui, &parent, outer)?)?;
        } else {
            require(
                !inner.CurrentHasKeyboardFocus().map_err(classify)?.as_bool()
                    && inner.CurrentIsContentElement().map_err(classify)?.as_bool()
                    && outer.CurrentIsContentElement().map_err(classify)?.as_bool(),
            )?;
            if !Bridge::inspect(&parent, target)?.inline_group() {
                return Err(Error::Protected);
            }
            require(same(
                ui,
                &raw.GetParentElement(&parent).map_err(classify)?,
                outer,
            )?)?;
        }
        let controls = ui.ControlViewWalker().map_err(classify)?;
        require(same(
            ui,
            &controls.GetParentElement(&inner).map_err(classify)?,
            outer,
        )?)?;
        let nested = inner
            .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .map_err(classify)?
            .GetSelection()
            .map_err(classify)?;
        require(nested.Length().map_err(classify)? == 1)?;
        let selection = nested.GetElement(0).map_err(classify)?;
        require(
            boxes(&selection)? == rects
                && same(
                    ui,
                    &selection.GetEnclosingElement().map_err(classify)?,
                    &leaf,
                )?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attaching_provider_can_defer_only_without_a_selection() {
        for size in 2..=12 {
            assert_eq!(pair(&vec![0; size]), Ok(None));
        }
        assert_eq!(pair(&[0, 0, 0, 0]), Ok(None));
        assert_eq!(pair(&[0, 0, 1, 1]), Ok(Some([2, 3])));
        for invalid in [1, -1, 2] {
            assert_eq!(pair(&[0, 0, invalid, 0]), Err(Error::Unavailable));
        }
    }

    #[test]
    fn nested_documents_never_guess_a_selection() {
        assert_eq!(pair(&[0, 0, 1, 1]), Ok(Some([2, 3])));
        assert_eq!(pair(&[1, 0, 1]), Ok(Some([0, 2])));
        for counts in [
            &[][..],
            &[1],
            &[0, 0, 1, 0],
            &[1, -1],
            &[0, 2],
            &[0, 1],
            &[1, 1, 1],
            &[0; 13],
        ] {
            assert!(pair(counts).is_err());
        }
    }

    #[test]
    fn only_the_unfocusable_provider_link_is_inert() {
        let valid = Bridge {
            own: true,
            chromium: true,
            pane: true,
            visible: true,
            ..Default::default()
        };
        assert!(valid.inert());
        let group = Bridge {
            pane: false,
            group: true,
            enabled: true,
            ..valid
        };
        assert!(group.inline_group());
        assert!(!group.inert() && !valid.inline_group());
        assert!(
            !Bridge {
                enabled: false,
                ..group
            }
            .inline_group()
        );
        assert!(
            !Bridge {
                group: false,
                ..group
            }
            .inline_group()
        );
        assert!(
            !Bridge {
                pane: true,
                ..group
            }
            .inline_group()
        );
        for invalid in [
            Bridge {
                own: false,
                ..valid
            },
            Bridge {
                chromium: false,
                ..valid
            },
            Bridge {
                pane: false,
                ..valid
            },
            Bridge {
                visible: false,
                ..valid
            },
            Bridge {
                password: true,
                ..valid
            },
            Bridge {
                native: true,
                ..valid
            },
            Bridge {
                control: true,
                ..valid
            },
            Bridge {
                content: true,
                ..valid
            },
            Bridge {
                focusable: true,
                ..valid
            },
            Bridge {
                focused: true,
                ..valid
            },
            Bridge {
                enabled: true,
                ..valid
            },
        ] {
            assert!(!invalid.inert());
            if !invalid.non_control() {
                assert!(
                    !Bridge {
                        pane: false,
                        group: true,
                        enabled: true,
                        ..invalid
                    }
                    .inline_group()
                );
            }
        }
    }
}
