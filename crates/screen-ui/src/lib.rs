//! One frozen client window per physical monitor. Coordinate conversion
//! happens once at the edge. A session is shared across all its clients.
mod tiles;
use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, Icon, h_flex, kbd::Kbd},
    prelude::FluentBuilder as _,
    *,
};
use lexift_capture::{Point as Physical, Rect};
use lexift_commands::{Catalog, Command, CommandId, Intent, RegistrationError};
use lexift_ui::{Appearance, Msg};
pub use tiles::Surface;

pub const OCR_TRANSLATE: CommandId = CommandId::new("ocr.translate");
pub fn register(catalog: &mut Catalog) -> Result<(), RegistrationError> {
    catalog.register(
        Command::new(
            OCR_TRANSLATE,
            "框选翻译",
            "Translate screen region",
            "scan-text",
            Intent::OpenWindow,
        )
        .with_aliases(&[
            "ocr",
            "recognize",
            "region translation",
            "translate screen",
            "屏幕翻译",
            "截图翻译",
            "kuangxuanfanyi",
            "kxfy",
            "文字识别",
        ]),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Submit(Rect),
    Cancel,
    CheckFocus,
    DisplayChanged,
}

#[derive(Default)]
pub struct Session {
    pressed: Option<Physical>,
    current: Option<Physical>,
    done: bool,
    active: bool,
}
impl EventEmitter<Event> for Session {}
impl Session {
    pub fn arm(&mut self) {
        self.active = true;
    }
    pub fn active(&self) -> bool {
        self.active && !self.done
    }
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.done {
            self.done = true;
            cx.emit(Event::Cancel);
        }
    }
    fn region(&self) -> Option<Rect> {
        let (a, b) = (self.pressed?, self.current?);
        let rect = Rect::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y));
        rect.valid().then_some(rect)
    }
    fn start(&mut self, point: Physical, cx: &mut Context<Self>) {
        if self.active() && self.pressed.is_none() {
            self.pressed = Some(point);
            self.current = Some(point);
            cx.notify();
        }
    }
    fn drag(&mut self, point: Physical, cx: &mut Context<Self>) {
        if self.active() && self.pressed.is_some() && self.current != Some(point) {
            self.current = Some(point);
            cx.notify();
        }
    }
    fn release(&mut self, point: Physical, cx: &mut Context<Self>) {
        if !self.active() || self.pressed.is_none() {
            return;
        }
        self.current = Some(point);
        if let Some(region) = self.region() {
            self.done = true;
            cx.emit(Event::Submit(region));
        } else {
            self.pressed = None;
            self.current = None;
        }
        cx.notify();
    }
}

fn physical(screen: Rect, scale: f32, point: Point<Pixels>) -> Physical {
    Physical {
        x: screen
            .left
            .saturating_add((point.x.as_f32() * scale).round() as i32),
        y: screen
            .top
            .saturating_add((point.y.as_f32() * scale).round() as i32),
    }
}

pub struct Screen {
    session: Entity<Session>,
    surface: Surface,
    focus: FocusHandle,
    hint: bool,
    _events: Vec<Subscription>,
}

impl Screen {
    pub fn new(
        session: Entity<Session>,
        surface: Surface,
        hint: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let watch = cx.observe(&session, |_, _, cx| cx.notify());
        let release = cx.on_release(|this, cx| this.surface.retire(cx));
        let activation = cx.observe_window_activation(window, |this, w, cx| {
            if !w.is_window_active() && this.session.read(cx).active() {
                this.session.update(cx, |_, cx| cx.emit(Event::CheckFocus));
            }
        });
        let changed = cx.observe_window_bounds(window, |this, window, cx| {
            if !this.session.read(cx).active() {
                return;
            }
            let scale = window.scale_factor();
            let size = window.viewport_size();
            let bounds = this.surface.bounds();
            if ((size.width.as_f32() * scale).round() as u32).abs_diff(bounds.width()) > 1
                || ((size.height.as_f32() * scale).round() as u32).abs_diff(bounds.height()) > 1
                || (this.surface.scale() - scale).abs() > 0.01
            {
                this.session
                    .update(cx, |_, cx| cx.emit(Event::DisplayChanged));
            }
        });
        Self {
            session,
            surface,
            focus,
            hint,
            _events: vec![watch, release, activation, changed],
        }
    }

    pub fn presented(&self) -> bool {
        self.surface.presented()
    }

    fn backing(&self, cx: &App) -> impl IntoElement + use<> {
        let surface = self.surface.clone();
        let screen = surface.bounds();
        let region = self.session.read(cx).region();
        let session = self.session.downgrade();
        let edge = cx.theme().primary;
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                surface.paint(bounds, window);
                let scale = window.scale_factor();
                let dip = |n: i32| px(n as f32 / scale);
                let local = |r: Rect| {
                    Bounds::new(
                        bounds.origin + point(dip(r.left - screen.left), dip(r.top - screen.top)),
                        size(px(r.width() as f32 / scale), px(r.height() as f32 / scale)),
                    )
                };
                for patch in shade(screen, region).into_iter().flatten() {
                    window.paint_quad(fill(local(patch), rgba(0x11112264)));
                }
                if let Some(selection) = region {
                    // Only the outer perimeter is stroked, including across seams.
                    let r = local(selection);
                    window.paint_quad(outline(r, edge, BorderStyle::Solid));
                }
                // Win32 keeps the initial client as capture owner, including after
                // a cross-screen move. Listen beyond the client's hit-test area.
                let moving = session.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() && event.pressed_button == Some(MouseButton::Left) {
                        let _ = moving.update(cx, |s, cx| {
                            s.drag(physical(screen, scale, event.position), cx)
                        });
                    }
                });
                let released = session.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        let _ = released.update(cx, |s, cx| {
                            s.release(physical(screen, scale, event.position), cx)
                        });
                    }
                });
                let _ = cx;
            },
        )
        .size_full()
    }
}

fn shade(screen: Rect, selection: Option<Rect>) -> [Option<Rect>; 4] {
    let Some(inside) = selection.and_then(|bounds| bounds.intersection(screen)) else {
        return [Some(screen), None, None, None];
    };
    [
        Rect::new(screen.left, screen.top, screen.right, inside.top),
        Rect::new(screen.left, inside.bottom, screen.right, screen.bottom),
        Rect::new(screen.left, inside.top, inside.left, inside.bottom),
        Rect::new(inside.right, inside.top, screen.right, inside.bottom),
    ]
    .map(|r| r.valid().then_some(r))
}

impl Render for Screen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = self.surface.bounds();
        let scale = window.scale_factor();
        let state = self.session.read(cx);
        let region = state.region();
        let waiting = self.hint && state.pressed.is_none();
        let show = state.current.is_some_and(|p| screen.contains(p));
        let lang = cx.global::<Appearance>().language();
        let title = lang.label(Msg::SelectToTranslate);
        let primary = cx.theme().primary;
        let background = cx.theme().popover;
        let text = cx.theme().popover_foreground;
        let border = cx.theme().border;
        let backing = self.backing(cx);
        div()
            .relative()
            .size_full()
            .id("region-screen")
            .accessibility_id("region-screen")
            .role(Role::Group)
            .aria_label(title)
            .track_focus(&self.focus)
            .cursor(CursorStyle::Crosshair)
            .overflow_hidden()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.session.update(cx, |session, cx| session.cancel(cx));
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| this.session.update(cx, |s, cx| s.cancel(cx))),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.session.update(cx, |s, cx| {
                        s.start(physical(screen, scale, event.position), cx)
                    })
                }),
            )
            .child(backing)
            .when(waiting, |root| {
                root.child(
                    h_flex().absolute().top_6().w_full().justify_center().child(
                        h_flex()
                            .id("region-hint")
                            .accessibility_id("region-hint")
                            .role(Role::Status)
                            .aria_label(title)
                            .bg(background)
                            .text_color(text)
                            .rounded_lg()
                            .shadow_lg()
                            .border_1()
                            .border_color(border)
                            .h_11()
                            .px_4()
                            .gap_3()
                            .text_sm()
                            .child(
                                Icon::default()
                                    .path(IconName::ScanText.path())
                                    .size_5()
                                    .text_color(primary),
                            )
                            .child(title)
                            .child(Kbd::label("Esc")),
                    ),
                )
            })
            .when_some(region.filter(|_| show), |root, r| {
                let label = format!("{} × {}", r.width(), r.height());
                let max_x = (window.viewport_size().width.as_f32() - 136.).max(4.);
                let x = ((r.left - screen.left) as f32 / scale).clamp(4., max_x);
                let top = (r.top - screen.top) as f32 / scale;
                let bottom = (r.bottom - screen.top) as f32 / scale;
                let y = if top > 38. {
                    top - 35.
                } else {
                    (bottom + 6.)
                        .min(window.viewport_size().height.as_f32() - 34.)
                        .max(4.)
                };
                root.child(
                    h_flex()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .id("region-dimensions")
                        .accessibility_id("region-dimensions")
                        .role(Role::Status)
                        .aria_label(label.clone())
                        .bg(background)
                        .text_color(text)
                        .rounded_md()
                        .shadow_md()
                        .px_2()
                        .h_7()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(label),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Physical, Rect, Session, physical, shade};
    use gpui_kit::{point, px};
    #[test]
    fn across_screens_rounds_at_the_originating_scale_even_outside_the_owner() {
        let r = Rect::new(-2560, -280, 0, 1160);
        assert_eq!(
            physical(r, 1.25, point(px(2100.8), px(240.))),
            Physical { x: 66, y: 20 }
        );
        assert_eq!(
            physical(r, 1.25, point(px(-0.8), px(0.))),
            Physical { x: -2561, y: -280 }
        );
    }
    #[test]
    fn reverse_drags_keep_half_open_physical_regions_and_a_click_has_no_area() {
        let state = Session {
            pressed: Some(Physical { x: 300, y: 480 }),
            current: Some(Physical { x: -180, y: 20 }),
            ..Default::default()
        };
        assert_eq!(state.region(), Some(Rect::new(-180, 20, 300, 480)));
        let click = Session {
            current: state.pressed,
            ..state
        };
        assert_eq!(click.region(), None);
    }
    #[test]
    fn dimming_never_double_paints_a_seam_or_selected_pixel() {
        let screen = Rect::new(-20, -10, 10, 9);
        for region in [
            Rect::new(-22, -2, 1, 5),
            Rect::new(8, 3, 20, 32),
            screen,
            Rect::new(34, 55, 57, 65),
        ] {
            let patches = shade(screen, Some(region));
            for x in -20..10 {
                for y in -10..9 {
                    let p = Physical { x, y };
                    assert_eq!(
                        patches.iter().flatten().filter(|r| r.contains(p)).count(),
                        usize::from(!region.contains(p))
                    );
                }
            }
        }
    }
}
