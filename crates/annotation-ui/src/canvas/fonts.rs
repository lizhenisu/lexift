//! Three process-local preferences. A restored object or draft can display
//! any stored family without becoming a preference for a subsequent drawing.
use super::{Canvas, FontState, Tool};
use gpui_kit::{App, Context, EventEmitter, Global, Subscription};
use lexift_ui::{Appearance, Language};

// Layout for interactive handles/caret placement uses thread-local fonts too.
// Each desktop can host several views and a restored pin concurrently. Only
// the last canvas on this thread should retire these shared resources.
pub(super) struct LayoutCache;

impl LayoutCache {
    pub(super) fn acquire() -> std::rc::Rc<Self> {
        use std::rc::{Rc, Weak};
        thread_local! {
            static CURRENT: std::cell::RefCell<Weak<LayoutCache>> = const { std::cell::RefCell::new(Weak::new()) };
        }
        CURRENT.with_borrow_mut(|current| {
            if let Some(cache) = current.upgrade() {
                return cache;
            }
            let cache = Rc::new(Self);
            *current = Rc::downgrade(&cache);
            cache
        })
    }
}

impl Drop for LayoutCache {
    fn drop(&mut self) {
        lexift_annotation::clear_render_cache();
    }
}

#[derive(Default)]
struct Choices([Option<String>; 3]);
impl Global for Choices {}

pub(crate) struct FontsChanged {
    pub(crate) loaded: bool,
}
impl EventEmitter<FontsChanged> for Canvas {}

fn slot(tool: Tool) -> Option<usize> {
    match tool {
        Tool::Text => Some(0),
        Tool::Sequence => Some(1),
        Tool::Watermark => Some(2),
        _ => None,
    }
}

pub(crate) fn remember(tool: Tool, family: String, cx: &mut App) {
    let Some(index) = slot(tool) else { return };
    if cx.try_global::<Choices>().is_none() {
        cx.set_global(Choices::default());
    }
    if cx.global::<Choices>().0[index].as_ref() != Some(&family) {
        cx.global_mut::<Choices>().0[index] = Some(family);
    }
}

pub(super) fn observe(cx: &mut Context<Canvas>) -> [Subscription; 2] {
    [
        cx.observe_global::<Appearance>(|canvas, cx| canvas.update_family(false, cx)),
        cx.observe_global::<Choices>(|canvas, cx| canvas.update_family(false, cx)),
    ]
}

impl Canvas {
    /// Only the next drawing's preset is updated here. Active text, selected
    /// annotations and the document watermark retain their original family.
    pub(super) fn update_family(&mut self, loaded: bool, cx: &mut Context<Self>) {
        if self.fonts != FontState::Ready {
            return;
        }
        let Some(index) = slot(self.tool()) else {
            return;
        };
        let language = cx
            .try_global::<Appearance>()
            .copied()
            .map(Appearance::language)
            .unwrap_or(Language::English);
        let family = cx
            .try_global::<Choices>()
            .and_then(|p| p.0[index].as_deref())
            .or_else(|| lexift_annotation::default_font_family(language.tag()));
        if let Some(family) = family
            && self.editor.settings().text.font_family != family
        {
            family.clone_into(&mut self.editor.settings_mut().text.font_family);
        } else if !loaded {
            return;
        }
        cx.emit(FontsChanged { loaded });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{AppContext, TestAppContext};
    use std::rc::Rc;

    #[gpui_kit::test]
    fn last_canvas_retires_the_ui_layout_cache(cx: &mut TestAppContext) {
        let first = cx.new(|cx| Canvas::new(Vec::new(), super::super::Host::Desktop, cx));
        let second = cx.new(|cx| Canvas::new(Vec::new(), super::super::Host::Pin, cx));
        let lease = cx.update(|cx| {
            let a = &first.read(cx)._layout_cache;
            let b = &second.read(cx)._layout_cache;
            assert!(Rc::ptr_eq(a, b));
            Rc::downgrade(a)
        });
        // GPUI retires entities at the end of the outer app update. Parking
        // the executor alone does not flush a drop outside an update.
        assert_eq!(lease.strong_count(), 2);
        cx.update(|_| drop(first));
        assert_eq!(lease.strong_count(), 1);
        cx.update(|_| drop(second));
        assert!(lease.upgrade().is_none());
    }
}
