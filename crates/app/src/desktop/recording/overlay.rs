//! Two transparent surfaces share one recording copy of the annotation
//! document. Clean ink participates in capture. Input, edit handles and the
//! bounds indicator belong to the capture-excluded upper surface.
use super::*;
use controls::{child, draw, exclude, floating, language, token, visible};
mod input;
use input::Plane;
use std::{cell::Cell, rc::Rc};

pub(super) struct Overlay {
    pub drawing: bool,
    canvas: Entity<Canvas>,
    pub ink: Handle,
    plane: Handle,
    tools: Handle,
    demand: Rc<Cell<Option<u64>>>,
}
impl Overlay {
    // An isolated recording-images test may count opaque pixels only for
    // this known document. Reject source-derived effects and pending drafts.
    #[cfg(all(windows, feature = "recording-images"))]
    pub(super) fn fixture_text(&self, cx: &AsyncApp) -> Option<bool> {
        use lexift_annotation::{Extra, Kind};
        if self.drawing {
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
        Ok(vec![token(self.plane, cx)?, token(self.tools, cx)?])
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
    pub fn set_drawing(&mut self, value: bool, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if self.drawing == value {
            return Ok(());
        }
        let plane = child::<Plane>(self.plane, cx)?;
        plane.update(cx, |p, cx| {
            p.active = value;
            cx.notify();
        });
        draw(self.plane, cx)?;
        self.plane.update(cx, |_, w, _| {
            let native = NativeWindow::from_window(w)?;
            native.set_passthrough(!value)?;
            native.set_capture_exclusion(true)
        })??;
        visible(self.tools, value, cx)?;
        // Windows can clear WDA_EXCLUDEFROMCAPTURE when hiding a layered
        // HWND. Reassert it across both transitions. The backend still
        // verifies every exclusion before authorizing a new WGC segment.
        exclude(self.tools, cx)?;
        if value {
            self.tools.update(cx, |_, w, _| {
                NativeWindow::from_window(w)?.set_topmost(true)
            })??;
        }
        self.drawing = value;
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
        frozen: lexift_capture::Frozen,
        mut marks: lexift_annotation::Session,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let title = language(cx).text("录制标注", "Recording annotations");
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
            Ok::<Overlay, anyhow::Error>(Overlay {
                drawing: false,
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
