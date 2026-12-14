//! This worker owns a single MTA for the lifetime of the capture. The cache
//! request intentionally omits Name, Value, TextPattern and control content.
use super::{Hit, Request, wire};
use lexift_capture::{ElementCandidate, Rect};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::HWND,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            Ole::{
                SafeArrayGetDim, SafeArrayGetElement, SafeArrayGetElemsize, SafeArrayGetLBound,
                SafeArrayGetUBound,
            },
            Variant::{VT_ARRAY, VT_I4},
        },
        UI::Accessibility::*,
    },
    core::{IUnknown, Interface},
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Balance this worker's successful CoInitializeEx call.
        unsafe { CoUninitialize() }
    }
}

pub struct Client {
    cache: IUIAutomationCacheRequest,
    walker: IUIAutomationTreeWalker,
    automation: IUIAutomation,
    _apartment: Apartment,
}

fn identity(element: &IUIAutomationElement, pid: u32) -> Option<Vec<i32>> {
    // SAFETY: The VARIANT owns the SAFEARRAY. Validate the exact variant
    // type and shape before reading at most 128 integers. VARIANT's own Drop
    // releases the array; do not call VariantClear on the same value twice.
    unsafe {
        let variant = element
            .GetCachedPropertyValue(UIA_RuntimeIdPropertyId)
            .ok()?;
        if variant.vt() != VT_ARRAY | VT_I4 {
            return None;
        }
        let items = variant.Anonymous.Anonymous.Anonymous.parray;
        if items.is_null() || SafeArrayGetDim(items) != 1 || SafeArrayGetElemsize(items) != 4 {
            return None;
        }
        let lo = SafeArrayGetLBound(items, 1).ok()?;
        let hi = SafeArrayGetUBound(items, 1).ok()?;
        let count = usize::try_from(i64::from(hi) - i64::from(lo) + 1).ok()?;
        if !(1..wire::MAX_ID).contains(&count) {
            return None;
        }
        let mut id = Vec::with_capacity(count + 1);
        id.push(pid as i32);
        for index in lo..=hi {
            let mut value = 0i32;
            SafeArrayGetElement(items, &index, (&raw mut value).cast()).ok()?;
            id.push(value);
        }
        Some(id)
    }
}

impl Client {
    pub fn new() -> windows::core::Result<Self> {
        // SAFETY: All objects stay on the isolated worker thread and drop
        // before the apartment. No application window or input hook exists.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let apartment = Apartment;
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None::<&IUnknown>, CLSCTX_INPROC_SERVER)?;
            let bounded: IUIAutomation2 = automation.cast()?;
            bounded.SetConnectionTimeout(50)?;
            bounded.SetTransactionTimeout(50)?;
            let cache = automation.CreateCacheRequest()?;
            cache.SetTreeScope(TreeScope_Element)?;
            for property in [
                UIA_BoundingRectanglePropertyId,
                UIA_RuntimeIdPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_ProcessIdPropertyId,
            ] {
                cache.AddProperty(property)?;
            }
            let walker = automation.ControlViewWalker()?;
            Ok(Self {
                cache,
                walker,
                automation,
                _apartment: apartment,
            })
        }
    }

    pub fn query(&self, request: Request) -> Option<Hit> {
        let w = request.window;
        if !crate::native::matches(w, request.thread) {
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(75);
        // SAFETY: Start at the verified frozen root, never the now-visible
        // overlay or desktop. Descend only along rectangles containing the
        // queried point and retain no interfaces after this request.
        unsafe {
            let root = self
                .automation
                .ElementFromHandleBuildCache(HWND(w.window.0 as _), &self.cache)
                .ok()?;
            let mut stack = vec![(root, None, 0usize)];
            let mut result = Hit::default();
            let mut visited = HashSet::new();
            let mut examined = 0usize;
            while let Some((element, parent, depth)) = stack.pop() {
                if Instant::now() >= deadline || examined >= wire::MAX_NODES {
                    return None;
                }
                examined += 1;
                if depth > 0
                    && let Ok(sibling) = self
                        .walker
                        .GetNextSiblingElementBuildCache(&element, &self.cache)
                {
                    stack.push((sibling, parent.clone(), depth));
                }
                if element.CachedProcessId().ok()? as u32 != w.process_id
                    || element.CachedIsOffscreen().ok()?.as_bool()
                {
                    continue;
                }
                let r = element.CachedBoundingRectangle().ok()?;
                let bounds = Rect::new(r.left, r.top, r.right, r.bottom);
                if !bounds.contains(request.point) {
                    continue;
                }
                let Some(id) = identity(&element, w.process_id) else {
                    continue;
                };
                if !visited.insert(id.clone()) {
                    return None;
                }
                result.nodes.push(ElementCandidate {
                    window: w.window,
                    id: id.clone(),
                    parent,
                    bounds,
                    order: examined as u32,
                });
                result.leaf = false;
                if depth < 16 {
                    match self
                        .walker
                        .GetFirstChildElementBuildCache(&element, &self.cache)
                    {
                        Ok(child) => stack.push((child, Some(id), depth + 1)),
                        Err(e) => {
                            result.leaf = e.code() == windows::core::HRESULT(0x80004003u32 as i32)
                        }
                    }
                }
            }
            if Instant::now() >= deadline || !crate::native::matches(w, request.thread) {
                return None;
            }
            Some(result)
        }
    }
}
