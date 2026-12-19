use super::{
    Current, CustomEdit, CustomPresets, L,
    draft::{Draft, duplicate},
};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        scroll::ScrollableElement,
        select::{Select, SelectEvent, SelectItem, SelectState},
        switch::Switch,
        v_flex,
    },
    *,
};
use lexift_capture::{CustomCapture, CustomPreferences};
use lexift_ui::{Appearance, Confirmation, Language};

mod layout;

#[derive(Clone)]
pub enum Event {
    Drag,
    Close,
    Save {
        expected: CustomPresets,
        next: CustomPresets,
    },
}

#[derive(Clone)]
struct Delay(u32, SharedString);
impl SelectItem for Delay {
    type Value = u32;
    fn value(&self) -> &u32 {
        &self.0
    }
    fn title(&self) -> SharedString {
        self.1.clone()
    }
}
fn delays(cx: &App) -> Vec<Delay> {
    let language = cx.global::<Appearance>().language();
    CustomCapture::DELAYS
        .into_iter()
        .map(|delay| {
            Delay(
                delay,
                match delay {
                    0 => L::None.get(cx).into(),
                    500 => language.text("0.5 秒", "0.5 s").into(),
                    _ => format!("{} {}", delay / 1000, language.text("秒", "s")).into(),
                },
            )
        })
        .collect()
}
struct Pending {
    select: Option<u64>,
    next: CustomPresets,
}
#[derive(Clone, Copy)]
enum Navigate {
    Close,
    New,
    Pick(u64),
    Delete(u64),
    Reset,
}

pub struct Manager {
    confirmed: Current,
    draft: Draft,
    initial: Draft,
    pending: Option<Pending>,
    fields: [Entity<InputState>; 6],
    delay: Entity<SelectState<Vec<Delay>>>,
    language: Language,
    error: Option<L>,
    list: ScrollHandle,
    form: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}
impl EventEmitter<Event> for Manager {}
impl Focusable for Manager {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.fields[0].focus_handle(cx)
    }
}
impl Manager {
    #[cfg(test)]
    pub(super) fn list_range(&self) -> Pixels {
        self.list.max_offset().y
    }

    pub fn new(
        adding: Option<CustomPreferences>,
        current: CustomPresets,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let draft = match (adding, current.entries.first()) {
            (None, Some(p)) => Draft::load(p),
            _ => Draft::empty(adding),
        };
        let mut subs = Vec::new();
        let fields = std::array::from_fn(|i| {
            let value = draft.fields[i].clone();
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(value)
                    .validate(move |text, _| {
                        text.len()
                            <= if i == 1 {
                                2048
                            } else if i == 0 {
                                512
                            } else {
                                48
                            }
                    })
            });
            subs.push(
                cx.subscribe_in(&field, window, move |this, field, event, window, cx| {
                    if this.pending.is_some() {
                        return;
                    }
                    match event {
                        InputEvent::Change if !field.read(cx).is_composing() => {
                            let new = field.read(cx).value().to_string();
                            if this.draft.fields[i] == new {
                                return;
                            }
                            if let Some(other) = this.draft.change(i, new) {
                                this.patch(other, window, cx);
                            }
                            this.error = None;
                            cx.notify();
                        }
                        InputEvent::PressEnter { shift: false, .. }
                            if !field.read(cx).is_composing() && !window.has_active_dialog(cx) =>
                        {
                            this.commit(cx)
                        }
                        _ => {}
                    }
                }),
            );
            field
        });
        let delay = cx.new(|cx| {
            let mut select = SelectState::new(delays(cx), None, window, cx);
            select.set_selected_value(&draft.delay, window, cx);
            select
        });
        subs.push(cx.subscribe(&delay, |this, _, event, cx| {
            if let SelectEvent::Confirm(Some(delay)) = event
                && this.pending.is_none()
            {
                this.draft.delay = *delay;
                this.error = None;
                cx.notify();
            }
        }));
        subs.push(
            cx.observe_global_in::<Appearance>(window, |this, window, cx| {
                let lang = cx.global::<Appearance>().language();
                if this.language != lang {
                    this.language = lang;
                    this.delay.update(cx, |state, cx| {
                        state.set_items(delays(cx), window, cx);
                        state.set_selected_value(&this.draft.delay, window, cx);
                    });
                }
                cx.notify();
            }),
        );
        let mut this = Self {
            confirmed: Current(current),
            initial: draft.clone(),
            draft,
            fields,
            delay,
            language: cx.global::<Appearance>().language(),
            error: None,
            pending: None,
            list: ScrollHandle::new(),
            form: ScrollHandle::new(),
            _subscriptions: subs,
        };
        this.focus_name(window, cx);
        this
    }
    fn focus_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fields[0].update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    }
    fn patch(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.fields[index].update(cx, |input, cx| {
            input.set_value(self.draft.fields[index].clone(), window, cx)
        });
    }
    fn show(&mut self, id: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let ix = self
            .confirmed
            .0
            .entries
            .iter()
            .position(|p| Some(p.id) == id);
        if id.is_some() && ix.is_none() {
            self.error = Some(L::Invalid);
            cx.notify();
            return;
        }
        self.draft = if let Some(index) = ix {
            if index + 1 == self.confirmed.0.entries.len() {
                // A new final row has no previous-frame child bounds. Use
                // this frame's scroll extent rather than the old last item.
                self.list.scroll_to_bottom();
            } else {
                self.list.scroll_to_item(index);
            }
            Draft::load(&self.confirmed.0.entries[index])
        } else {
            Draft::empty(None)
        };
        self.initial = self.draft.clone();
        self.error = None;
        for i in 0..self.fields.len() {
            self.patch(i, window, cx)
        }
        self.delay.update(cx, |state, cx| {
            state.set_selected_value(&self.draft.delay, window, cx)
        });
        self.form.set_offset(Default::default());
        self.focus_name(window, cx);
        cx.notify();
    }
    fn commit(&mut self, cx: &mut Context<Self>) {
        if self.pending.is_some()
            || (self.draft.id.is_some() && self.draft == self.initial)
            || self.fields.iter().any(|f| f.read(cx).is_composing())
        {
            return;
        }
        match self.draft.edit(&self.confirmed.0) {
            Ok(change) => self.save(change, cx),
            Err(why) => {
                self.error = Some(why);
                cx.notify()
            }
        }
    }
    fn save(&mut self, change: CustomEdit, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        let Some(next) = self.confirmed.changed(&change) else {
            self.error = Some(if self.confirmed.0.entries.len() >= CustomPresets::LIMIT {
                L::Full
            } else {
                L::Invalid
            });
            cx.notify();
            return;
        };
        let select = match change {
            CustomEdit::Save { id: Some(id), .. } => Some(id),
            CustomEdit::Duplicate { .. } | CustomEdit::Save { id: None, .. } => Some(next.last_id),
            _ => next.entries.first().map(|v| v.id),
        };
        self.pending = Some(Pending {
            select,
            next: next.clone(),
        });
        self.error = None;
        cx.emit(Event::Save {
            expected: self.confirmed.0.clone(),
            next,
        });
        cx.notify();
    }
    /// Only the owning window and an exact pending candidate can adopt a reply.
    pub fn finish(
        &mut self,
        reply: &CustomPresets,
        ok: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending.as_ref().is_none_or(|p| p.next != *reply) {
            return;
        }
        let Some(p) = self.pending.take() else { return };
        if ok {
            self.confirmed = Current(p.next);
            self.show(p.select, window, cx);
        } else {
            self.error = Some(L::Failed);
            cx.notify()
        }
    }
    fn copy(&mut self, cx: &mut Context<Self>) {
        if self.initial != self.draft {
            return;
        }
        if let Some(row) = self
            .confirmed
            .0
            .entries
            .iter()
            .find(|p| Some(p.id) == self.draft.id)
            && let Some(change) = duplicate(row, &self.confirmed.0, cx)
        {
            self.save(change, cx)
        }
    }
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            window.close_dialog(cx);
            return;
        }
        self.navigate(Navigate::Close, window, cx)
    }
    fn navigate(&mut self, to: Navigate, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() || window.has_active_dialog(cx) {
            return;
        }
        if matches!(to,Navigate::Pick(id) if Some(id)==self.draft.id) {
            return;
        }
        let (title, description, accept) = match to {
            Navigate::Delete(_) => (L::DeleteTitle, None, L::Remove),
            Navigate::Reset => (L::ResetTitle, Some(L::ResetBody), L::Reset),
            _ if self.initial != self.draft => (L::DiscardTitle, None, L::Discard),
            _ => return self.navigate_confirmed(to, window, cx),
        };
        let view = cx.weak_entity();
        Confirmation::open(
            window,
            cx,
            move |cx| Confirmation {
                title: title.get(cx).into(),
                description: description.map(|v| v.get(cx).into()),
                cancel: L::Cancel.get(cx).into(),
                accept: accept.get(cx).into(),
                cancel_id: "preset-reject",
                accept_id: "preset-accept",
                destructive: true,
            },
            move |window, cx| {
                let _ = view.update(cx, |page, cx| page.navigate_confirmed(to, window, cx));
            },
        );
    }
    fn navigate_confirmed(&mut self, to: Navigate, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        match to {
            Navigate::New => self.show(None, window, cx),
            Navigate::Pick(id) => self.show(Some(id), window, cx),
            Navigate::Delete(id) if self.draft.id == Some(id) => {
                self.save(CustomEdit::Delete(id), cx)
            }
            Navigate::Reset => self.save(CustomEdit::RestoreDefaults, cx),
            Navigate::Close => cx.emit(Event::Close),
            _ => {}
        }
    }
}
