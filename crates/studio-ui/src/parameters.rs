//! Numeric capture sheet for a new desktop or the active rectangle.
#[cfg(test)]
mod language_tests;
mod model;
mod view;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Selectable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        select::{Select, SelectEvent, SelectItem, SelectState},
        switch::Switch,
        v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};
use lexift_capture::{AspectRatio, CustomCapture, CustomPreferences, presets::CustomPresets};
use lexift_ui::{Appearance, Language};
pub use model::Applied;
use model::Draft;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormEvent {
    Cancel,
    Drag,
    Apply(Applied),
    Manage(Option<CustomPreferences>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FieldChoice {
    Current,
    // Last selection and a built-in size can have the same dimensions.
    // SelectState matches by value when replacing translated item titles.
    Latest(u32, u32),
    Builtin(u32, u32),
    Saved(u64),
    Delay(u32),
}
#[derive(Clone)]
struct Choice(FieldChoice, SharedString);
impl SelectItem for Choice {
    type Value = FieldChoice;
    fn value(&self) -> &FieldChoice {
        &self.0
    }
    fn title(&self) -> SharedString {
        self.1.clone()
    }
}
type Picker = SelectState<Vec<Choice>>;
fn options(list: &CustomPresets, latest: Option<[u32; 2]>, lang: Language) -> Vec<Choice> {
    let mut items = vec![Choice(
        FieldChoice::Current,
        lang.text("自定义", "Custom").into(),
    )];
    if let Some([w, h]) = latest {
        items.push(Choice(
            FieldChoice::Latest(w, h),
            format!("{} · {w} × {h}", lang.text("上次选区", "Last selection")).into(),
        ));
    }
    items.extend(
        list.entries
            .iter()
            .map(|p| Choice(FieldChoice::Saved(p.id), p.title.clone().into())),
    );
    for (w, h) in [
        (1920, 1080),
        (1280, 720),
        (1080, 1080),
        (1080, 1920),
        (800, 600),
        (640, 480),
    ] {
        items.push(Choice(
            FieldChoice::Builtin(w, h),
            format!("{w} × {h}").into(),
        ));
    }
    items
}
fn delays(lang: Language) -> Vec<Choice> {
    CustomCapture::DELAYS
        .map(|d| {
            let name = if d == 0 {
                lang.text("立即", "Now").into()
            } else {
                format!("{} {}", d as f32 / 1000., lang.text("秒", "s")).into()
            };
            Choice(FieldChoice::Delay(d), name)
        })
        .to_vec()
}

pub struct Parameters {
    draft: Draft,
    fields: [Entity<InputState>; 4],
    choices: Entity<Picker>,
    delays: Entity<Picker>,
    presets: CustomPresets,
    last: Option<[u32; 2]>,
    new_capture: bool,
    busy: bool,
    error: bool,
    _events: Vec<Subscription>,
}
impl EventEmitter<FormEvent> for Parameters {}
impl Focusable for Parameters {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.fields[0].focus_handle(cx)
    }
}
impl Parameters {
    pub fn new(
        data: CustomPreferences,
        ratio: Option<AspectRatio>,
        new_capture: bool,
        presets: CustomPresets,
        last: Option<[u32; 2]>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let lang = cx.global::<Appearance>().language();
        let mut events = Vec::new();
        let draft = Draft::new(data, ratio);
        let fields = std::array::from_fn(|i| {
            let field = cx.new(|cx| {
                InputState::new(w, cx)
                    .default_value(draft.fields[i].clone())
                    .validate(|s, _| s.len() <= 64)
            });
            events.push(cx.subscribe_in(&field, w, move |v, f, e, w, cx| match e {
                InputEvent::Change if !f.read(cx).is_composing() => {
                    let value = f.read(cx).value().to_string();
                    if value != v.draft.fields[i] {
                        v.error = false;
                        if let Some(other) = v.draft.edit(i, value) {
                            v.sync_field(other, w, cx);
                        }
                        v.choices.update(cx, |s, cx| {
                            s.set_selected_value(&FieldChoice::Current, w, cx)
                        });
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => v.submit(cx),
                _ => {}
            }));
            field
        });
        let choices = cx.new(|cx| {
            let mut state = SelectState::new(options(&presets, last, lang), None, w, cx);
            state.set_selected_value(&FieldChoice::Current, w, cx);
            state
        });
        let delays = cx.new(|cx| {
            let mut state = SelectState::new(delays(lang), None, w, cx);
            state.set_selected_value(&FieldChoice::Delay(data.delay_ms), w, cx);
            state
        });
        for picker in [&choices, &delays] {
            events.push(cx.subscribe_in(picker, w, |v, _, e, w, cx| {
                if let SelectEvent::Confirm(Some(value)) = e {
                    v.choose(*value, w, cx);
                }
            }));
        }
        let mut displayed = lang;
        events.push(cx.observe_global_in::<Appearance>(w, move |this, w, cx| {
            let language = cx.global::<Appearance>().language();
            if displayed != language {
                displayed = language;
                this.translate_choices(language, w, cx);
            }
            cx.notify();
        }));
        let view = Self {
            draft,
            fields,
            choices,
            delays,
            presets,
            last,
            new_capture,
            busy: false,
            error: false,
            _events: events,
        };
        view.focus_first(w, cx);
        view
    }

    fn translate_choices(&self, language: Language, w: &mut Window, cx: &mut Context<Self>) {
        // Preserve both the list cursor and the selected item. Calling
        // choose() here would apply a preset again and overwrite the draft.
        self.choices.update(cx, |s, cx| {
            s.set_items(options(&self.presets, self.last, language), w, cx);
        });
        self.delays.update(cx, |s, cx| {
            s.set_items(delays(language), w, cx);
        });
    }
    pub fn focus_first(&self, w: &mut Window, cx: &mut App) {
        self.fields[0].update(cx, |f, cx| {
            f.focus(w, cx);
            f.select_all(w, cx);
        });
    }
    fn choose(&mut self, item: FieldChoice, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        match item {
            FieldChoice::Current => {}
            FieldChoice::Delay(d) => self.draft.delay = d,
            FieldChoice::Saved(id) => {
                let Some(saved) = self.presets.entries.iter().find(|p| p.id == id) else {
                    self.error = true;
                    cx.notify();
                    return;
                };
                let mut data = saved.parameters;
                if !self.new_capture {
                    data.delay_ms = 0;
                }
                self.draft = Draft::new(data, None);
                self.delays.update(cx, |s, cx| {
                    s.set_selected_value(&FieldChoice::Delay(data.delay_ms), w, cx)
                });
                for i in 0..4 {
                    self.sync_field(i, w, cx);
                }
            }
            FieldChoice::Builtin(width, height) | FieldChoice::Latest(width, height) => {
                self.draft.fields[0] = width.to_string();
                self.draft.fields[1] = height.to_string();
                self.draft.fixed_size = true;
                self.draft.ratio = Some(AspectRatio::new(width.into(), height.into()));
                self.sync_field(0, w, cx);
                self.sync_field(1, w, cx);
            }
        }
        self.error = false;
        cx.notify();
    }
    fn sync_field(&self, i: usize, w: &mut Window, cx: &mut App) {
        self.fields[i].update(cx, |f, cx| {
            if f.value().as_ref() != self.draft.fields[i] {
                f.set_value(self.draft.fields[i].clone(), w, cx);
            }
        });
    }
    fn composing(&self, cx: &App) -> bool {
        self.fields.iter().any(|f| f.read(cx).is_composing())
    }
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.busy && !self.composing(cx) {
            cx.emit(FormEvent::Cancel);
        }
    }
    fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.busy
            && !self.composing(cx)
            && let Some(data) = self.draft.submit()
        {
            self.busy = true;
            cx.emit(FormEvent::Apply(data));
            cx.notify();
        }
    }
    fn manage(&mut self, add: bool, cx: &mut Context<Self>) {
        if self.busy || self.composing(cx) {
            return;
        }
        let request = if add {
            let Some(value) = self.draft.submit() else {
                return;
            };
            if !value.data.fixed_size && !value.data.fixed_position {
                return;
            }
            Some(value.data)
        } else {
            None
        };
        self.busy = true;
        cx.emit(FormEvent::Manage(request));
        cx.notify();
    }
    pub fn resume(
        &mut self,
        list: Option<CustomPresets>,
        failure: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.error = failure;
        self.busy = false;
        if let Some(list) = list {
            let lang = cx.global::<Appearance>().language();
            self.presets = list;
            self.choices.update(cx, |s, cx| {
                s.set_items(options(&self.presets, self.last, lang), w, cx);
                s.set_selected_value(&FieldChoice::Current, w, cx);
            });
        }
        self.focus_first(w, cx);
        cx.notify();
    }

    /// Keep active numeric edits and composition intact when another window
    /// publishes changes. A renamed choice still denotes the same draft.
    pub fn refresh_presets(&mut self, next: CustomPresets, w: &mut Window, cx: &mut Context<Self>) {
        if self.presets == next || !next.valid() {
            return;
        }
        let selected = self.choices.read(cx).selected_value().copied();
        let selection = match selected {
            Some(FieldChoice::Saved(id)) => {
                let data = |list: &CustomPresets| {
                    list.entries
                        .iter()
                        .find(|row| row.id == id)
                        .map(|row| row.parameters)
                };
                if data(&next).is_some_and(|params| Some(params) == data(&self.presets)) {
                    FieldChoice::Saved(id)
                } else {
                    FieldChoice::Current
                }
            }
            other => other.unwrap_or(FieldChoice::Current),
        };
        let lang = cx.global::<Appearance>().language();
        self.presets = next;
        self.choices.update(cx, |s, cx| {
            s.set_items(options(&self.presets, self.last, lang), w, cx);
            s.set_selected_value(&selection, w, cx);
        });
        cx.notify();
    }
}

#[cfg(test)]
mod preset_tests {
    use super::{Appearance, CustomPreferences, CustomPresets, FieldChoice, Parameters};
    use gpui_kit::{
        AppContext, Focusable, TestAppContext, base::Root, px, size, test::TestWindowExt,
    };
    use lexift_capture::presets::CustomEdit;

    #[gpui_kit::test]
    fn sibling_changes_keep_focus_fields_and_capture_specific_delay(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            Appearance::default().install(cx);
        });
        for fresh in [false, true] {
            let mut initial = CustomPresets::default();
            initial
                .apply(&CustomEdit::Save {
                    id: None,
                    title: "Example".into(),
                    description: String::new(),
                    parameters: CustomPreferences {
                        size: (320, 240),
                        fixed_size: true,
                        delay_ms: 3000,
                        ..Default::default()
                    },
                })
                .unwrap();
            let mut view = None;
            let handle = cx.open_window(size(px(600.), px(510.)), |w, cx| {
                let page = cx.new(|cx| {
                    Parameters::new(
                        CustomPreferences::default(),
                        None,
                        fresh,
                        initial.clone(),
                        None,
                        w,
                        cx,
                    )
                });
                view = Some(page.clone());
                w.activate_window();
                Root::new(page, w, cx)
            });
            cx.run_until_parked();
            let view = view.unwrap();
            cx.update_window(handle.into(), |_, w, cx| {
                w.render_frame(cx);
                view.update(cx, |v, cx| {
                    let chosen = FieldChoice::Saved(1);
                    v.choices
                        .update(cx, |picker, cx| picker.set_selected_value(&chosen, w, cx));
                    v.choose(chosen, w, cx);
                    v.fields[1].update(cx, |f, cx| f.focus(w, cx));
                    let draft = v.draft.submit().unwrap();
                    assert_eq!(draft.data.size, (320, 240));
                    assert_eq!(draft.data.delay_ms, if fresh { 3000 } else { 0 });
                    initial.entries[0].title = "Renamed".into();
                    v.refresh_presets(initial.clone(), w, cx);
                    assert!(v.choices.read(cx).selected_value() == Some(&chosen));
                    initial.entries[0].parameters.size = (400, 300);
                    v.refresh_presets(initial.clone(), w, cx);
                    assert!(v.choices.read(cx).selected_value() == Some(&FieldChoice::Current));
                    assert_eq!(v.draft.submit(), Some(draft));
                    initial.apply(&CustomEdit::Delete(1)).unwrap();
                    v.refresh_presets(initial, w, cx);
                    v.choose(chosen, w, cx);
                    assert!(v.error);
                    assert_eq!(v.draft.submit(), Some(draft));
                    assert!(v.fields[1].focus_handle(cx).is_focused(w));
                });
                w.remove_window();
            })
            .unwrap();
            cx.run_until_parked();
        }
    }
}
