//! Two transparent surfaces share one recording copy of the annotation
//! document. Both windows are excluded. The protected video stream owns
//! compositing and the display consumes only its transparent ink tiles.
use super::*;
use controls::{child, draw, exclude, floating, token, visible};
mod input;
use input::Plane;
use std::{cell::Cell, rc::Rc};

pub(super) struct Overlay {
    pub drawing: bool,
    pub(super) tracking: live::Tracking,
    canvas: Entity<Canvas>,
    pub ink: Handle,
    plane: Handle,
    tools: Handle,
    demand: Rc<Cell<Option<u64>>>,
    #[cfg(all(windows, feature = "recording-images"))]
    desktop_ink: bool,
    #[cfg(all(windows, feature = "recording-images"))]
    pub(super) switches: [u64; 3],
    #[cfg(all(windows, feature = "recording-images"))]
    pub(super) rejection: Option<proof::ink::Rejection>,
}
impl Overlay {
    // An isolated recording-images test may count opaque pixels only for
    // this known document. Reject source-derived effects and pending drafts.
    #[cfg(all(windows, feature = "recording-images"))]
    pub(super) fn fixture_text(&self, cx: &AsyncApp) -> Option<bool> {
        use lexift_annotation::{Extra, Kind};
        if self.desktop_ink {
            return None;
        }
        cx.update(|cx| {
            let canvas = self.canvas.read(cx);
            let editor = canvas.editor();
            let session = editor.session();
            if editor.has_draft()
                || canvas.text_editing()
                || session.watermark.is_some()
                || session.image_cursor.is_some()
                || session.objects.len() > 3
            {
                return None;
            }
            let mut strokes = 0;
            let mut text = false;
            for object in &session.objects {
                match (&object.kind, &object.extra) {
                    (Kind::Pencil, Extra::None) if strokes < 2 && !text => strokes += 1,
                    (Kind::Text, Extra::Text(t)) if !text && t.content == "LX 42 受控" => {
                        text = true
                    }
                    _ => return None,
                }
            }
            (strokes > 0).then_some(text)
        })
    }
    pub fn close(self, cx: &mut AsyncApp) {
        for window in [self.tools, self.plane, self.ink] {
            remove(Some(window), cx);
        }
    }
    pub fn lost(&self, cx: &AsyncApp) -> bool {
        cx.update(|cx| {
            [self.ink, self.plane, self.tools]
                .iter()
                .any(|h| h.read(cx).is_err())
        })
    }
    pub fn excluded(&self, cx: &mut AsyncApp) -> anyhow::Result<Vec<WindowToken>> {
        Ok(vec![
            token(self.ink, cx)?,
            token(self.plane, cx)?,
            token(self.tools, cx)?,
        ])
    }
    pub fn revision(&self, cx: &AsyncApp) -> u64 {
        cx.update(|cx| self.canvas.read(cx).revision())
    }
    pub fn current(&self, cx: &mut AsyncApp) -> bool {
        let target = self.revision(cx);
        let current = child::<AnnotationView>(self.ink, cx)
            .is_ok_and(|v| cx.update(|cx| v.read(cx).revision() == Some(target)));
        self.demand.set((!current).then_some(target));
        current
    }
    pub fn busy(&self, cx: &mut AsyncApp) -> bool {
        self.tools
            .update(cx, |root, _, cx| {
                root.view()
                    .clone()
                    .downcast::<Tools>()
                    .is_ok_and(|t| t.read(cx).busy(cx))
                    || self.canvas.read(cx).dragging()
            })
            .unwrap_or(true)
    }
    pub fn typing(&self, cx: &mut AsyncApp) -> bool {
        self.tools
            .update(cx, |root, _, cx| {
                root.view()
                    .clone()
                    .downcast::<Tools>()
                    .is_ok_and(|t| t.read(cx).input_active(cx))
                    || self.canvas.read(cx).text_editing()
            })
            .unwrap_or(true)
    }
    pub fn commit(&self, cx: &mut AsyncApp) -> bool {
        if self.busy(cx) {
            return false;
        }
        let ok = self
            .tools
            .update(cx, |root, w, cx| {
                root.view()
                    .clone()
                    .downcast::<Tools>()
                    .is_ok_and(|t| t.update(cx, |t, cx| t.commit_for_recording(w, cx)))
            })
            .unwrap_or(false);
        if !ok {
            return false;
        }
        let ok = self
            .plane
            .update(cx, |root, _, cx| {
                root.view().clone().downcast::<Plane>().is_ok_and(|p| {
                    p.read(cx)
                        .controls
                        .clone()
                        .update(cx, |v, cx| v.commit_input(cx))
                })
            })
            .unwrap_or(false);
        if !ok {
            return false;
        }
        self.canvas.update(cx, |doc, cx| {
            doc.finish_polyline(cx);
            !doc.editor().has_draft()
        })
    }
    pub async fn set_drawing(
        &mut self,
        value: bool,
        recorder: &Recorder,
        owner: Option<Identity>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.drawing == value {
            return Ok(());
        }
        recorder
            .update_exclusions(owner.ok_or(Error::Stale)?, async {
                self.apply_drawing(value, cx)?;
                // Changing WS_EX_LAYERED or hiding a tool can reset WDA. Frame
                // admission stays closed through both the style change and the
                // compositor fence. A failed recheck never reopens the old pool.
                controls::present(self.plane, cx).await?;
                for handle in [self.ink, self.plane, self.tools] {
                    anyhow::ensure!(
                        handle.update(cx, |_, w, _| NativeWindow::from_window(w)
                            .is_ok_and(|n| n.excluded_from_capture()))?,
                        "recording overlay capture exclusion lost"
                    );
                }
                #[cfg(all(windows, feature = "recording-images"))]
                if !value && let Some(rejection) = self.rejection.take() {
                    // Real WDA stays enabled. Inject denial only after both
                    // HWNDs have passed the real compositor and native checks.
                    rejection.confirm(self.switches, cx).await;
                    return Err(Error::PermissionDenied.into());
                }
                Ok::<(), anyhow::Error>(())
            })
            .await?;
        self.drawing = value;
        Ok(())
    }
    fn apply_drawing(&mut self, value: bool, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let plane = child::<Plane>(self.plane, cx)?;
        plane.update(cx, |p, cx| {
            p.active = value;
            cx.notify();
        });
        draw(self.plane, cx)?;
        self.plane.update(cx, |_, w, _| {
            let native = NativeWindow::from_window(w)?;
            native.set_passthrough(!value)?;
            #[cfg(all(windows, feature = "recording-images"))]
            {
                self.switches[0] += 1;
                self.switches[1] += u64::from(!native.excluded_from_capture());
            }
            native.set_capture_exclusion(true)
        })??;
        visible(self.tools, value, cx)?;
        #[cfg(all(windows, feature = "recording-images"))]
        {
            self.switches[2] += self.tools.update(cx, |_, w, _| {
                u64::from(!NativeWindow::from_window(w).is_ok_and(|n| n.excluded_from_capture()))
            })?;
        }
        // Windows can clear WDA_EXCLUDEFROMCAPTURE when hiding a layered
        // HWND. Reassert it across both transitions. The backend still
        // verifies every exclusion before authorizing a new WGC segment.
        exclude(self.tools, cx)?;
        if value {
            self.tools.update(cx, |_, w, _| {
                NativeWindow::from_window(w)?.set_topmost(true)
            })??;
        }
        Ok(())
    }
    pub(super) fn keep_tools_reachable(
        &self,
        toolbar: Handle,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.drawing
            && self.plane.update(cx, |_, w, _| {
                NativeWindow::from_window(w).is_ok_and(|n| n.is_foreground())
            })?
        {
            for handle in [self.tools, toolbar] {
                handle.update(cx, |_, w, _| {
                    NativeWindow::from_window(w)?.set_topmost(true)
                })??;
            }
        }
        Ok(())
    }
    fn adjust(
        monitor: Monitor,
        event: ToolEvent,
        w: &mut Window,
        cx: &mut App,
    ) -> std::io::Result<()> {
        let n = NativeWindow::from_window(w)?;
        let b = n.bounds()?;
        let work = monitor.work_area();
        let scale = n.dpi()? as f32 / 96.;
        let px = |n: Pixels| (scale * n.as_f32()).round() as i32;
        let (x, y, width, height) = match event {
            ToolEvent::MoveBy(p) => (b.x() + px(p.x), b.y() + px(p.y), b.width(), b.height()),
            ToolEvent::Resized(s) => (b.x(), b.y(), px(s.width), px(s.height)),
            ToolEvent::Action(_) => return Ok(()),
        };
        let w2 = width.min(work.width());
        let h2 = height.min(work.height());
        let left = x.clamp(work.x(), work.x() + work.width() - w2);
        let top = y.clamp(work.y(), work.y() + work.height() - h2);
        surface::place(w, cx, Rect::new(left, top, w2, h2))
    }
}

impl Session {
    pub(super) async fn mount_overlay(
        &mut self,
        scene: studio::RecordingScene,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let studio::RecordingScene {
            frozen,
            mut marks,
            desktop,
        } = scene;
        #[cfg(all(windows, feature = "recording-images"))]
        let desktop_ink = desktop.is_some();
        let desktop_document = desktop.as_ref().map(|ink| ink.document());
        let title = surface::Title::new("录制标注", "Recording annotations");
        let region = self.state.source;
        let bounds = placement::native(region);
        let monitor = self.monitor;
        let scale = monitor.dpi() as f32 / 96.;
        marks.image_mask = None;
        marks.selected = None;
        let canvas = cx.new(|cx| {
            let mut editor = Canvas::new(vec![(region, scale)], Host::Recording, cx);
            editor.restore(marks, cx);
            editor.replace_source(Some(frozen), cx);
            editor
        });
        let mut mounted = Vec::with_capacity(3);
        let result = async {
            let ink_canvas = canvas.clone();
            let demand = Rc::new(Cell::new(None));
            let subscribed = demand.clone();
            let tx = self.send.clone();
            let ink = surface::prepare(
                cx,
                WindowRole::Overlay,
                title,
                bounds,
                floating(),
                move |w, cx| {
                    windows::sync_appearance(w, cx);
                    let view = cx.new(|cx| {
                        let mut ink = AnnotationView::new(ink_canvas, region, w, cx);
                        ink.set_recording_layer(RecordingLayer::Ink, cx);
                        ink.set_scale(scale, cx);
                        if let Some(ink_layer) = desktop {
                            ink.set_desktop_ink(ink_layer, cx);
                        }
                        ink
                    });
                    w.subscribe(&view, cx, move |_, event: &ViewEvent, _, _| {
                        let (rev, ok) = match *event {
                            ViewEvent::Ready { revision } => (revision, true),
                            ViewEvent::Failed { revision }
                            | ViewEvent::FrameRequired { revision } => (revision, false),
                        };
                        if !ok || subscribed.get() == Some(rev) {
                            let _ = tx.try_send(Message::Content(rev, ok));
                        }
                    })
                    .detach();
                    view
                },
            )
            .await?;
            mounted.push(ink);
            ink.update(cx, |_, w, _| {
                NativeWindow::from_window(w)?.set_passthrough(true)
            })??;
            exclude(ink, cx)?;
            draw(ink, cx)?;
            let plane_canvas = canvas.clone();
            let tx = self.send.clone();
            let plane = surface::prepare(
                cx,
                WindowRole::Overlay,
                title,
                bounds,
                floating(),
                move |w, cx| {
                    windows::sync_appearance(w, cx);
                    controls::abort_on_close(w, cx, tx.clone());
                    cx.new(|cx| Plane::new(plane_canvas, region, scale, tx, w, cx))
                },
            )
            .await?;
            mounted.push(plane);
            plane.update(cx, |_, w, _| {
                NativeWindow::from_window(w)?.set_passthrough(true)
            })??;
            exclude(plane, cx)?;
            draw(plane, cx)?;
            let actions = canvas.clone();
            let tx = self.send.clone();
            let area = placement::toolbar(monitor, region, 760, 56, true);
            let tools = surface::prepare(
                cx,
                WindowRole::Overlay,
                title,
                area,
                floating(),
                move |w, cx| {
                    windows::sync_appearance(w, cx);
                    let tools = cx.new(|cx| {
                        let mut panel = Tools::new(actions, w, cx);
                        panel.set_max_width(
                            (monitor.work_area().width() as f32 / scale - 12.).min(860.),
                            cx,
                        );
                        panel
                    });
                    tools.focus_handle(cx).focus(w, cx);
                    let close = tx.clone();
                    w.on_window_should_close(cx, move |_, _| {
                        let _ = close.try_send(Message::Toolbar(bar::ToolbarEvent::Drawing(false)));
                        false
                    });
                    w.subscribe(&tools, cx, move |_, e: &ToolEvent, w, cx| {
                        if Overlay::adjust(monitor, *e, w, cx).is_err() {
                            let _ = tx.try_send(Message::Lost);
                        }
                    })
                    .detach();
                    tools
                },
            )
            .await?;
            mounted.push(tools);
            exclude(tools, cx)?;
            let toolbar = child::<Tools>(tools, cx)?;
            let preferred = cx.update(|cx| toolbar.read(cx).preferred_size());
            let area = placement::toolbar(
                monitor,
                region,
                preferred.width.as_f32().ceil() as i32,
                preferred.height.as_f32().ceil() as i32,
                true,
            );
            tools.update(cx, |_, w, cx| surface::place(w, cx, area))??;
            draw(tools, cx)?;
            visible(ink, true, cx)?;
            visible(plane, true, cx)?;
            let tracking = live::Tracking::attach(self, &canvas, ink, desktop_document, cx)?;
            Ok::<Overlay, anyhow::Error>(Overlay {
                tracking,
                drawing: false,
                #[cfg(all(windows, feature = "recording-images"))]
                desktop_ink,
                #[cfg(all(windows, feature = "recording-images"))]
                switches: [0; 3],
                #[cfg(all(windows, feature = "recording-images"))]
                rejection: None,
                canvas,
                ink,
                plane,
                tools,
                demand,
            })
        }
        .await;
        if result.is_err() {
            for h in mounted {
                remove(Some(h), cx);
            }
        }
        self.overlay = Some(result?);
        Ok(())
    }
}
