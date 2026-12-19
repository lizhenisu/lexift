//! All composited chrome is listed before opening a viewport. The two
//! passive surfaces never activate and cannot intercept clicks or scrolling.
use super::*;
use lexift_platform::{NativeWindow, Rect, WindowRole};

pub(super) type Handle = WindowHandle<Root>;

pub(super) struct Windows {
    pub toolbar: Handle,
    pub preview: Handle,
    pub control: WindowToken,
    pub excluded: Vec<WindowToken>,
    pub thumb_side: [usize; 2],
    guides: Vec<(Region, Handle)>,
    miniature: WeakEntity<ui::Miniature>,
    controls: WeakEntity<ui::Controls>,
    retired: bool,
    shown: bool,
    thumb: Option<Rect>,
    source_focus: Option<(Task<()>, lexift_platform::SourceFocus)>,
}

fn region(area: Rect) -> Region {
    Region::new(
        area.x(),
        area.y(),
        area.x() + area.width(),
        area.y() + area.height(),
    )
}

fn fit(work: Region, x: i32, y: i32, width: i32, height: i32) -> Rect {
    let w = width.min(work.width() as i32);
    let h = height.min(work.height() as i32);
    Rect::new(
        x.clamp(work.left, work.right - w),
        y.clamp(work.top, work.bottom - h),
        w,
        h,
    )
}
fn area(r: Option<Region>) -> u64 {
    r.map_or(0, |r| u64::from(r.width()) * u64::from(r.height()))
}
fn around(work: Region, s: Region, width: i32, height: i32, bar: Option<Region>, gap: i32) -> Rect {
    let x = s.left + (s.width() as i32 - width) / 2;
    let y = s.top + (s.height() as i32 - height) / 2;
    let mut options = [
        (x, s.bottom + gap),
        (x, s.top - height - gap),
        (s.right + gap, y),
        (s.left - gap - width, y),
        (work.right - width - gap, work.top + gap),
        (work.left + gap, work.top + gap),
        (x, work.bottom - height - gap),
        (x, work.top + gap),
    ];
    if bar.is_some() && height >= width {
        options.swap(0, 2);
        options.swap(1, 3);
    }
    options
        .into_iter()
        .map(|(x, y)| fit(work, x, y, width, height))
        .min_by_key(|candidate| {
            let c = region(*candidate);
            let collision = bar.and_then(|b| b.intersection(c));
            let content = s.intersection(c);
            (area(collision), area(content), !work.contains_rect(c))
        })
        .unwrap_or_else(|| fit(work, x, y, width, height))
}

pub(super) fn monitor(bounds: Region) -> std::io::Result<Monitor> {
    Monitor::at_point(
        bounds.left + (bounds.width() / 2) as i32,
        bounds.top + (bounds.height() / 2) as i32,
    )
}

fn floating() -> WindowOptions {
    WindowOptions {
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}
fn exclude(handle: Handle, cx: &mut AsyncApp) -> anyhow::Result<WindowToken> {
    let token = handle.update(cx, |_, w, _| {
        let n = NativeWindow::from_window(w)?;
        n.set_capture_exclusion(true)?;
        Ok::<_, std::io::Error>(WindowToken(n.recording_token()))
    })??;
    Ok(token)
}
fn child<V: Render>(handle: Handle, cx: &mut AsyncApp) -> anyhow::Result<Entity<V>> {
    handle
        .update(cx, |root, _, _| root.view().clone().downcast::<V>().ok())?
        .ok_or_else(|| anyhow::anyhow!("scrolling view retired"))
}
fn draw(handle: Handle, cx: &mut AsyncApp) -> anyhow::Result<()> {
    AnyWindowHandle::from(handle).update(cx, |_, window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    })?;
    Ok(())
}
fn passive(handle: Handle, reveal: bool, cx: &mut AsyncApp) -> anyhow::Result<()> {
    handle.update(cx, |_, w, _| {
        let n = NativeWindow::from_window(w)?;
        if reveal {
            n.reveal_passive()
        } else {
            n.hide_auxiliary()
        }
    })??;
    Ok(())
}
pub(super) fn remove(handle: Handle, cx: &mut AsyncApp) {
    let _ = handle.update(cx, |_, w, _| w.remove_window());
}

impl Windows {
    pub async fn open(
        id: u64,
        bounds: Region,
        state: State,
        dispatch: Dispatch,
        #[cfg(feature = "native-tests")] reject_exclusion: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<Self> {
        let mut created = Vec::new();
        let result = Self::prepare(
            id,
            bounds,
            state,
            dispatch,
            &mut created,
            #[cfg(feature = "native-tests")]
            reject_exclusion,
            cx,
        )
        .await;
        if result.is_err() {
            for handle in created.into_iter().rev() {
                remove(handle, cx);
            }
        }
        result
    }

    async fn prepare(
        id: u64,
        bounds: Region,
        state: State,
        dispatch: Dispatch,
        created: &mut Vec<Handle>,
        #[cfg(feature = "native-tests")] reject_exclusion: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<Self> {
        let lang = cx.update(|cx| cx.global::<Appearance>().language());
        let display = monitor(bounds)?;
        let work = region(display.work_area());
        let size = display.position(ui::WIDTH, ui::HEIGHT, 0.5);
        let position = around(work, bounds, size.width(), size.height(), None, 12);
        let mut guides = Vec::new();
        let mut excluded = Vec::new();
        let mut covers = Vec::new();
        for screen in Monitor::all()? {
            let rect = screen.bounds();
            let physical = region(rect);
            covers.push(physical);
            let handle = surface::prepare(
                cx,
                WindowRole::Hint,
                lang.text("Lexift Next · 长截图范围", "Lexift Next · Scroll area"),
                rect,
                floating(),
                move |w, cx| {
                    windows::sync_appearance(w, cx);
                    cx.new(|_| ui::Guide::new(physical, bounds))
                },
            )
            .await?;
            created.push(handle);
            excluded.push(exclude(handle, cx)?);
            guides.push((physical, handle));
        }
        anyhow::ensure!(covered(bounds, &covers), "scroll viewport outside displays");
        let preview = surface::prepare(
            cx,
            WindowRole::Hint,
            lang.text("Lexift Next · 长图预览", "Lexift Next · Scrolling preview"),
            display.position(150, 96, 0.3),
            floating(),
            |w, cx| {
                windows::sync_appearance(w, cx);
                cx.new(ui::Miniature::new)
            },
        )
        .await?;
        created.push(preview);
        excluded.push(exclude(preview, cx)?);
        let miniature = child::<ui::Miniature>(preview, cx)?.downgrade();
        let proxy = guides.clone();
        let toolbar = surface::prepare(
            cx,
            WindowRole::Overlay,
            lang.text("Lexift Next · 长截图", "Lexift Next · Scrolling capture"),
            position,
            floating(),
            move |w, cx| {
                windows::sync_appearance(w, cx);
                let view = cx.new(|cx| ui::Controls::new(state, w, cx));
                let close = dispatch.clone();
                w.on_window_should_close(cx, move |_, _| {
                    close.post(
                        Transition::ScrollExit,
                        ActionRequest::Scroll(Input::View(id, Action::Exit)),
                    );
                    false
                });
                let anchor = std::rc::Rc::new(std::cell::Cell::new(bounds));
                w.subscribe(&view, cx, move |_, action: &Action, w, cx| {
                    match *action {
                        Action::ShiftBar { dx, dy } => {
                            if let Ok(current) =
                                NativeWindow::from_window(w).and_then(|n| n.bounds())
                            {
                                let x = current.x().saturating_add(dx);
                                let y = current.y().saturating_add(dy);
                                if let Ok(monitor) = Monitor::at_point(
                                    x + current.width() / 2,
                                    y + current.height() / 2,
                                ) {
                                    let size = monitor.position(ui::WIDTH, ui::HEIGHT, 0.5);
                                    let target = fit(
                                        region(monitor.work_area()),
                                        x,
                                        y,
                                        size.width(),
                                        size.height(),
                                    );
                                    let _ = surface::place(w, cx, target);
                                }
                            }
                            return;
                        }
                        Action::Move { dx, dy, commit } => {
                            let moved = anchor.get().offset(lexift_capture::Point { x: dx, y: dy });
                            let valid = covered(moved, &covers);
                            let shown = if valid || !commit {
                                moved
                            } else {
                                anchor.get()
                            };
                            for (_, handle) in &proxy {
                                let _ = handle.update(cx, |root, _, cx| {
                                    if let Ok(v) = root.view().clone().downcast::<ui::Guide>() {
                                        v.update(cx, |guide, cx| guide.move_to(shown, cx));
                                    }
                                });
                            }
                            if !commit {
                                return;
                            }
                            if valid {
                                anchor.set(moved);
                            }
                        }
                        _ => {}
                    }
                    let event = ActionRequest::Scroll(Input::View(id, *action));
                    if matches!(*action, Action::Exit) {
                        dispatch.post(Transition::ScrollExit, event);
                    } else {
                        let _ = dispatch.try_send(event);
                    }
                })
                .detach();
                view
            },
        )
        .await?;
        created.push(toolbar);
        // Fail at the last exclusion, after all owners have been created.
        // No unprotected guide may be revealed by this negative control.
        #[cfg(feature = "native-tests")]
        anyhow::ensure!(!reject_exclusion, "controlled capture exclusion failure");
        let control = exclude(toolbar, cx)?;
        excluded.push(control);
        let controls = child::<ui::Controls>(toolbar, cx)?.downgrade();
        let side = display.position(174, 510, 0.5);
        let mut windows = Self {
            toolbar,
            preview,
            control,
            excluded,
            thumb_side: [side.width() as usize, side.height() as usize],
            guides,
            miniature,
            controls,
            shown: false,
            retired: false,
            thumb: None,
            source_focus: None,
        };
        windows.show(cx)?;
        Ok(windows)
    }

    pub fn update(&self, state: State, cx: &mut AsyncApp) {
        let _ = self
            .controls
            .update(cx, |view, cx| view.update_state(state, cx));
    }
    pub fn covered(&self, bounds: Region) -> bool {
        covered(
            bounds,
            &self.guides.iter().map(|(r, _)| *r).collect::<Vec<_>>(),
        )
    }
    pub fn lost(&self, cx: &mut AsyncApp) -> bool {
        !self.retired
            && cx.update(|cx| {
                self.toolbar.read(cx).is_err()
                    || self.preview.read(cx).is_err()
                    || self
                        .guides
                        .iter()
                        .any(|(_, handle)| handle.read(cx).is_err())
            })
    }
    pub fn active(&self, cx: &mut AsyncApp) -> bool {
        self.toolbar
            .update(cx, |_, w, _| {
                NativeWindow::from_window(w).is_ok_and(|n| n.is_foreground())
            })
            .unwrap_or(false)
    }
    pub fn observe_source(
        &mut self,
        source: WindowToken,
        id: u64,
        dispatch: Dispatch,
        cx: &mut AsyncApp,
    ) {
        // Receiving a foreground event must never send a wheel step, restart
        // a paused session, or issue a focus request. If the source has gone
        // away, the existing viewport and target checks remain authoritative.
        let Ok(watch) = lexift_platform::SourceFocus::watch(source.0) else {
            return;
        };
        let events = watch.events();
        let task = cx.spawn(async move |_| {
            while events.recv().await.is_ok() {
                if dispatch
                    .send(ActionRequest::Scroll(Input::SourceReturned(id)))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        });
        self.source_focus = Some((task, watch));
    }
    pub fn forget_source(&mut self) {
        self.source_focus = None;
    }
    pub fn source_returned(&self) -> bool {
        self.shown
            && !self.retired
            && self
                .source_focus
                .as_ref()
                .is_some_and(|(_, watch)| watch.returned_topmost())
    }
    pub fn show(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        for (_, handle) in &self.guides {
            draw(*handle, cx)?;
        }
        draw(self.toolbar, cx)?;
        for (_, handle) in &self.guides {
            passive(*handle, true, cx)?;
        }
        if self.thumb.is_some() {
            passive(self.preview, true, cx)?;
        }
        self.toolbar
            .update(cx, |_, w, _| NativeWindow::from_window(w)?.show())??;
        self.shown = true;
        Ok(())
    }
    /// A topmost source can rise above the entire capture group on a click.
    /// Restore the existing bands once, without taking back keyboard focus.
    pub fn reassert(&self, cx: &mut AsyncApp) {
        for handle in self
            .guides
            .iter()
            .map(|(_, h)| *h)
            .chain(self.thumb.map(|_| self.preview))
            .chain([self.toolbar])
        {
            let _ = handle.update(cx, |_, w, _| {
                NativeWindow::from_window(w)?.set_topmost(true)
            });
        }
    }
    pub fn hide(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        for (_, handle) in &self.guides {
            passive(*handle, false, cx)?;
        }
        passive(self.preview, false, cx)?;
        passive(self.toolbar, false, cx)?;
        self.shown = false;
        Ok(())
    }
    pub fn hidden(&self) -> bool {
        !self.shown
    }
    pub fn clear(&mut self, cx: &mut AsyncApp) {
        self.thumb = None;
        let _ = self.miniature.update(cx, |v, cx| v.replace(None, cx));
        let _ = passive(self.preview, false, cx);
    }
    pub fn paint(
        &mut self,
        bounds: Region,
        image: ui::Thumbnail,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let display = monitor(bounds)?;
        let bar = self
            .toolbar
            .update(cx, |_, w, _| NativeWindow::from_window(w)?.bounds())??;
        let [w, h] = image.size();
        let border = (4 * display.dpi() / 96).max(4);
        let target = around(
            region(display.work_area()),
            bounds,
            (w + border) as i32,
            (h + border) as i32,
            Some(region(bar)),
            14,
        );
        if self.thumb != Some(target) {
            self.preview
                .update(cx, |_, w, cx| surface::place(w, cx, target))??;
        }
        self.miniature
            .update(cx, |v, cx| v.replace(Some(image), cx))?;
        if self.thumb.is_none() && self.shown {
            draw(self.preview, cx)?;
            passive(self.preview, true, cx)?;
        }
        self.thumb = Some(target);
        Ok(())
    }
    pub fn close(&mut self, cx: &mut AsyncApp) {
        if std::mem::replace(&mut self.retired, true) {
            return;
        }
        self.forget_source();
        self.shown = false;
        remove(self.toolbar, cx);
        remove(self.preview, cx);
        for (_, handle) in self.guides.drain(..) {
            remove(handle, cx);
        }
    }
}

fn covered(bounds: Region, displays: &[Region]) -> bool {
    bounds.valid()
        && displays
            .iter()
            .map(|r| area(r.intersection(bounds)))
            .sum::<u64>()
            == area(Some(bounds))
}

#[cfg(test)]
mod tests {
    use super::{Region, around, covered, region};
    #[test]
    fn avoids_selection_then_avoids_toolbar_if_space_runs_out() {
        let work = Region::new(-1920, -80, 0, 960);
        let small = Region::new(-740, 100, -190, 500);
        let bar = region(around(work, small, 488, 78, None, 10));
        assert!(work.contains_rect(bar));
        assert!(small.intersection(bar).is_none());
        let full = region(around(work, work, 488, 78, None, 10));
        let preview = region(around(work, work, 173, 540, Some(full), 12));
        assert!(work.contains_rect(full) && work.contains_rect(preview));
        assert!(full.intersection(preview).is_none());
    }
    #[test]
    fn move_keeps_extent_and_rejects_monitor_gaps() {
        let monitors = [
            Region::new(-1920, 80, 0, 1160),
            Region::new(0, 0, 2560, 1440),
        ];
        let source = Region::new(-50, 80, 775, 400);
        assert!(covered(source, &monitors));
        assert!(!covered(
            source.offset(lexift_capture::Point { x: 0, y: -1 }),
            &monitors
        ));
    }
}
