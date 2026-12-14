use super::*;
use gpui_kit::component::select::{Select, SelectEvent, SelectItem, SelectState};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Value {
    Region(Mode),
    Entry(EntryMode),
}
impl Value {
    fn options(self, lang: Language) -> Vec<Choice> {
        let items = match self {
            Self::Region(_) => Mode::ALL.map(|mode| {
                (
                    Self::Region(mode),
                    match mode {
                        Mode::Rectangle => Label::Rectangle,
                        Mode::Freehand => Label::Freehand,
                        Mode::Polygon => Label::Polygon,
                        Mode::Windows => Label::Windows,
                    },
                )
            }),
            Self::Entry(_) => [
                (Self::Entry(EntryMode::Manual), Label::Manual),
                (Self::Entry(EntryMode::StartStopButton), Label::StartStop),
                (Self::Entry(EntryMode::Vertical), Label::Vertical),
                (Self::Entry(EntryMode::Horizontal), Label::Horizontal),
            ],
        };
        items
            .into_iter()
            .map(|(value, name)| Choice {
                value,
                title: name.get(lang),
            })
            .collect()
    }
}

#[derive(Clone)]
pub(super) struct Choice {
    value: Value,
    title: &'static str,
}
impl SelectItem for Choice {
    type Value = Value;
    fn title(&self) -> SharedString {
        self.title.into()
    }
    fn value(&self) -> &Self::Value {
        &self.value
    }
}

pub(super) struct Picker {
    pub state: Entity<SelectState<Vec<Choice>>>,
    language: Language,
    _events: Subscription,
}
impl Picker {
    pub fn new(selected: Value, window: &mut Window, cx: &mut Context<CaptureSettings>) -> Self {
        let language = language(cx);
        let state = cx.new(|cx| {
            let mut picker = SelectState::new(selected.options(language), None, window, cx);
            picker.set_selected_value(&selected, window, cx);
            picker
        });
        let events = cx.subscribe_in(&state, window, |this, _, event, window, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                let change = match *value {
                    Value::Region(mode) => CaptureChange::DefaultMode(mode),
                    Value::Entry(entry) => CaptureChange::Entry(entry),
                };
                this.change(change, cx);
                // Selection becomes authoritative only after persistence succeeds.
                this.sync_pickers(window, cx);
            }
        });
        Self {
            state,
            language,
            _events: events,
        }
    }

    pub fn sync(
        &mut self,
        selected: Value,
        window: &mut Window,
        cx: &mut Context<CaptureSettings>,
    ) {
        let new = language(cx);
        let changed = new != self.language;
        self.language = new;
        self.state.update(cx, |picker, cx| {
            if changed {
                picker.set_items(selected.options(new), window, cx);
            }
            if picker.selected_value() != Some(&selected) {
                picker.set_selected_value(&selected, window, cx);
            }
        });
    }

    pub fn render(&self, id: &'static str, label: Label, busy: bool, cx: &App) -> Div {
        let label = text(cx, label);
        h_flex()
            .w_full()
            .min_w_0()
            .gap_4()
            .child(div().flex_1().min_w_0().text_sm().child(label))
            .child(
                div().w(rems(15.)).flex_none().child(
                    Select::new(&self.state)
                        .id(id)
                        .accessibility_label(label)
                        .w_full()
                        .menu_max_h(rems(13.))
                        .disabled(busy),
                ),
            )
    }
}
