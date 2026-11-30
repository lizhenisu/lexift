//! Color drafts belong to the presented selection and its source canvas.
use super::*;
use crate::AnnotationChoiceWindow;
use crate::bridge::{PopupPointerInput, dispatch_pointer_input};
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    generation: u64,
    session: u64,
    canvas: u64,
    token: u64,
    target: usize,
    anchor: Rect,
}

type Dismissal = Rc<dyn Fn(&slint::Window, bool) -> bool>;
type CancelInput = Rc<dyn Fn(&slint::Window) -> bool>;

pub(super) struct Popup {
    window: AnnotationChoiceWindow,
    request: Request,
    origin: focus::Origin,
    input: Rc<window::InputWork>,
    preparation: slint::Timer,
    placed: Cell<bool>,
    dismissal: Dismissal,
    cancel_input: CancelInput,
}

impl Drop for Popup {
    fn drop(&mut self) {
        self.input.retire();
        self.preparation.stop();
        (self.dismissal)(self.window.window(), false);
        (self.cancel_input)(self.window.window());
        let _ = self.window.hide();
    }
}

pub(in crate::annotation) fn busy() -> bool {
    FLOW.with(|f| f.borrow().rounding.style.picker.is_some())
}

pub(in crate::annotation) fn exclusion(
    r: &Registry,
) -> Option<lexift_core::ports::magnifier::WindowToken> {
    FLOW.with(|f| {
        let f = f.try_borrow().ok()?;
        let popup = f.rounding.style.picker.as_ref()?;
        (r.lifecycle.annotation_window_token)(popup.window.window())
    })
}

pub(in crate::annotation) fn close(r: &mut Registry) -> bool {
    let popup = FLOW.with(|f| f.borrow_mut().rounding.style.picker.take());
    if popup.is_none() {
        return false;
    }
    drop(popup);
    r.queue_render();
    true
}

pub(in crate::annotation) fn open(r: &mut Registry, canvas: u64, target: usize, anchor: Rect) {
    let Some((session, rgb)) = FLOW.with(|f| {
        let f = f.borrow();
        let s = &f.rounding.style;
        (s.open && s.picker.is_none() && f.state.phase == ScreenshotPhase::Editing)
            .then(|| (f.state.session, s.colors[target]))
    }) else {
        return;
    };
    let request = Request {
        generation: r.generation,
        session,
        canvas,
        target,
        anchor,
        token: window::next_revision(),
    };
    let Ok(component) =
        crate::screen_interaction::create(&r.lifecycle, AnnotationChoiceWindow::new)
    else {
        return;
    };
    crate::theme::apply(&component);
    component.set_color_mode(true);
    component.set_color_actions(true);
    choice::set_color_controls(&component, color::Hsv::from_rgb(rgb), true);
    let input = window::InputWork::new();
    let weak = component.as_weak();
    component.on_hsv_edited(move |hue, saturation, value| {
        if let Some(c) = weak.upgrade() {
            choice::set_color_controls(
                &c,
                color::Hsv {
                    hue,
                    saturation,
                    value,
                },
                true,
            );
        }
    });
    let weak = component.as_weak();
    let work = input.clone();
    component.on_hex_edited(move |s, accepted| {
        let Some(c) = weak.upgrade() else { return };
        if let Some(rgb) = color::parse_hex(&s) {
            choice::set_color_controls(&c, color::Hsv::from_rgb(rgb), false);
            if accepted {
                work.post(move || finish(request, Some(rgb), true));
            }
        } else {
            c.set_invalid(true);
        }
    });
    let work = input.clone();
    component.on_cancel(move || work.post(move || finish(request, None, true)));
    let work = input.clone();
    component.window().on_close_requested(move || {
        work.post(move || finish(request, None, true));
        slint::CloseRequestResponse::KeepWindowShown
    });
    FLOW.with(|f| {
        f.borrow_mut().rounding.style.picker = Some(Popup {
            window: component,
            request,
            origin: focus_origin(&r.lifecycle),
            input: input.clone(),
            preparation: Default::default(),
            placed: Default::default(),
            dismissal: r.lifecycle.set_popup_dismissal.clone(),
            cancel_input: r.lifecycle.cancel_window_interaction.clone(),
        });
    });
    input.post(move || show(request, 0));
}

fn valid(r: &Registry, q: Request) -> bool {
    r.generation == q.generation && r.screenshot.as_ref().is_some_and(|e| e.id == q.session)
}

fn show(q: Request, attempt: u8) {
    REGISTRY.with(|s| {
        let mut slot = s.borrow_mut();
        let Some(r) = slot.as_mut().filter(|r| valid(r, q)) else {
            return;
        };
        let mut shown = None;
        let mut failed = false;
        FLOW.with(|f| {
            let f = f.borrow();
            let Some(p) = f.rounding.style.picker.as_ref().filter(|p| p.request == q) else {
                return;
            };
            let Some(layer) = r
                .canvas_state
                .canvases
                .iter()
                .find(|c| c.revision() == q.canvas)
            else {
                failed = true;
                return;
            };
            let w = p.window.window();
            let pass = (r.prepare)(w);
            let mut ready = false;
            if pass == PassiveWindowPreparation::Ready
                && let Some(area) = (r.lifecycle.popup_work_area)(Point {
                    x: q.anchor.left,
                    y: q.anchor.top,
                })
            {
                let scale = layer.scale();
                let width = ((320. * scale).round() as i32)
                    .min(area.right - area.left)
                    .max(1);
                let height = ((p.window.get_menu_height() * scale).round() as i32)
                    .min(area.bottom - area.top)
                    .max(1);
                let point = placement::place_popup(
                    Point {
                        x: q.anchor.left,
                        y: q.anchor.bottom,
                    },
                    width as u32,
                    height as u32,
                    area,
                    (8. * scale).round() as i32,
                    (8. * scale).round() as i32,
                )
                .position;
                w.set_position(slint::PhysicalPosition::new(point.x, point.y));
                w.set_size(slint::PhysicalSize::new(width as u32, height as u32));
                ready = (r.lifecycle.configure_menu_window)(w)
                    && (r.lifecycle.attach_tool_window)(w, layer.window.window());
            }
            if ready && p.placed.replace(true) {
                let work = p.input.clone();
                let weak = p.window.as_weak();
                let sink = p.input.pointer_sink(move |event| {
                    let weak = weak.clone();
                    work.post(move || match event {
                        PopupPointerInput::DismissRequested { cause } => {
                            finish(q, None, cause == PopupDismissCause::Escape)
                        }
                        input => {
                            if let Some(w) = weak.upgrade() {
                                dispatch_pointer_input(w.window(), input);
                            }
                        }
                    });
                });
                if p.window.show().is_ok()
                    && (r.lifecycle.configure_menu_window)(w)
                    && (r.lifecycle.complete_passive_window_show)(w, sink)
                    && (r.lifecycle.set_popup_dismissal)(w, true)
                {
                    // Capture ownership is checked outside the Flow borrow below.
                    shown = Some((p.origin, p.window.clone_strong()));
                    return;
                }
            } else if pass != PassiveWindowPreparation::Failed && attempt < 20 {
                p.preparation.start(
                    slint::TimerMode::SingleShot,
                    Duration::from_millis(16),
                    move || show(q, attempt + 1),
                );
                return;
            }
            failed = true;
        });
        if failed {
            close(r);
        } else if let Some((origin, component)) = shown
            && permits_focus_activation(r, origin)
        {
            (r.lifecycle.activate_user_requested_window)(component.window());
        }
    });
}

fn finish(q: Request, rgb: Option<[u8; 3]>, restore: bool) {
    let target = REGISTRY.with(|s| {
        let mut slot = s.borrow_mut();
        let r = slot.as_mut().filter(|r| valid(r, q))?;
        let popup = FLOW.with(|f| {
            let mut f = f.borrow_mut();
            let state = &mut f.rounding.style;
            if state.picker.as_ref()?.request != q {
                return None;
            }
            if let Some(rgb) = rgb {
                state.colors[q.target] = rgb;
                state.selected = q.target;
            }
            state.picker.take()
        })?;
        let foreground = r
            .lifecycle
            .annotation_foreground
            .as_ref()
            .and_then(|query| query());
        let owns = foreground.is_some()
            && (r.lifecycle.annotation_window_token)(popup.window.window()) == foreground;
        drop(popup);
        r.queue_render();
        restore.then_some(owns).filter(|&yes| yes)?;
        let owner = r
            .canvas_state
            .canvases
            .iter()
            .find(|c| c.revision() == q.canvas)?;
        Some((
            owner.window.clone_strong(),
            r.lifecycle.activate_user_requested_window,
        ))
    });
    if let Some((owner, activate)) = target {
        activate(owner.window());
    }
    if rgb.is_some() {
        super::remember(false);
    }
}
