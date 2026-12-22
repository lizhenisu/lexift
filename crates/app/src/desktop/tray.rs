//! Explorer sends a point and an invocation, never labels or executable
//! actions. A separate GPUI window owns this one menu and its listeners.
use super::*;
use lexift_panel::tray::{Choice, Items, TrayMenu};
use lexift_platform::{Monitor, NativeWindow, Rect, TrayMenuRequest, WindowRole};
use lexift_settings::shortcuts::FeatureStatus;

#[derive(Clone, Copy)]
pub(super) struct Active {
    handle: WindowHandle<Root>,
    request: TrayMenuRequest,
}
#[derive(Clone, Copy)]
pub(super) struct Input(TrayMenuRequest, AnyWindowHandle, Choice);

fn position(work: Rect, size: Rect, point: (i32, i32), gap: i32) -> Rect {
    let anchor = |origin: i32, extent: i32, length: i32, at: i32| {
        let last = origin.saturating_add(extent.saturating_sub(length));
        let before = at.saturating_sub(gap).saturating_sub(length);
        let after = at.saturating_add(gap);
        if after <= last {
            after.max(origin)
        } else {
            before.clamp(origin, last)
        }
    };
    Rect::new(
        anchor(work.x(), work.width(), size.width(), point.0),
        anchor(work.y(), work.height(), size.height(), point.1),
        size.width(),
        size.height(),
    )
}
fn bounds(monitor: Monitor, point: (i32, i32), width: i32, height: i32) -> Rect {
    position(
        monitor.work_area(),
        monitor.position(width, height, 0.),
        point,
        ((monitor.dpi() + 12) / 24) as i32,
    )
}
fn retire(h: WindowHandle<Root>, cx: &mut AsyncApp) {
    let _ = h.update(cx, |_, w, _| w.remove_window());
}

impl Desktop {
    fn tray_items(&self, cx: &App) -> Items {
        let lang = cx.global::<Appearance>().language();
        let mut rows = Items::new(lang, cx.global::<ShortcutStatus>().active());
        let features = cx.global::<FeatureStatus>();
        let ids = [OPEN_SETTINGS, OPEN_GUIDE]
            .into_iter()
            .chain(self.tray_commands())
            .chain([QUIT]);
        for id in ids {
            if let Some(command) = self.catalog.get(id) {
                let key = match id {
                    lexift_studio_ui::ANNOTATE => Some(Feature::Annotate),
                    lexift_studio_ui::SCREENSHOT => Some(Feature::Capture),
                    lexift_studio_ui::CUSTOM => Some(Feature::CustomCapture),
                    _ => None,
                }
                .and_then(|feature| features.get(feature).active());
                let divider = matches!(id, lexift_studio_ui::ANNOTATE | actions::OPEN | QUIT);
                rows.push(lang, command, key, divider);
            }
        }
        rows
    }
    pub(super) fn prune_tray(&mut self, cx: &mut AsyncApp) {
        if self
            .tray
            .is_some_and(|active| cx.update(|cx| active.handle.read(cx).is_err()))
        {
            self.tray = None;
        }
    }
    pub(super) fn dismiss_tray(&mut self, cx: &mut AsyncApp) {
        if let Some(active) = self.tray.take() {
            retire(active.handle, cx);
        }
    }
    pub(super) async fn tray_open(
        &mut self,
        request: TrayMenuRequest,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(native) = self.shell.as_ref().map(|c| c.native.clone()) else {
            return Ok(());
        };
        if !native.menu_is_current(request) || self.tray.is_some_and(|a| a.request == request) {
            return Ok(());
        }
        self.dismiss_tray(cx);
        if self.present_tray(request, &native, cx).await.is_err()
            && native.menu_is_current(request)
            && !self.recording_screen()
        {
            // Keep settings and quit reachable if the graphics device cannot resume.
            native.fallback_menu(request).await?;
        }
        Ok(())
    }

    async fn present_tray(
        &mut self,
        request: TrayMenuRequest,
        native: &NativeShell,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let point = request.anchor();
        let monitor = Monitor::at_point(point.0, point.1)?;
        let source = Foreground::capture();
        let (items, title) = cx.update(|cx| {
            let lang = cx.global::<Appearance>().language();
            (
                self.tray_items(cx),
                lang.text("Lexift Next · 菜单", "Lexift Next · Menu"),
            )
        });
        let height = items.height();
        let tx = self.dispatch.clone();
        let handle = surface::prepare(
            cx,
            WindowRole::TrayMenu,
            title,
            bounds(monitor, point, 300, height),
            WindowOptions {
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            },
            move |window, cx| {
                windows::sync_appearance(window, cx);
                let view = cx.new(|cx| {
                    cx.observe_window_activation(window, |view: &mut TrayMenu, w, cx| {
                        if !w.is_window_active()
                            && NativeWindow::from_window(w).is_ok_and(|n| !n.is_foreground())
                        {
                            view.finish(Choice::Dismiss, cx);
                        }
                    })
                    .detach();
                    TrayMenu::new(items, request.keyboard(), window, cx)
                });
                window
                    .subscribe(&view, cx, move |_, event: &Choice, w, _| {
                        let input = Input(request, w.window_handle(), *event);
                        tx.post(Transition::Tray, ActionRequest::Tray(input));
                    })
                    .detach();
                view
            },
        )
        .await?;
        let show = handle.update(cx, |root, w, cx| -> anyhow::Result<bool> {
            let view = root
                .view()
                .clone()
                .downcast::<TrayMenu>()
                .map_err(|_| anyhow::anyhow!("menu retired"))?;
            let width = view.read(cx).preferred_width(w, cx);
            surface::place(w, cx, bounds(monitor, point, width, height))?;
            if !native.menu_is_current(request) || Foreground::capture() != source {
                return Ok(false);
            }
            surface::show(w, self.recording_screen())?;
            w.refresh();
            Ok(true)
        })?;
        match show {
            Ok(true) => self.tray = Some(Active { request, handle }),
            Ok(false) => retire(handle, cx),
            Err(e) => {
                retire(handle, cx);
                return Err(e);
            }
        }
        Ok(())
    }

    pub(super) async fn tray_action(
        &mut self,
        input: Input,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Input(request, owner, action) = input;
        let Some(active) = self
            .tray
            .filter(|m| m.request == request && AnyWindowHandle::from(m.handle) == owner)
        else {
            return Ok(());
        };
        self.tray = None;
        let focus = active
            .handle
            .update(cx, |_, w, _| {
                let native = NativeWindow::from_window(w).ok()?;
                let current = Foreground::capture()?;
                native.is_foreground().then_some(current)
            })
            .ok()
            .flatten();
        let Some(native) = self.shell.as_ref().map(|c| c.native.clone()) else {
            retire(active.handle, cx);
            return Ok(());
        };
        if action == Choice::Cancel
            && let Some(target) = focus
        {
            let _ = native.return_menu_focus(request, target).await;
        }
        retire(active.handle, cx);
        if !native.menu_is_current(request) || focus.is_none() {
            return Ok(());
        }
        match action {
            Choice::Panel => self.open_panel(request.invocation(), cx).await?,
            Choice::Run(id)
                if matches!(id, OPEN_SETTINGS | OPEN_GUIDE | QUIT) || self.menu_eligible(id) =>
            {
                self.command(None, id, cx).await?;
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Rect, position};
    #[test]
    fn placement_uses_physical_work_area_and_avoids_the_anchor_at_all_edges() {
        let work = Rect::new(-1920, -342, 1920, 1040);
        let size = Rect::new(0, 0, 322, 586);
        for x in [-1950, -1911, -960, -9, 1] {
            for y in [-390, -341, 62, 665, 770] {
                let r = position(work, size, (x, y), 5);
                assert!((-1920..=-322).contains(&r.x()));
                assert!((-342..=112).contains(&r.y()));
                assert!(r.x() + 322 <= x - 5 || r.x() >= x + 5);
                assert_eq!(r.height(), 586);
            }
        }
        assert_eq!(position(work, work, (1, 1), 7), work);
    }
}
