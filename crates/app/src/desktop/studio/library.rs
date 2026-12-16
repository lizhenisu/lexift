//! Open saved regions from the tray/panel or edit the current selection.
//! The frozen source is never reused for a later invocation.
use super::*;
use lexift_capture::{
    CustomPreferences, Rect as Area,
    presets::{LastRegion, Regions, covers, matches_layout},
};
use lexift_storage::PreferenceFile;
use lexift_studio_ui::regions::{Event as Choice, Library};

pub(super) enum Start {
    Capture(LastRegion),
    Pick(Option<u64>),
}
impl Start {
    pub(super) fn prepare(&self, board: &Entity<Board>, cx: &mut AsyncApp) -> bool {
        board.update(cx, |b, cx| match self {
            Self::Pick(_) => {
                b.pick_region(cx);
                true
            }
            Self::Capture(saved) => {
                let displays = b.selection().frozen().layout();
                if !matches_layout(&saved.layout, &displays) || !covers(saved.bounds, &displays) {
                    return false;
                }
                let r = saved.bounds;
                b.initialize_area(
                    CustomPreferences {
                        size: (r.width(), r.height()),
                        position: Physical {
                            x: r.left,
                            y: r.top,
                        },
                        fixed_size: true,
                        fixed_position: true,
                        ..Default::default()
                    },
                    cx,
                ) && b.selection().confirmed() == Some(r)
            }
        })
    }
}

pub(super) struct Sheet {
    serial: u64,
    binding: Option<u64>,
    previous: Option<Foreground>,
    window: Handle,
    data: Regions,
}
impl Sheet {
    fn close(self, cx: &mut AsyncApp) {
        super::custom::retire(self.window, self.previous, cx)
    }
    fn owns(&self, cx: &mut AsyncApp) -> bool {
        self.window
            .update(cx, |_, w, _| {
                NativeWindow::from_window(w).is_ok_and(|n| n.is_foreground())
            })
            .unwrap_or(false)
    }
}
fn layout() -> anyhow::Result<Vec<Area>> {
    Ok(Monitor::all()?
        .iter()
        .map(|m| {
            let b = m.bounds();
            Area::new(b.x(), b.y(), b.x() + b.width(), b.y() + b.height())
        })
        .collect())
}

impl Desktop {
    pub(in crate::desktop) fn last_capture_size(&self) -> Option<[u32; 2]> {
        self.studio
            .regions
            .region(None, false, &layout().ok()?)
            .map(|(_, r)| [r.bounds.width(), r.bounds.height()])
    }
    pub(super) fn close_region_library(&mut self, cx: &mut AsyncApp) {
        if let Some(sheet) = self.studio.library.take() {
            sheet.close(cx)
        }
    }
    pub(super) fn check_region_library(&mut self, cx: &mut AsyncApp) {
        if self
            .studio
            .library
            .as_ref()
            .is_some_and(|s| cx.update(|cx| s.window.read(cx).is_err()))
        {
            let bound = self
                .studio
                .library
                .take()
                .is_some_and(|s| s.binding.is_some());
            if bound {
                self.dismiss_geometry(cx)
            }
        }
    }
    pub(in crate::desktop) async fn region_library(
        &mut self,
        attached: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.standalone
            || self.recording_busy()
            || self.scrolling.active()
            || self.studio.library.is_some()
        {
            return Ok(());
        }
        let (binding, region, replacing) = if attached {
            let Some(group) = self
                .studio
                .live
                .as_ref()
                .filter(|g| !g.suspended && g.owns_focus(cx))
            else {
                return Ok(());
            };
            let region = cx.update(|cx| {
                let b = group.board.read(cx);
                if !b.can_change_frame(cx)
                    || b.selection().mode() != lexift_capture::Mode::Rectangle
                {
                    return None;
                }
                Some(LastRegion {
                    bounds: b.selection().confirmed()?,
                    layout: b.selection().frozen().layout(),
                })
            });
            let Some(region) = region else { return Ok(()) };
            if !covers(region.bounds, &region.layout) {
                group.board.update(cx, |b, cx| {
                    b.note(
                        "选区跨过屏幕空隙，请调整范围",
                        "Adjust the area to avoid display gaps.",
                        cx,
                    )
                });
                return Ok(());
            }
            (Some(group.id), Some(region), group.picking.flatten())
        } else {
            if self.studio.active() {
                self.studio_busy(cx);
                return Ok(());
            }
            self.dismiss_panel(cx);
            if self.panel.is_some() {
                return Ok(());
            }
            self.close_bar(cx);
            (None, None, None)
        };
        let previous = Foreground::capture();
        let store = self.profile.preference_store();
        let data = cx
            .background_spawn(async move {
                let db = store?;
                db.preferences::<Regions>(PreferenceFile::CapturePresets)
                    .ok()
                    .filter(Regions::valid)
            })
            .await;
        if previous != Foreground::capture() {
            return Ok(());
        }
        let Some(data) =
            data.filter(|list| replacing.is_none_or(|id| list.entries.iter().any(|p| p.id == id)))
        else {
            if let Some(g) = &self.studio.live {
                g.board.update(cx, |b, cx| {
                    b.note("无法读取区域预设", "Could not read saved regions", cx)
                });
                return Ok(());
            }
            return self.receipt(Msg::ActionFailed, cx).await;
        };
        let displays = layout()?;
        let serial = self.studio.next();
        let monitor = Monitor::at_cursor()?;
        let bounds = monitor.position(456, if attached { 356 } else { 428 }, 0.40);
        let title = cx.update(|cx| {
            cx.global::<Appearance>()
                .language()
                .text("Lexift Next · 区域预设", "Lexift Next · Saved regions")
        });
        let initial = data.clone();
        let dispatch = self.dispatch.clone();
        let handle = surface::prepare(
            cx,
            WindowRole::PinMenu,
            title,
            bounds,
            WindowOptions {
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            },
            move |w, cx| {
                windows::sync_appearance(w, cx);
                let view = cx.new(|cx| Library::new(initial, displays, region, replacing, w, cx));
                let close = dispatch.clone();
                w.on_window_should_close(cx, move |_, cx| {
                    super::custom::enqueue(&close, Input::Region(serial, Choice::Cancel), cx);
                    false
                });
                w.subscribe(&view, cx, move |_, event: &Choice, w, cx| {
                    if *event == Choice::Drag {
                        let _ = NativeWindow::from_window(w).and_then(|n| n.begin_recording_drag());
                        return;
                    }
                    super::custom::enqueue(&dispatch, Input::Region(serial, *event), cx);
                })
                .detach();
                view
            },
        )
        .await?;
        if let Some(g) = &self.studio.live {
            g.board.update(cx, |b, cx| b.pause(cx))
        }
        let shown = handle.update(cx, |r, w, cx| -> anyhow::Result<()> {
            anyhow::ensure!(Foreground::capture() == previous, "changed source");
            NativeWindow::from_window(w)?.show()?;
            let v = r
                .view()
                .clone()
                .downcast::<Library>()
                .map_err(|_| anyhow::anyhow!("retired region list"))?;
            v.update(cx, |v, cx| v.focus_first(w, cx));
            w.refresh();
            Ok(())
        });
        if !matches!(shown, Ok(Ok(()))) {
            super::custom::retire(handle, previous, cx);
            if attached {
                self.dismiss_geometry(cx)
            }
            return self.receipt(Msg::ActionFailed, cx).await;
        }
        self.studio.library = Some(Sheet {
            serial,
            binding,
            previous,
            window: handle,
            data,
        });
        Ok(())
    }
    pub(super) async fn region_action(
        &mut self,
        serial: u64,
        action: Choice,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(sheet) = self.studio.library.as_ref().filter(|s| s.serial == serial) else {
            return Ok(());
        };
        let attached = sheet.binding.is_some();
        if let Some(id) = sheet.binding
            && self.studio.live.as_ref().is_none_or(|g| g.id != id)
        {
            self.close_region_library(cx);
            return Ok(());
        }
        if action != Choice::Cancel && !sheet.owns(cx) {
            return Ok(());
        }
        let mut save = false;
        let plan = match action {
            Choice::Drag => return Ok(()),
            Choice::Cancel => None,
            Choice::Commit => {
                let change = sheet
                    .window
                    .update(cx, |r, _, cx| {
                        r.view()
                            .clone()
                            .downcast::<Library>()
                            .ok()?
                            .read(cx)
                            .change()
                    })
                    .ok()
                    .flatten();
                let Some((old, next)) =
                    change.filter(|(old, next)| old == &sheet.data && next.valid())
                else {
                    return Ok(());
                };
                let store = self.profile.preference_store();
                let staged = next.clone();
                let ok = cx
                    .background_spawn(async move {
                        store.is_some_and(|mut db| {
                            db.replace_preferences(PreferenceFile::CapturePresets, &old, &staged)
                                .is_ok()
                        })
                    })
                    .await;
                if !ok || !attached {
                    let _ = sheet.window.update(cx, |r, w, cx| {
                        if let Ok(v) = r.view().clone().downcast::<Library>() {
                            v.update(cx, |v, cx| v.written(ok, w, cx))
                        }
                    });
                    if ok && let Some(s) = self.studio.library.as_mut() {
                        s.data = next
                    }
                    return Ok(());
                }
                save = true;
                None
            }
            Choice::Pick(id)
                if !attached
                    && id.is_none_or(|id| sheet.data.entries.iter().any(|p| p.id == id)) =>
            {
                Some(Start::Pick(id))
            }
            Choice::Capture(id) if !attached => {
                let Some(saved) = sheet.data.entries.iter().find(|p| p.id == id) else {
                    return Ok(());
                };
                let actual = layout()?;
                if sheet.data.resolve(id, &actual).is_none() {
                    Some(Start::Pick(Some(id)))
                } else {
                    Some(Start::Capture(saved.region.clone()))
                }
            }
            _ => return Ok(()),
        };
        let previous = sheet.previous;
        self.close_region_library(cx);
        if attached {
            if save
                && self
                    .studio
                    .live
                    .as_ref()
                    .is_some_and(|g| g.picking.is_some())
            {
                self.end_studio(cx);
            } else {
                self.dismiss_geometry(cx);
                if save && let Some(g) = &self.studio.live {
                    g.board
                        .update(cx, |b, cx| b.note("已保存区域", "Region saved", cx));
                }
            }
        } else if let Some(plan) = plan
            && previous == Foreground::capture()
        {
            self.freeze_capture(Invocation::capture(), None, cx).await?;
            if let Some(freeze) = self.studio.pending.as_mut() {
                freeze.preset = Some(plan)
            }
        }
        Ok(())
    }
}
