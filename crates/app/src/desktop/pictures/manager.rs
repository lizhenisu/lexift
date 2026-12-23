use super::*;
use ui::{Manage, PinManager, PinRow};

impl Desktop {
    fn manager_rows(&self, cx: &mut AsyncApp) -> Vec<PinRow> {
        let mut rows: Vec<_> = self
            .pictures
            .entries
            .iter()
            .filter_map(|(&id, entry)| {
                let pin = self.pictures.pins.get(entry.pin?)?;
                let owner = view(entry.handle, cx)?;
                Some(cx.update(|cx| PinRow::image(id, owner.read(cx), pin.state())))
            })
            .collect();
        rows.extend(self.pictures.text.iter().filter_map(|(&id, entry)| {
            let summary = entry
                .handle
                .update(cx, |root, _, cx| {
                    root.view()
                        .clone()
                        .downcast::<ui::TextPin>()
                        .ok()
                        .map(|owner| owner.read(cx).summary())
                })
                .ok()
                .flatten()?;
            let mut row = PinRow::text(id, summary, entry.hidden, entry.topmost);
            row.blocked = entry.suspended;
            Some(row)
        }));
        rows.sort_unstable_by_key(|r| r.id);
        rows
    }
    pub(super) fn refresh_manager(&mut self, cx: &mut AsyncApp) {
        let Some(Manager { handle, .. }) = self.pictures.manager else {
            return;
        };
        let rows = self.manager_rows(cx);
        if handle
            .update(cx, |root, _, cx| {
                if let Ok(manager) = root.view().clone().downcast::<PinManager>() {
                    manager.update(cx, |manager, cx| manager.update_rows(rows, cx));
                }
            })
            .is_err()
        {
            self.pictures.manager = None;
        }
    }
    fn remove_locator(&mut self, cx: &mut AsyncApp) {
        if let Some((handle, _)) = self.pictures.locator.take() {
            remove(handle, cx);
        }
    }
    pub(super) fn hide_manager(&mut self, cx: &mut AsyncApp) {
        self.remove_locator(cx);
        if let Some(Manager { handle, .. }) = self.pictures.manager.take() {
            remove(handle, cx);
        }
    }
    pub(in crate::desktop) async fn manage_pins(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.dismiss_picture_menu(true, cx);
        self.refresh_manager(cx);
        let previous = self.auxiliary_source(cx);
        if let Some(manager) = &mut self.pictures.manager {
            manager
                .handle
                .update(cx, |_, w, _| NativeWindow::from_window(w)?.show())??;
            manager.previous = previous;
            return Ok(());
        }
        let rows = self.manager_rows(cx);
        let area =
            Monitor::at_cursor()?.position(448, PinManager::preferred_height(rows.len()), 0.35);
        let id = self.pictures.next()?;
        let dispatch = self.dispatch.clone();
        let title = cx.update(|cx| {
            cx.global::<Appearance>()
                .language()
                .text("Lexift Next · 管理贴图", "Lexift Next · Manage pins")
        });
        let handle = surface::open(
            cx,
            WindowRole::PinManager,
            title,
            area,
            WindowOptions::default(),
            move |w, cx| {
                windows::sync_appearance(w, cx);
                let manager = cx.new(|cx| PinManager::new(rows, cx));
                manager.focus_handle(cx).focus(w, cx);
                w.subscribe(&manager, cx, move |_, event: &Manage, w, _| {
                    if dispatch
                        .try_send(ActionRequest::Pictures(Input::Manage(id, *event)))
                        .is_err()
                        && matches!(event, Manage::Dismiss)
                    {
                        w.remove_window();
                    }
                })
                .detach();
                manager
            },
        )
        .await?;
        self.pictures.manager = Some(Manager {
            id,
            handle,
            previous,
        });
        Ok(())
    }
    pub(super) async fn manage_action(
        &mut self,
        token: u64,
        command: Manage,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(Manager {
            handle: manager, ..
        }) = self.pictures.manager.filter(|m| m.id == token)
        else {
            return Ok(());
        };
        let id = match command {
            Manage::Dismiss => {
                self.hide_manager(cx);
                return Ok(());
            }
            Manage::Visibility(id, _)
            | Manage::Recover(id)
            | Manage::Locate(id)
            | Manage::Close(id, _) => id,
        };
        let target = if let Some(entry) = self.pictures.entries.get(&id).copied() {
            let Some(pin) = entry.pin else { return Ok(()) };
            if self.pictures.pins.editing() == Some(pin)
                || view(entry.handle, cx).is_none_or(|view| cx.update(|cx| view.read(cx).busy()))
            {
                return Ok(());
            }
            match command {
                Manage::Close(..) => self.remove_picture(id, cx),
                Manage::Recover(_) => self.pin_action(id, PinAction::Passthrough(false), cx)?,
                Manage::Visibility(_, hidden) => {
                    self.pin_action(id, PinAction::Hidden(hidden), cx)?
                }
                Manage::Locate(_) => self.pin_action(id, PinAction::Hidden(false), cx)?,
                _ => {}
            }
            entry.handle
        } else if let Some(entry) = self.pictures.text.get_mut(&id) {
            let handle = entry.handle;
            match command {
                Manage::Close(..) => {
                    self.pictures.text.remove(&id);
                    remove(handle, cx);
                }
                Manage::Visibility(_, hidden) => entry.set_visibility(hidden, false, cx)?,
                Manage::Locate(_) => entry.set_visibility(false, false, cx)?,
                _ => {}
            }
            handle
        } else {
            return Ok(());
        };
        if matches!(command, Manage::Visibility(_, false) | Manage::Locate(_)) {
            // Showing a topmost pin can cover its still-focused manager.
            // Reorder only while that exact manager owns the foreground.
            manager.update(cx, |_, window, _| {
                let native = NativeWindow::from_window(window)?;
                if native.is_foreground() {
                    native.set_topmost(true)?;
                }
                Ok::<(), std::io::Error>(())
            })??;
        }
        if matches!(command, Manage::Locate(_)) {
            self.remove_locator(cx);
            let area = target.update(cx, |_, w, _| NativeWindow::from_window(w)?.bounds())??;
            let options = WindowOptions {
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            };
            let outline = surface::prepare(
                cx,
                WindowRole::Hint,
                "Lexift Next",
                area,
                options,
                |_, cx| cx.new(|_| ui::Locator),
            )
            .await?;
            let shown = outline.update(cx, |_, w, _| {
                let n = NativeWindow::from_window(w)?;
                n.set_capture_exclusion(true)?;
                n.reveal_passive()
            })?;
            if let Err(error) = shown {
                remove(outline, cx);
                return Err(error.into());
            }
            let expire = cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1150))
                    .await;
                remove(outline, cx);
            });
            self.pictures.locator = Some((outline, expire));
        }
        Ok(())
    }
}
