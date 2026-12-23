use super::*;
use controls::button;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Load,
    Save,
    Key,
    Check,
    Sync,
    Single,
    Batch,
}

impl Kind {
    fn label(self) -> Label {
        match self {
            Self::Load => Label::Loading,
            Self::Save => Label::Saving,
            Self::Key => Label::KeyBusy,
            Self::Check => Label::Checking,
            Self::Sync => Label::Syncing,
            Self::Single | Self::Batch => Label::Testing,
        }
    }
    fn probe(self) -> bool {
        matches!(self, Self::Check | Self::Sync | Self::Single | Self::Batch)
    }
}

pub(super) struct Job {
    pub kind: Kind,
    pub cancel: Cancel,
    _task: Task<()>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub(super) enum Notice {
    Failure(Error),
    Info(Label),
    Connected(Duration),
    CopyFailed,
}

#[derive(Clone, Copy)]
enum Saved {
    Credentials,
    Connection,
    Selection,
    Options,
    Prompt,
    Catalog,
    Other,
}

impl ServiceSettings {
    /// Exactly one durable command or cancellable read per settings view.
    /// The worker never receives a UI handle, and closing the view drops the
    /// task and signals the request token without waiting on a network thread.
    pub(super) fn run<T: Send + 'static>(
        &mut self,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(Cancel) -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, Result<T>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.pending.is_some() {
            return;
        }
        self.notice = None;
        self.epoch = self.epoch.wrapping_add(1);
        let epoch = self.epoch;
        let cancel = Cancel::new();
        let token = cancel.clone();
        let task = cx.spawn_in(window, async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    if token.is_cancelled() {
                        Err(Error::Cancelled)
                    } else {
                        work(token)
                    }
                })
                .await;
            let _ = cx.update(|window, cx| {
                let _ = owner.update(cx, |this, cx| {
                    if this.epoch != epoch {
                        return;
                    }
                    let Some(job) = this.pending.take() else {
                        return;
                    };
                    if job.kind == Kind::Batch && this.catalog.skipping {
                        this.complete_skip(window, cx);
                    } else if !job.cancel.is_cancelled() {
                        done(this, result, window, cx);
                    }
                    cx.notify();
                });
            });
        });
        self.pending = Some(Job {
            kind,
            cancel,
            _task: task,
        });
        cx.notify();
    }

    pub(super) fn stop_probes(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = &self.pending
            && job.kind.probe()
        {
            job.cancel.cancel();
            self.catalog.stop();
            cx.notify();
        }
    }

    pub(super) fn fail(&mut self, error: Error, cx: &mut Context<Self>) {
        self.notice = Some(Notice::Failure(error));
        self.scroll.reset();
        cx.notify();
    }

    pub(super) fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.services.as_ref().map(|s| s.store.clone()) else {
            self.notice = Some(Notice::Info(Label::Unsupported));
            return;
        };
        self.run(
            Kind::Load,
            window,
            cx,
            move |_| store.load(),
            |this, result, window, cx| match result {
                Ok(snapshot) => {
                    TranslationServices::publish(&snapshot, cx);
                    this.saved = Some(Arc::new(snapshot));
                    this.sync_pickers(window, cx);
                }
                Err(err) => this.fail(err, cx),
            },
        );
    }

    pub(super) fn save(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        if self.exit_locked || self.pending.is_some() {
            return;
        }
        let (Some(saved), Some(services)) = (self.saved.clone(), self.services.clone()) else {
            return;
        };
        let serial = self.epoch.wrapping_add(1);
        self.save_state = SaveState::Writing(serial);
        let action = match &change {
            Change::Connection(_) => Saved::Connection,
            Change::SetKey(..) | Change::DeleteKey(..) => Saved::Credentials,
            Change::Select(..) => Saved::Selection,
            Change::Prompt(_) => Saved::Prompt,
            Change::Options(..) => Saved::Options,
            Change::Catalog(_) => Saved::Catalog,
            _ => Saved::Other,
        };
        self.run(
            Kind::Save,
            window,
            cx,
            move |_| services.persist(&saved, &change),
            move |this, result, window, cx| {
                let snapshot = match result {
                    Ok(data) => Arc::new(data),
                    Err(err) => {
                        this.save_state = SaveState::Failed(serial, err);
                        this.sync_pickers(window, cx);
                        this.fail(err, cx);
                        cx.emit(this.save_state);
                        return;
                    }
                };
                this.save_state = SaveState::Committed(serial);
                TranslationServices::publish(&snapshot, cx);
                this.saved = Some(snapshot.clone());
                match action {
                    Saved::Credentials => this.hide_key(cx),
                    Saved::Connection => {
                        if let Some(form) = &this.connection {
                            this.connection =
                                Some(Connection::new(snapshot.draft(form.provider), window, cx));
                        }
                        this.catalog.stop();
                    }
                    Saved::Selection => this.navigate(Page::Overview, window, cx),
                    Saved::Prompt => {
                        this.prompt = None;
                        this.navigate(Page::Overview, window, cx);
                    }
                    Saved::Options => {
                        this.options = None;
                        this.navigate(Page::Models, window, cx);
                    }
                    Saved::Catalog => {
                        this.catalog.page = 0;
                        this.catalog.results.clear();
                        this.notice = Some(Notice::Info(Label::Synced));
                    }
                    Saved::Other => {}
                }
                // Select already holds the user's chosen value. Successful
                // saves preserve control identity, keyboard focus and scroll.
                cx.emit(ServiceEvent::Saved(snapshot));
                cx.emit(this.save_state);
            },
        );
    }

    pub(super) fn confirm_discard(
        &mut self,
        reload: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending.is_some() {
            return;
        }
        if reload && !self.has_draft(cx) {
            self.discard(window, cx);
            self.load(window, cx);
            return;
        }
        self.confirm(
            text(cx, Label::DiscardTitle),
            None,
            Label::Discard,
            window,
            cx,
            move |this, window, cx| {
                if reload {
                    this.discard(window, cx);
                    this.load(window, cx);
                } else {
                    this.connection = None;
                    this.navigate(Page::Overview, window, cx);
                }
            },
        );
    }

    pub(super) fn status(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut row = h_flex()
            .gap_2()
            .w_full()
            .min_w_0()
            .text_sm()
            .text_color(cx.theme().muted_foreground);
        if let Some(job) = &self.pending {
            let title = text(cx, job.kind.label());
            row = row
                .child(Spinner::new().color(cx.theme().primary))
                .child(div().flex_1().child(title));
            if job.kind.probe() {
                row = row.child(
                    button("services-stop", text(cx, Label::Stop))
                        .small()
                        .ghost()
                        .disabled(job.cancel.is_cancelled())
                        .on_click(cx.listener(|this, _, _, cx| this.stop_probes(cx))),
                );
            }
            return row
                .id("services-progress")
                .test_support()
                .role(Role::Status)
                .accessibility_id("services-progress")
                .aria_label(title)
                .into_any_element();
        }
        let (message, failed): (SharedString, bool) = match &self.notice {
            Some(Notice::Failure(error)) => (problem(cx, *error).into(), true),
            Some(Notice::CopyFailed) => (text(cx, Label::ClipboardChanged).into(), true),
            Some(Notice::Connected(elapsed)) => {
                let ms = elapsed.as_millis();
                (
                    match language(cx) {
                        Language::English => format!("Connected in {ms} ms"),
                        Language::SimplifiedChinese => format!("连接成功，耗时 {ms} 毫秒"),
                    }
                    .into(),
                    false,
                )
            }
            Some(Notice::Info(label)) => (text(cx, *label).into(), false),
            None => return div().into_any_element(),
        };
        let glyph = if failed {
            IconName::TriangleAlert
        } else {
            IconName::Check
        };
        row = row
            .child(Icon::new(glyph).small())
            .child(div().flex_1().min_w_0().child(message.clone()));
        if failed {
            row = row.text_color(cx.theme().danger);
        }
        if self.services.is_some()
            && (self.saved.is_none()
                || matches!(self.notice, Some(Notice::Failure(Error::Conflict))))
        {
            let action = if self.saved.is_some() {
                Label::Reload
            } else {
                Label::Retry
            };
            row = row.child(button("services-retry", text(cx, action)).small().on_click(
                cx.listener(|this, _, window, cx| this.confirm_discard(true, window, cx)),
            ));
        }
        row.id("services-feedback")
            .test_support()
            .role(Role::Status)
            .accessibility_id("services-feedback")
            .aria_label(message)
            .into_any_element()
    }
}
