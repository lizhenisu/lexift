use super::*;
use gpui_kit::component::select::{Select, SelectEvent, SelectItem, SelectState};

#[derive(Clone)]
pub(super) struct Choice {
    pub code: Option<&'static str>,
    title: &'static str,
}
impl SelectItem for Choice {
    type Value = Option<&'static str>;
    fn title(&self) -> SharedString {
        self.title.into()
    }
    fn value(&self) -> &Self::Value {
        &self.code
    }
}

pub(super) fn entries(lang: Language) -> Vec<Choice> {
    let mut choices = vec![
        Choice {
            code: Some("auto"),
            title: Label::Automatic.get(lang),
        },
        Choice {
            code: None,
            title: Label::Interface.get(lang),
        },
    ];
    choices.extend(
        [
            ("zh-CN", "简体中文"),
            ("zh-TW", "繁體中文"),
            ("en-US", "English (US)"),
            ("en-GB", "English (UK)"),
            ("ja", "日本語"),
            ("ko", "한국어"),
            ("de", "Deutsch"),
            ("fr", "Français"),
            ("es", "Español"),
            ("it", "Italiano"),
            ("pt-PT", "Português (Portugal)"),
            ("pt-BR", "Português (Brasil)"),
        ]
        .map(|(code, title)| Choice {
            code: Some(code),
            title,
        }),
    );
    choices
}

pub(super) struct Picker {
    pub state: Entity<SelectState<Vec<Choice>>>,
    language: Language,
    _events: Subscription,
}

impl Picker {
    pub fn new(window: &mut Window, cx: &mut Context<OcrSettings>) -> Self {
        let language = lang(cx);
        let choices = entries(language);
        let value = cx.try_global::<OcrStatus>().and_then(OcrStatus::language);
        let state = cx.new(|cx| {
            let mut state = SelectState::new(choices, None, window, cx);
            state.set_selected_value(&value, window, cx);
            state
        });
        let events = cx.subscribe_in(&state, window, |this, _, event, window, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                this.change(OcrChange::Language(*value), cx);
                this.picker.synchronize(window, cx);
            }
        });
        Self {
            state,
            language,
            _events: events,
        }
    }

    pub fn synchronize(&mut self, window: &mut Window, cx: &mut Context<OcrSettings>) {
        let Some(status) = cx.try_global::<OcrStatus>() else {
            return;
        };
        let selected = status.language;
        let language = lang(cx);
        let changed = language != self.language;
        self.language = language;
        self.state.update(cx, |picker, cx| {
            if changed {
                picker.set_items(entries(language), window, cx);
            }
            if picker.selected_value() != Some(&selected) {
                picker.set_selected_value(&selected, window, cx);
            }
        });
    }

    pub fn render(&self, busy: bool, cx: &App) -> Select<Vec<Choice>> {
        Select::new(&self.state)
            .id("ocr-language")
            .accessibility_label(text(cx, Label::Language))
            .w_full()
            .menu_max_h(rems(15.))
            .disabled(busy)
    }
}
