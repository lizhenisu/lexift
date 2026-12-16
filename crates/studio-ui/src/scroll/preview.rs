use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, Icon},
    prelude::FluentBuilder as _,
    *,
};
use lexift_capture::{Rect, long_capture::Preview};
use std::sync::Arc;

/// One non-interactive guide per physical screen. Paint disjoint quads to
/// avoid extra translucency at the corners, even across two different DPIs.
pub struct Guide {
    display: Rect,
    region: Rect,
}
impl Guide {
    pub fn new(display: Rect, region: Rect) -> Self {
        Self { display, region }
    }
    pub fn move_to(&mut self, region: Rect, cx: &mut Context<Self>) {
        if self.region != region {
            self.region = region;
            cx.notify();
        }
    }
}
impl Render for Guide {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let r = self.region;
        let d = self.display;
        let color = cx.theme().primary;
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                let space = crate::scene::Space { bounds: d, scale };
                let shade = rgba(0x18142a51);
                let Some(part) = d.intersection(r) else {
                    w.paint_quad(fill(space.area(d), shade));
                    return;
                };
                for strip in [
                    Rect::new(d.left, d.top, d.right, part.top),
                    Rect::new(d.left, part.bottom, d.right, d.bottom),
                    Rect::new(d.left, part.top, part.left, part.bottom),
                    Rect::new(part.right, part.top, d.right, part.bottom),
                ]
                .into_iter()
                .filter(|r| r.valid())
                {
                    w.paint_quad(fill(space.area(strip), shade));
                }
                let edge = (2. * scale).round() as i32;
                for edge in [
                    Rect::new(r.left - edge, r.top - edge, r.right + edge, r.top),
                    Rect::new(r.left - edge, r.bottom, r.right + edge, r.bottom + edge),
                    Rect::new(r.left - edge, r.top, r.left, r.bottom),
                    Rect::new(r.right, r.top, r.right + edge, r.bottom),
                ] {
                    if let Some(local) = d.intersection(edge) {
                        w.paint_quad(fill(space.area(local), color));
                    }
                }
            },
        )
        .size_full()
    }
}

pub struct Thumbnail {
    bitmap: Arc<RenderImage>,
    extent: Rect,
    visible: Rect,
    current: Rect,
    size: [u32; 2],
}
impl Thumbnail {
    /// The stitcher supplies a bounded preview, never the entire long image.
    /// Swizzle on the capture worker before sending to the presentation thread.
    pub fn prepare(preview: Preview) -> Option<Self> {
        let mut view = Arc::unwrap_or_clone(preview.image);
        let (w, h) = (view.bounds.width(), view.bounds.height());
        if w == 0 || h == 0 || w > 2048 || h > 2048 || !preview.visible.valid() {
            return None;
        }
        for pixel in view.pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let image = image::RgbaImage::from_raw(w, h, view.pixels)?;
        Some(Self {
            bitmap: Arc::new(RenderImage::new([image::Frame::new(image)])),
            extent: preview.extent,
            visible: preview.visible,
            current: preview.current,
            size: [w, h],
        })
    }
    pub fn size(&self) -> [u32; 2] {
        self.size
    }
}

pub struct Miniature {
    frame: Option<Thumbnail>,
    _release: Subscription,
}
impl Miniature {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let release = cx.on_release(|this, cx| this.retire(cx));
        Self {
            frame: None,
            _release: release,
        }
    }
    fn retire(&mut self, cx: &mut App) {
        if let Some(frame) = self.frame.take() {
            cx.drop_image(frame.bitmap, None);
        }
    }
    pub fn replace(&mut self, frame: Option<Thumbnail>, cx: &mut Context<Self>) {
        self.retire(cx);
        self.frame = frame;
        cx.notify();
    }
}

fn omission(name: IconName, cx: &App) -> Div {
    div()
        .absolute()
        .size_5()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(cx.theme().popover)
        .text_color(cx.theme().popover_foreground)
        .border_1()
        .border_color(cx.theme().border)
        .child(Icon::default().path(name.path()).size_3())
}

impl Render for Miniature {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(frame) = &self.frame else {
            return div();
        };
        let r = frame.visible;
        let e = frame.extent;
        let status = frame.current.intersection(r);
        let x = |n: i32| relative(n as f32 / r.width() as f32);
        let y = |n: i32| relative(n as f32 / r.height() as f32);
        div()
            .size_full()
            .overflow_hidden()
            .rounded_md()
            .bg(cx.theme().popover)
            .border_2()
            .border_color(cx.theme().popover)
            .child(
                div()
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .child(
                        img(frame.bitmap.clone())
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    )
                    .when_some(status, |view, current| {
                        view.child(
                            div()
                                .absolute()
                                .left(x(current.left - r.left))
                                .right(x(r.right - current.right))
                                .top(y(current.top - r.top))
                                .bottom(y(r.bottom - current.bottom))
                                .border_2()
                                .border_color(cx.theme().success),
                        )
                    })
                    .when(e.top < r.top, |view| {
                        view.child(omission(IconName::ChevronUp, cx).top_1().left_1())
                    })
                    .when(e.bottom > r.bottom, |view| {
                        view.child(omission(IconName::ChevronDown, cx).bottom_1().left_1())
                    })
                    .when(e.left < r.left, |view| {
                        view.child(omission(IconName::ChevronLeft, cx).left_1().top_1())
                    })
                    .when(e.right > r.right, |view| {
                        view.child(omission(IconName::ChevronRight, cx).right_1().top_1())
                    }),
            )
    }
}
