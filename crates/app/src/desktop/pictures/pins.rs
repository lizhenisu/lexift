use super::*;
use display::{Opening, editor_bounds, native, screen};
use lexift_picture::Transition;

fn capture_target<T>(
    owner: T,
    suspended: bool,
    hidden: bool,
    passthrough: bool,
) -> Option<(T, bool)> {
    (suspended && !hidden).then_some((owner, passthrough))
}

pub(super) fn apply(
    entry: Entry,
    state: PinState,
    editing: bool,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    let Some(owner) = view(entry.handle, cx) else {
        return Err(Error::Stale.into());
    };
    entry.handle.update(cx, |_, window, cx| {
        let bounds = if editing {
            editor_bounds(state.placement.source_size(), state.placement.screen())
        } else {
            native(state.placement.bounds())
        };
        let native = NativeWindow::from_window(window)?;
        lexift_platform::pictures::apply(
            &native,
            bounds,
            state.topmost,
            state.policy.passthrough,
            editing,
            state.visible(),
            state.shadow,
        )?;
        window.bounds_changed(cx);
        owner.update(cx, |editor, cx| {
            editor.set_pin_state(state, cx);
            editor.set_editing(editing, window, cx);
        });
        window.refresh();
        Ok::<_, std::io::Error>(())
    })??;
    Ok(())
}

impl Desktop {
    /// Keep visible, pinned results reachable when a focus handoff raises
    /// the original application. Never promote a normal or hidden pin.
    pub(in crate::desktop) fn restore_pin_order(&self, source: Foreground, cx: &mut AsyncApp) {
        let (handles, owners): (Vec<_>, Vec<_>) = self
            .pictures
            .entries
            .values()
            .filter_map(|entry| {
                let pin = entry.pin?;
                let state = self.pictures.pins.get(pin)?.state();
                (state.topmost && state.visible() && self.pictures.pins.editing() != Some(pin))
                    .then_some(entry.handle)
            })
            .chain(self.pictures.text.values().filter_map(|entry| {
                (entry.topmost && !entry.hidden && !entry.suspended).then_some(entry.handle)
            }))
            .filter_map(|handle| {
                let owner = handle
                    .update(cx, |_, w, _| {
                        Foreground::of_window(&NativeWindow::from_window(w).ok()?)
                    })
                    .ok()??;
                Some((handle, owner))
            })
            .unzip();
        for i in source.covered_pins(&owners) {
            if Foreground::capture() != Some(source) {
                break;
            }
            let _ = handles[i].update(cx, |_, window, _| -> std::io::Result<()> {
                let native = NativeWindow::from_window(window)?;
                if Foreground::of_window(&native) == Some(owners[i]) {
                    native.set_topmost(true)?;
                }
                Ok(())
            });
        }
    }

    // Keep the captured visibility and the user's visibility independent.
    // No GPUI state or pin command is enabled during this transient reveal.
    fn refresh_pin_targets(&self) -> impl Iterator<Item = (Handle, bool)> + '_ {
        self.pictures
            .entries
            .values()
            .filter_map(|entry| {
                let state = self.pictures.pins.get(entry.pin?)?.state();
                capture_target(
                    entry.handle,
                    state.capture_hidden,
                    state.hidden,
                    state.policy.passthrough,
                )
            })
            .chain(self.pictures.text.values().filter_map(|entry| {
                capture_target(entry.handle, entry.suspended, entry.hidden, false)
            }))
    }
    pub(in crate::desktop) fn recording_pin_targets(&self) -> anyhow::Result<Vec<(Handle, bool)>> {
        let pictures = &self.pictures;
        // Validate every model owner before exposing the first HWND. Never
        // reopen a closed result or consult a history entry for this scene.
        if pictures.pins.editing().is_some()
            || pictures
                .pins
                .iter()
                .any(|(id, pin)| !pin.state().capture_hidden || pictures.owner(id).is_none())
            || pictures.text.values().any(|entry| !entry.suspended)
            || pictures
                .entries
                .values()
                .filter(|entry| entry.pin.is_some())
                .count()
                != pictures.pins.len()
        {
            return Err(Error::Busy.into());
        }
        Ok(self.refresh_pin_targets().collect())
    }

    pub(in crate::desktop) fn expose_pins_for_refresh(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let result = self.refresh_pin_targets().try_for_each(|(handle, _)| {
            handle.update(cx, |_, w, _| {
                let native = NativeWindow::from_window(w)?;
                native.set_passthrough(true)?;
                // Preserve each band and the overlay's Z order. Even a text pin
                // cannot receive a click or activate as this method shows it.
                native.reveal_passive()
            })??;
            Ok::<_, anyhow::Error>(())
        });
        if result.is_err() {
            self.retire_pins_after_refresh(cx)?;
        }
        result
    }

    pub(in crate::desktop) fn retire_pins_after_refresh(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let mut failure = None;
        for (handle, passthrough) in self.refresh_pin_targets() {
            let result = handle.update(cx, |_, w, _| {
                let native = NativeWindow::from_window(w)?;
                // Only restore interaction after hiding. If a native call
                // fails, keep retiring the rest of this capture's windows.
                native.hide_auxiliary()?;
                native.set_passthrough(passthrough)
            });
            if let Err(error) = result.and_then(|r| r.map_err(Into::into)) {
                failure = Some(error);
            }
        }
        failure.map_or(Ok(()), Err)
    }

    /// Restoring a topmost capture source can move it above its result.
    /// Reassert only the newest pin's existing band, never user focus.
    pub(in crate::desktop) fn raise_exported_pin(&self, origin: images::Origin, cx: &mut AsyncApp) {
        let Some(entry) = self
            .pictures
            .entries
            .values()
            .rev()
            .find(|e| e.source.origin == origin && e.pin.is_some())
        else {
            return;
        };
        if let Some(pin) = entry.pin.and_then(|id| self.pictures.pins.get(id))
            && pin.state().topmost
            && pin.state().visible()
        {
            let _ = entry.handle.update(cx, |_, w, _| {
                NativeWindow::from_window(w)?.set_topmost(true)
            });
        }
    }
    pub(super) fn transitions(
        &mut self,
        changes: Vec<Transition>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.apply_transitions(changes, cx, apply)
    }
    fn apply_transitions(
        &mut self,
        changes: Vec<Transition>,
        cx: &mut AsyncApp,
        mut apply_window: impl FnMut(Entry, PinState, bool, &mut AsyncApp) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let mut error = None;
        for transition in changes {
            let id = transition.id();
            let editing = self.pictures.pins.editing() == Some(id);
            let result = self
                .pictures
                .owner(id)
                .ok_or_else(|| Error::Stale.into())
                .and_then(|entry| apply_window(entry, transition.after(), editing, cx));
            self.pictures.pins.ack(&transition, result.is_ok());
            if let Err(e) = result {
                error = Some(e)
            }
        }
        error.map_or(Ok(()), Err)
    }
    pub(super) fn pin_action(
        &mut self,
        id: u64,
        action: PinAction,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(pin) = self.pictures.entries.get(&id).and_then(|entry| entry.pin) else {
            return Ok(());
        };
        let action = match action {
            PinAction::Move { dx, dy, .. } => PinAction::Move {
                dx,
                dy,
                screen: screen(Monitor::at_cursor()?),
            },
            action => action,
        };
        if let Some(change) = self.pictures.pins.request(pin, action)? {
            self.transitions(vec![change], cx)?;
        }
        Ok(())
    }
    pub(super) fn sync_pin(&mut self, id: u64, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let Some(entry) = self.pictures.entries.get(&id).copied() else {
            return Ok(());
        };
        let Some(pin) = entry.pin else { return Ok(()) };
        let Some(owner) = view(entry.handle, cx) else {
            return Ok(());
        };
        let latest = cx.update(|cx| owner.read(cx).snapshot());
        let baseline = self
            .pictures
            .pins
            .get(pin)
            .ok_or(Error::Stale)?
            .document()
            .snapshot();
        if let Err(error) = self
            .pictures
            .pins
            .adopt(pin, &baseline, latest.session().clone())
        {
            owner.update(cx, |view, cx| view.rollback_pin(&baseline, error, cx));
            return Ok(());
        }
        let state = self.pictures.pins.get(pin).ok_or(Error::Stale)?.state();
        if self.pictures.pins.editing() != Some(pin) && !self.borrowed_pin(entry.handle) {
            apply(entry, state, false, cx)?;
        }
        Ok(())
    }
    pub(super) fn edit_pin(
        &mut self,
        id: u64,
        active: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(entry) = self.pictures.entries.get(&id).copied() else {
            return Ok(());
        };
        let Some(pin) = entry.pin else { return Ok(()) };
        if !active {
            // EndEdit crossed the dispatcher while a new field was opening.
            // Keep the native editing role and focus until that field resolves.
            let owner = view(entry.handle, cx).ok_or(Error::Stale)?;
            if cx.update(|cx| owner.read(cx).editing_text()) {
                return Ok(());
            }
        }
        if active == (self.pictures.pins.editing() == Some(pin)) {
            return Ok(());
        }
        let state = self.pictures.pins.get(pin).ok_or(Error::Stale)?.state();
        if active {
            self.pictures.pins.begin_edit(pin)?;
        }
        let mut previous = None;
        let applied = (|| {
            if active {
                previous = self.pause_for_picture(cx)?;
            }
            apply(entry, state, active, cx)
        })();
        if active != applied.is_ok() {
            self.pictures.pins.end_edit(pin);
        }
        if applied.is_ok() {
            if let Some(current) = self.pictures.entries.get_mut(&id) {
                current.previous = previous;
            }
            if !active {
                entry.return_focus(state.topmost && state.visible(), cx);
            }
        }
        self.history_images_changed(cx);
        applied
    }
    // Pin transitions are tracked by the model, but pointer capture, rendering,
    // OCR and publication are owned by the window. Check the entire group
    // before starting the first native transition or touching text windows.
    fn ensure_pin_visibility_change(&self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        for entry in self
            .pictures
            .entries
            .values()
            .filter(|entry| entry.pin.is_some())
        {
            let owner = view(entry.handle, cx).ok_or(Error::Stale)?;
            if !cx.update(|cx| owner.read(cx).can_change_pin_visibility()) {
                return Err(Error::Busy.into());
            }
        }
        Ok(())
    }
    pub(in crate::desktop) async fn toggle_pins(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.ensure_pin_visibility_change(cx)?;
        self.dismiss_picture_menu(true, cx);
        let hidden = self
            .pictures
            .pins
            .iter()
            .any(|(_, pin)| !pin.state().hidden)
            || self.pictures.text.values().any(|p| !p.hidden);
        let changes = self.pictures.pins.visibility(hidden, false)?;
        let pictures = self.transitions(changes, cx);
        let texts = self.text_visibility(hidden, false, cx);
        self.refresh_manager(cx);
        pictures.and(texts)
    }
    pub(in crate::desktop) async fn recover_pins(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        #[cfg(feature = "native-tests")]
        let mut fail_first =
            inject_fault(save::destination::Scope::new(&self.profile), "recover", cx).await;
        let changes = self.pictures.pins.recover_input(None);
        #[cfg(not(feature = "native-tests"))]
        let result = self.transitions(changes, cx);
        #[cfg(feature = "native-tests")]
        let result = self.apply_transitions(changes, cx, |entry, state, editing, cx| {
            if std::mem::take(&mut fail_first) {
                anyhow::bail!("controlled pin input recovery failure");
            }
            apply(entry, state, editing, cx)
        });
        self.refresh_manager(cx);
        result
    }
    pub(in crate::desktop) fn hide_pins_for_capture(
        &mut self,
        hidden: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if hidden {
            self.ensure_pin_visibility_change(cx)?;
        }
        self.dismiss_picture_menu(true, cx);
        if hidden {
            self.hide_manager(cx);
        }
        let changes = self.pictures.pins.visibility(hidden, true)?;
        let all = self
            .transitions(changes, cx)
            .and(self.text_visibility(hidden, true, cx));
        if let Err(error) = all {
            if hidden && let Ok(restore) = self.pictures.pins.visibility(false, true) {
                let _ = self.transitions(restore, cx);
                let _ = self.text_visibility(false, true, cx);
            }
            return Err(error);
        }
        Ok(())
    }
    pub(in crate::desktop) async fn restore_pin(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(source) = self.pictures.last else {
            return Ok(());
        };
        let candidate = self.pictures.pins.prepare_restore_across(
            Monitor::all()?.into_iter().map(screen),
            screen(Monitor::at_cursor()?),
        )?;
        let monitor = candidate.state().placement.screen();
        let pin = candidate.id();
        let opening = Opening {
            document: candidate.document().clone(),
            pin: Some((pin, candidate.state())),
            source,
            monitor,
            hidden: candidate.state().marks_hidden,
            clipboard_pin: false,
            transfer: None,
        };
        let id = self.display_picture(opening, cx).await?;
        if let Err(error) = self.pictures.pins.commit_restore(candidate) {
            self.remove_picture(id, cx);
            return Err(error.into());
        }
        self.pictures.last = None;
        self.refresh_manager(cx);
        Ok(())
    }
    pub(super) async fn picture_menu(
        &mut self,
        id: u64,
        anchor: lexift_capture::Point,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(entry) = self.pictures.entries.get(&id).copied() else {
            return Ok(());
        };
        let Some(owner) = view(entry.handle, cx) else {
            return Ok(());
        };
        self.dismiss_picture_menu(true, cx);
        let foreground = Foreground::capture();
        let area = screen(Monitor::at_point(anchor.x, anchor.y)?);
        let height = cx.update(|cx| ui::PinMenu::preferred_height(owner.read(cx), cx));
        let bounds = native(ui::menu_placement(
            anchor,
            area.area,
            area.scale as f32,
            height,
        ));
        let serial = self.pictures.next()?;
        let dispatch = self.dispatch.clone();
        let (reservation, reserve) = self.pictures.reading.menu_choice(id, serial);
        let title = surface::Title::new("Lexift Next · 贴图菜单", "Lexift Next · Pin menu");
        let handle = surface::open(
            cx,
            WindowRole::PinMenu,
            title,
            bounds,
            WindowOptions::default(),
            move |window, cx| {
                windows::sync_appearance(window, cx);
                let menu = cx.new(|cx| ui::PinMenu::new(owner, window, cx));
                menu.focus_handle(cx).focus(window, cx);
                window
                    .subscribe(&menu, cx, move |_, event: &PinMenuEvent, w, cx| {
                        if let PinMenuEvent::Size(height) = event {
                            let bounds = native(ui::menu_placement(
                                anchor,
                                area.area,
                                area.scale as f32,
                                *height,
                            ));
                            if NativeWindow::from_window(w)
                                .and_then(|n| n.place(bounds))
                                .is_ok()
                            {
                                w.bounds_changed(cx);
                            }
                            return;
                        }
                        let focused = NativeWindow::from_window(w).is_ok_and(|n| n.is_foreground());
                        let guard =
                            CopyGuard::menu(*event, foreground, focused, CopyGuard::version);
                        let action = ActionRequest::Pictures(Input::Popup(serial, *event, guard));
                        if matches!(
                            event,
                            PinMenuEvent::Dismiss
                                | PinMenuEvent::Choose(
                                    ui::PinCommand::Close
                                        | ui::PinCommand::CloseCopy(_)
                                        | ui::PinCommand::CancelCopy(_)
                                        | ui::PinCommand::CancelRecognition(_)
                                        | ui::PinCommand::CloseRecognition(_)
                                )
                        ) {
                            dispatch.post(crate::desktop::Transition::PinMenuEnd(serial), action);
                        } else if dispatch.try_send(action).is_err() {
                            if let Some(before) = foreground
                                && let Ok(native) = NativeWindow::from_window(w)
                            {
                                let _ = before.restore_if_owned(&native);
                            }
                            w.remove_window();
                        } else if guard.foreground.is_some()
                            && let PinMenuEvent::Choose(ui::PinCommand::Output(kind)) = *event
                            && kind.recognizes()
                        {
                            reserve();
                        }
                    })
                    .detach();
                menu
            },
        )
        .await?;
        self.pictures.menu = Some(Popup {
            id: serial,
            owner: id,
            handle,
            foreground,
            reservation,
        });
        Ok(())
    }
    pub(super) fn dismiss_picture_menu(&mut self, restore: bool, cx: &mut AsyncApp) {
        if let Some(menu) = self.pictures.menu.take() {
            let _ = menu.handle.update(cx, |_, window, _| {
                if restore
                    && let Some(before) = menu.foreground
                    && let Ok(native) = NativeWindow::from_window(window)
                {
                    let _ = before.restore_if_owned(&native);
                }
                window.remove_window();
            });
            if restore && menu.foreground.is_some() && menu.foreground == Foreground::capture() {
                // Reactivating a pinned source can raise it above the ink
                // toolbar. Reassert the passive layers without moving focus.
                self.restore_ink_order(cx);
                if let Some(source) = menu.foreground
                    && !self.ink_passthrough(cx)
                {
                    self.restore_pin_order(source, cx);
                }
            }
        }
    }
    pub(super) fn picture_choice(
        &mut self,
        id: u64,
        event: PinMenuEvent,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<Option<(u64, u64)>> {
        let Some(menu) = self.pictures.menu.as_ref().filter(|m| m.id == id) else {
            return Ok(None);
        };
        let owner_id = menu.owner;
        let entry = self.pictures.entries.get(&owner_id).copied();
        let stale = matches!(event,
            PinMenuEvent::Choose(ui::PinCommand::Output(kind)) if kind.recognizes()
        ) && !self.pictures.reading.latest.allows(&menu.reservation);
        self.dismiss_picture_menu(true, cx);
        if stale {
            return Ok(None);
        }
        if let Some(entry) = entry
            && let PinMenuEvent::Choose(command) = event
            && let Some(owner) = view(entry.handle, cx)
        {
            if let ui::PinCommand::Output(kind) = command
                && (kind == OutputKind::Copy || kind.recognizes() || kind.saves())
            {
                let job = entry.handle.update(cx, |_, w, cx| {
                    owner.update(cx, |view, cx| view.begin_menu_output(kind, w, cx))
                })?;
                if let Some(job) = job {
                    if job.kind.recognizes() {
                        self.pictures.reading.latest.posted(&job.cancel);
                    }
                    return Ok(Some((owner_id, job.id)));
                }
                return Ok(None);
            }
            entry.handle.update(cx, |_, w, cx| {
                owner.update(cx, |view, cx| view.menu_action(command, w, cx))
            })?;
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::capture_target;

    #[test]
    fn recording_pins_expose_only_suspended_visible_owners_with_original_input_policy() {
        let targets: Vec<_> = [
            ("through", true, false, true),
            ("interactive", true, false, false),
            ("hidden", true, true, false),
            ("hidden-through", true, true, true),
            ("text", true, false, false),
            ("hidden-text", true, true, false),
            ("late-owner", false, false, false),
        ]
        .into_iter()
        .filter_map(|(owner, suspended, hidden, through)| {
            capture_target(owner, suspended, hidden, through)
        })
        .collect();
        assert_eq!(
            targets,
            [("through", true), ("interactive", false), ("text", false)]
        );
    }
}
