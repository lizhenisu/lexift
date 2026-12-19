//! Single-instance geometry sheet and passive, cancellable delayed capture.
use super::*;
use lexift_capture::{AspectRatio, CustomPreferences};
use lexift_capture_settings::presets::Current;
use lexift_storage::PreferenceFile;
use lexift_studio_ui::{
    countdown::{Countdown, Stop},
    parameters::{FormEvent, Parameters},
};

pub(super) struct Sheet {
    pub serial: u64,
    window: Handle,
    binding: Option<u64>,
    previous: Option<Foreground>,
    original: CustomPreferences,
    managing: Option<Task<()>>,
}
pub(super) struct Timer {
    serial: u64,
    window: Handle,
    applied: CustomPreferences,
    _task: Task<()>,
}

pub(super) fn retire(handle: Handle, previous: Option<Foreground>, cx: &mut AsyncApp) {
    let _ = handle.update(cx, |_, w, _| {
        if let Some(previous) = previous
            && let Ok(n) = NativeWindow::from_window(w)
        {
            let _ = previous.restore_if_owned(&n);
        }
        w.remove_window();
    });
}
pub(super) fn enqueue(tx: &Dispatch, input: Input) {
    let slot = match input {
        Input::Parameters(..) => Transition::Parameters,
        Input::SheetFocus(_) => Transition::SheetFocus,
        Input::Delay(..) => Transition::Delay,
        Input::Offer(..) => Transition::Offer,
        Input::Region(..) => Transition::Regions,
        _ => return,
    };
    tx.post(slot, ActionRequest::Studio(input));
}
impl Sheet {
    fn resume(&mut self, failed: bool, cx: &mut AsyncApp) {
        self.managing = None;
        let _ = self.window.update(cx, |r, w, cx| {
            if let Ok(view) = r.view().clone().downcast::<Parameters>() {
                let current = Current::read(cx);
                view.update(cx, |v, cx| v.resume(current, failed, w, cx));
                w.refresh();
            }
        });
    }
    fn owns(&self, cx: &mut AsyncApp) -> bool {
        self.window
            .update(cx, |_, w, _| {
                NativeWindow::from_window(w).is_ok_and(|n| n.is_foreground())
            })
            .unwrap_or(false)
    }
    fn close(self, cx: &mut AsyncApp) {
        retire(self.window, self.previous, cx);
    }
}
impl Desktop {
    pub(super) fn close_capture_forms(&mut self, cx: &mut AsyncApp) {
        if let Some(form) = self.studio.sheet.take() {
            form.close(cx)
        }
        if let Some(clock) = self.studio.countdown.take() {
            retire(clock.window, None, cx)
        }
    }
    pub(super) fn retire_lost_forms(&mut self, cx: &mut AsyncApp) {
        if self
            .studio
            .countdown
            .as_ref()
            .is_some_and(|c| cx.update(|cx| c.window.read(cx).is_err()))
        {
            self.studio.countdown = None;
        }
        if self
            .studio
            .sheet
            .as_ref()
            .is_some_and(|s| cx.update(|cx| s.window.read(cx).is_err()))
        {
            self.studio.sheet = None;
            self.dismiss_geometry(cx);
        }
    }
    pub(super) fn dismiss_geometry(&mut self, cx: &mut AsyncApp) {
        if let Some(g) = &self.studio.live {
            if !g.owns_focus(cx) {
                self.end_studio(cx);
                return;
            }
            g.board.update(cx, |b, cx| b.arm(cx));
            let host = cx.update(|cx| g.board.read(cx).host());
            g.activate(host, cx);
        }
    }
    pub(in crate::desktop) async fn custom_capture(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.standalone || self.recording_busy() || self.scrolling.active() {
            return Ok(());
        }
        if let Some(sheet) = self.studio.sheet.take() {
            sheet.close(cx);
            self.dismiss_geometry(cx);
            return Ok(());
        }
        if self.studio.active() {
            self.studio_busy(cx);
            return Ok(());
        }
        self.dismiss_panel(cx);
        if self.panel.is_some() {
            return Ok(());
        }
        self.close_bar(cx);
        let old = Foreground::capture();
        let store = self.profile.preference_store();
        let prefs = cx
            .background_spawn(async move {
                let Some(s) = store else {
                    return Ok(CustomPreferences::default());
                };
                s.preferences::<CustomPreferences>(PreferenceFile::CustomCapture)
            })
            .await;
        if Foreground::capture() != old {
            return Ok(());
        }
        let Some(data) = prefs.ok().filter(|p| p.valid()) else {
            return self.receipt(Msg::SettingsInvalid, cx).await;
        };
        self.present_sheet(None, data, None, cx).await
    }
    pub(super) async fn size_sheet(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let Some(g) = self.studio.live.as_ref() else {
            return Ok(());
        };
        if self.studio.sheet.is_some() || !g.owns_focus(cx) || g.suspended {
            return Ok(());
        }
        let board = g.board.clone();
        let Some((data, ratio)) = cx.update(|cx| board.read(cx).parameters()) else {
            return Ok(());
        };
        board.update(cx, |b, cx| b.pause(cx));
        if let Err(e) = self.present_sheet(Some(g.id), data, ratio, cx).await {
            self.dismiss_geometry(cx);
            return Err(e);
        }
        Ok(())
    }
    async fn present_sheet(
        &mut self,
        binding: Option<u64>,
        data: CustomPreferences,
        ratio: Option<AspectRatio>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let fresh = binding.is_none();
        let serial = self.studio.next();
        let previous = Foreground::capture();
        let monitor = Monitor::at_cursor()?;
        let area = monitor.position(430, if fresh { 396 } else { 344 }, 0.40);
        let (title, choices) = cx.update(|cx| {
            let lang = cx.global::<Appearance>().language();
            let name = if fresh {
                lang.text(
                    "Lexift Next · 自定义截图",
                    "Lexift Next · Custom screenshot",
                )
            } else {
                lang.text("Lexift Next · 调整选区", "Lexift Next · Adjust selection")
            };
            (name, Current::read(cx).unwrap_or_default())
        });
        let last = self.last_capture_size();
        let sender = self.dispatch.clone();
        let handle = surface::prepare(
            cx,
            WindowRole::PinMenu,
            title,
            area,
            WindowOptions {
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            },
            move |w, cx| {
                windows::sync_appearance(w, cx);
                let owner = cx.new(|cx| {
                    let mut form = Parameters::new(data, ratio, fresh, choices, last, w, cx);
                    Current::bind(&mut form, w, cx, Parameters::refresh_presets);
                    form
                });
                let weak = owner.downgrade();
                w.on_window_should_close(cx, move |_, cx| {
                    weak.update(cx, |v, cx| v.cancel(cx)).is_err()
                });
                let tx = sender.clone();
                w.subscribe(&owner, cx, move |_, event: &FormEvent, w, _| {
                    if *event == FormEvent::Drag {
                        let _ = NativeWindow::from_window(w).and_then(|n| n.begin_recording_drag());
                        return;
                    }
                    enqueue(&tx, Input::Parameters(serial, *event));
                })
                .detach();
                if !fresh {
                    owner.update(cx, |_, cx| {
                        cx.observe_window_activation(w, move |_, w, _| {
                            if !w.is_window_active() {
                                enqueue(&sender, Input::SheetFocus(serial));
                            }
                        })
                        .detach();
                    });
                }
                owner
            },
        )
        .await?;
        let shown = handle.update(cx, |root, w, cx| -> anyhow::Result<()> {
            anyhow::ensure!(previous == Foreground::capture(), "stale form");
            let native = NativeWindow::from_window(w)?;
            native.show()?;
            let view = root
                .view()
                .clone()
                .downcast::<Parameters>()
                .map_err(|_| anyhow::anyhow!("invalid form"))?;
            view.update(cx, |v, cx| v.focus_first(w, cx));
            w.refresh();
            Ok(())
        });
        if !matches!(shown, Ok(Ok(()))) {
            retire(handle, None, cx);
            anyhow::bail!("unable to display capture settings");
        }
        self.studio.sheet = Some(Sheet {
            serial,
            window: handle,
            binding,
            previous,
            original: data,
            managing: None,
        });
        Ok(())
    }

    pub(super) fn sheet_blur(&mut self, id: u64, cx: &mut AsyncApp) {
        if self.studio.sheet.as_ref().is_some_and(|s| {
            s.serial == id && s.binding.is_some() && s.managing.is_none() && !s.owns(cx)
        }) {
            if let Some(sheet) = self.studio.sheet.take() {
                sheet.close(cx)
            }
            self.dismiss_geometry(cx);
        }
    }
    pub(super) fn sheet_managed(&mut self, id: u64, cx: &mut AsyncApp) {
        if let Some(s) = self.studio.sheet.as_mut().filter(|s| s.serial == id) {
            s.resume(false, cx);
        }
    }
    pub(super) async fn sheet_action(
        &mut self,
        id: u64,
        event: FormEvent,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self
            .studio
            .sheet
            .as_ref()
            .is_none_or(|s| s.serial != id || s.managing.is_some())
        {
            return Ok(());
        }
        let Some(mut sheet) = self.studio.sheet.take() else {
            return Ok(());
        };
        match event {
            FormEvent::Drag => {
                self.studio.sheet = Some(sheet);
            }
            FormEvent::Cancel => {
                sheet.close(cx);
                self.dismiss_geometry(cx);
            }
            FormEvent::Manage(adding) => {
                let Some(current) = cx.update(|cx| Current::read(cx)) else {
                    sheet.resume(true, cx);
                    self.studio.sheet = Some(sheet);
                    return Ok(());
                };
                let tx = self.dispatch.clone();
                let store = self.profile.preference_store();
                sheet.managing = Some(cx.spawn(async move |cx| {
                    pictures::save::manage(adding, current, store, cx).await;
                    let _ = tx.send(ActionRequest::Studio(Input::Managed(id))).await;
                }));
                self.studio.sheet = Some(sheet);
            }
            FormEvent::Apply(applied) => {
                if !sheet.owns(cx) || !applied.data.valid() {
                    sheet.close(cx);
                    self.dismiss_geometry(cx);
                    return Ok(());
                }
                if let Some(binding) = sheet.binding {
                    let Some(g) = self.studio.live.as_ref().filter(|g| g.id == binding) else {
                        retire(sheet.window, None, cx);
                        return Ok(());
                    };
                    if !g.board.update(cx, |b, cx| b.apply_geometry(applied, cx)) {
                        sheet.resume(true, cx);
                        self.studio.sheet = Some(sheet);
                        return Ok(());
                    }
                    sheet.close(cx);
                    self.dismiss_geometry(cx);
                    return Ok(());
                }
                let next = applied.data;
                let last = sheet.original;
                let store = self.profile.preference_store();
                let saved = cx
                    .background_spawn(async move {
                        store.is_none_or(|mut db| {
                            db.replace_preferences(PreferenceFile::CustomCapture, &last, &next)
                                .is_ok()
                        })
                    })
                    .await;
                if !saved {
                    sheet.resume(true, cx);
                    self.studio.sheet = Some(sheet);
                    return Ok(());
                }
                if !sheet.owns(cx) {
                    sheet.close(cx);
                    return Ok(());
                }
                sheet.close(cx);
                self.schedule_capture(next, cx).await?;
            }
        }
        Ok(())
    }
    pub(in crate::desktop) async fn schedule_capture(
        &mut self,
        data: CustomPreferences,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.studio.active() || self.recording_busy() || self.scrolling.active() {
            self.studio_busy(cx);
            return Ok(());
        }
        if data.delay_ms == 0 {
            return self
                .freeze_capture(Invocation::capture(), Some(data), cx)
                .await;
        }
        self.pause_annotation(cx)?;
        let serial = self.studio.next();
        let monitor = Monitor::at_cursor()?;
        let bounds = monitor.position(146, 46, 0.058);
        let tx = self.dispatch.clone();
        let window = surface::open(
            cx,
            WindowRole::SelectionToolbar,
            "Lexift Next",
            bounds,
            WindowOptions {
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            },
            move |w, cx| {
                windows::sync_appearance(w, cx);
                let clock = cx.new(|_| Countdown::new(data.delay_ms));
                w.subscribe(&clock, cx, move |_, _: &Stop, _, _| {
                    enqueue(&tx, Input::Delay(serial, false))
                })
                .detach();
                clock
            },
        )
        .await?;
        let dispatch = self.dispatch.clone();
        let task = cx.spawn(async move |cx| {
            let end = std::time::Instant::now() + Duration::from_millis(data.delay_ms.into());
            loop {
                let rest = end.saturating_duration_since(std::time::Instant::now());
                if rest.is_zero() {
                    break;
                }
                let ticks = rest.as_millis().div_ceil(100) as u32;
                if window
                    .update(cx, |root, _, cx| {
                        if let Ok(c) = root.view().clone().downcast::<Countdown>() {
                            c.update(cx, |v, cx| v.tick(ticks, cx));
                        }
                    })
                    .is_err()
                {
                    return;
                }
                let step = if ticks > 10 { (ticks - 1) % 10 + 1 } else { 1 };
                cx.background_executor()
                    .timer(rest.min(Duration::from_millis(u64::from(step) * 100)))
                    .await;
            }
            let _ = dispatch
                .send(ActionRequest::Studio(Input::Delay(serial, true)))
                .await;
        });
        self.studio.countdown = Some(Timer {
            serial,
            window,
            applied: data,
            _task: task,
        });
        Ok(())
    }
    pub(super) async fn timer_done(
        &mut self,
        id: u64,
        trigger: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self
            .studio
            .countdown
            .as_ref()
            .is_none_or(|c| c.serial != id)
        {
            return Ok(());
        }
        let Some(clock) = self.studio.countdown.take() else {
            return Ok(());
        };
        if cx.update(|cx| clock.window.read(cx).is_err()) {
            return Ok(());
        }
        retire(clock.window, None, cx);
        if trigger {
            self.freeze_capture(Invocation::capture(), Some(clock.applied), cx)
                .await?
        }
        Ok(())
    }
}
