//! Three process-local preferences. A restored object or draft can display
//! any stored family without becoming a preference for a subsequent drawing.
use super::{Canvas, FontState, Tool};
use gpui_kit::{App, Context, EventEmitter, Global, Subscription};
use lexift_ui::{Appearance, Language};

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
