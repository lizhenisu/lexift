//! Explicit management of user-created pins. IDs are allocated by one host,
//! so a text and an image pin can never share an operation identity.
use super::*;
use gpui_kit::{
    FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, ObjectFit, ParentElement as _,
    Render, RenderImage, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, TestSupportExt as _,
    assets::IconName as I,
    component::{
        ActiveTheme as _, Disableable as _, Icon,
        button::{Button, ButtonVariants as _},
        h_flex,
        scroll::ScrollableElement as _,
        v_flex,
    },
    div, img,
    prelude::FluentBuilder as _,
    px,
};

pub struct PinRow {
    pub id: u64,
    pub hidden: bool,
    pub blocked: bool,
    pub passthrough: bool,
    pub live: bool,
    pub pinned: bool,
    detail: String,
    preview: Option<Arc<RenderImage>>,
    text: bool,
}
impl PinRow {
    pub fn image(id: u64, owner: &PictureEditor, state: PinState) -> Self {
        let [w, h] = owner.live_size().unwrap_or_else(|| owner.document().size());
        Self {
            id,
            hidden: state.hidden,
            blocked: state.capture_hidden || owner.editing() || owner.busy(),
            live: owner.is_live(),
            pinned: state.topmost,
            passthrough: state.policy.passthrough,
            detail: format!("{w} × {h} px"),
            text: false,
            preview: owner
                .frame_for_paint()
                .and_then(|bitmap| thumbnail(bitmap))
                .or_else(|| owner.installed.as_ref().and_then(|f| thumbnail(&f.bitmap))),
        }
    }
    pub fn text(id: u64, detail: String, hidden: bool, pinned: bool) -> Self {
        Self {
            id,
            detail,
            hidden,
            pinned,
            blocked: false,
            live: false,
            passthrough: false,
            text: true,
            preview: None,
        }
    }
}
/// Downsample the already displayed BGRA frame, at most 6,144 lookups per row.
/// The manager never re-renders a document or pins a full resolution surface.
fn thumbnail(image: &RenderImage) -> Option<Arc<RenderImage>> {
    let size = image.size(0);
    let (w, h) = (usize::from(size.width), usize::from(size.height));
    if w == 0 || h == 0 {
        return None;
    }
    let rgba = image.as_bytes(0)?;
    let scale = (96. / w as f64).min(64. / h as f64).min(1.);
    let [width, height] = [w, h].map(|n| (n as f64 * scale).round().max(1.) as usize);
    let mut buf = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        let py = (2 * y + 1) * h / (height * 2);
        for x in 0..width {
            let px = (2 * x + 1) * w / (width * 2);
            let offset = (py * w + px) * 4;
            buf.extend_from_slice(rgba.get(offset..offset + 4)?);
        }
    }
    let image = image::RgbaImage::from_raw(width as u32, height as u32, buf)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(image)])))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manage {
    Dismiss,
    Visibility(u64, bool),
    Locate(u64),
    Recover(u64),
    Close(u64, bool),
}
pub struct PinManager {
    rows: Vec<PinRow>,
    focus: FocusHandle,
    selected: Option<u64>,
    confirming: Option<u64>,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}
/// At 125% a row is 77.5 device pixels. Keep every hit target at the same
/// integral height and spread the half-pixel remainder over successive gaps.
/// Rounding each track independently would drift by a pixel every two rows.
pub(crate) fn row_metrics(index: usize, last: bool, scale: f32) -> (f32, f32) {
    let scale = scale.max(0.25);
    let top = |i: usize| (66. * i as f32 * scale).round();
    let height = (62. * scale).round();
    let gap = if last {
        0.
    } else {
        (top(index + 1) - top(index) - height).max(0.)
    };
    (height / scale, gap / scale)
}
impl Focusable for PinManager {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl EventEmitter<Manage> for PinManager {}
impl PinManager {
    /// Limit the initial list to complete rows. Extra entries are reached
    /// with the same scroll handle used by Home/End and keyboard navigation.
    pub fn preferred_height(count: usize) -> i32 {
        let rows = count.min(7) as i32;
        // Header, two borders, vertical padding, rows and inter-row gaps.
        (48 + 2 + 16 + rows * 62 + (rows - 1).max(0) * 4).max(154)
    }

    pub fn new(rows: Vec<PinRow>, cx: &mut Context<Self>) -> Self {
        let appearance = cx.observe_global::<Appearance>(|_, cx| cx.notify());
        let release = cx.on_release(|this, cx| this.release_images(cx));
        Self {
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            selected: rows.first().map(|r| r.id),
            confirming: None,
            rows,
            _subscriptions: vec![appearance, release],
        }
    }
    fn release_images(&mut self, cx: &mut App) {
        for row in &mut self.rows {
            if let Some(icon) = row.preview.take() {
                cx.drop_image(icon, None);
            }
        }
    }
    pub fn update_rows(&mut self, rows: Vec<PinRow>, cx: &mut Context<Self>) {
        let at = self.index();
        self.release_images(cx);
        self.rows = rows;
        if !self.rows.iter().any(|r| Some(r.id) == self.selected) {
            self.selected = self
                .rows
                .get(at.min(self.rows.len().saturating_sub(1)))
                .map(|r| r.id);
        }
        if !self
            .rows
            .iter()
            .any(|r| r.live && Some(r.id) == self.confirming)
        {
            self.confirming = None;
        }
        cx.notify();
    }
    fn index(&self) -> usize {
        self.rows
            .iter()
            .position(|r| Some(r.id) == self.selected)
            .unwrap_or(0)
    }
    fn request(&mut self, command: Manage, cx: &mut Context<Self>) {
        if let Manage::Close(id, false) = command
            && self.rows.iter().any(|r| r.id == id && r.live)
        {
            self.confirming = Some(id);
            cx.notify();
            return;
        }
        if let Manage::Visibility(id, _)
        | Manage::Locate(id)
        | Manage::Recover(id)
        | Manage::Close(id, _) = command
        {
            self.selected = Some(id);
        }
        self.confirming = None;
        cx.emit(command);
        cx.notify();
    }
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if let Some(id) = self.confirming {
            match key {
                "escape" => {
                    self.confirming = None;
                    cx.notify();
                }
                "enter" => self.request(Manage::Close(id, true), cx),
                _ => return,
            }
        } else if key == "escape" {
            self.request(Manage::Dismiss, cx);
        } else if let Some(row) = self.rows.get(self.index()) {
            let id = row.id;
            match key {
                "home" | "end" | "up" | "down" => {
                    let max = self.rows.len() - 1;
                    let i = match key {
                        "home" => 0,
                        "end" => max,
                        "up" => self.index().saturating_sub(1),
                        _ => max.min(self.index() + 1),
                    };
                    self.selected = Some(self.rows[i].id);
                    if i == 0 {
                        self.scroll.set_offset(Default::default());
                    } else if i == max {
                        self.scroll.scroll_to_bottom();
                    } else {
                        self.scroll.scroll_to_item(i);
                    }
                    cx.notify();
                }
                "enter" if !row.blocked => self.request(Manage::Locate(id), cx),
                "space" if !row.blocked => self.request(Manage::Visibility(id, !row.hidden), cx),
                "delete" if !row.blocked => self.request(Manage::Close(id, false), cx),
                _ => return,
            }
        }
        cx.stop_propagation();
    }
    fn row(
        &self,
        index: usize,
        row: &PinRow,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (height, gap) = row_metrics(index, index + 1 == self.rows.len(), scale);
        let lang = cx.global::<Appearance>().language();
        let id = row.id;
        let name = if row.text {
            lang.text("文字贴图", "Text pin")
        } else if row.live {
            lang.text("实时贴图", "Live pin")
        } else {
            lang.text("图片贴图", "Image pin")
        };
        let visible = !row.hidden;
        let label = if visible {
            lang.text("隐藏", "Hide")
        } else {
            lang.text("显示", "Show")
        };
        let selected = self.selected == Some(id);
        let action = |suffix: &str, name: &'static str, icon: I, cmd: Manage| {
            let key: SharedString = format!("picture-row-{id}-{suffix}").into();
            Button::new(key.clone())
                .ghost()
                .size(px(30.))
                .accessibility_id(key)
                .accessibility_label(name)
                .tooltip(name)
                .icon(Icon::default().path(icon.path()).size_4())
                .disabled(row.blocked)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.request(cmd, cx)
                }))
        };
        let key: SharedString = format!("picture-row-{id}").into();
        let preview = h_flex()
            .w(px(58.))
            .h(px(42.))
            .items_center()
            .justify_center()
            .rounded_md()
            .overflow_hidden()
            .bg(cx.theme().muted);
        let preview = if let Some(icon) = &row.preview {
            preview.child(img(icon.clone()).object_fit(ObjectFit::Contain).size_full())
        } else {
            preview.child(
                Icon::default()
                    .path(if row.text { I::FileText } else { I::FileImage }.path())
                    .size_4()
                    .text_color(cx.theme().primary),
            )
        };
        h_flex()
            .id(key.clone())
            .test_support()
            .role(Role::ListBoxOption)
            .accessibility_id(key)
            .aria_label(name)
            .aria_selected(selected)
            .w_full()
            .min_w_0()
            .h(px(height))
            .mb(px(gap))
            .flex_none()
            .p_2()
            .gap_2()
            .rounded_lg()
            .when(selected, |r| r.bg(cx.theme().accent))
            .when(!selected, |r| r.hover(|s| s.bg(cx.theme().muted)))
            .on_click(cx.listener(move |this, _, w, cx| {
                this.selected = Some(id);
                this.focus.focus(w, cx);
                cx.notify();
            }))
            .child(preview)
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(name))
                            .when(row.pinned, |r| {
                                r.child(
                                    Icon::default()
                                        .path(I::Pin.path())
                                        .size_3()
                                        .text_color(cx.theme().muted_foreground),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .truncate()
                            .text_color(cx.theme().muted_foreground)
                            .child(row.detail.clone()),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .when(row.passthrough, |bar| {
                        bar.child(action(
                            "recover",
                            lang.text("恢复鼠标交互", "Restore mouse input"),
                            I::MousePointer2,
                            Manage::Recover(id),
                        ))
                    })
                    .child(action(
                        "locate",
                        lang.text("定位", "Locate"),
                        I::Search,
                        Manage::Locate(id),
                    ))
                    .child(action(
                        "visible",
                        label,
                        if visible { I::EyeOff } else { I::Eye },
                        Manage::Visibility(id, visible),
                    ))
                    .child(action(
                        "close",
                        lang.text("关闭贴图", "Close pin"),
                        I::X,
                        Manage::Close(id, false),
                    )),
            )
    }
}
impl Render for PinManager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let lang = cx.global::<Appearance>().language();
        let title = lang.text("管理贴图", "Manage pins");
        let close = lang.text("关闭", "Close");
        let mut body = v_flex()
            .id("picture-manager")
            .test_support()
            .role(Role::Dialog)
            .aria_label(title)
            .accessibility_id("picture-manager")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .relative()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .flex_none()
                    .px_3()
                    .gap_2()
                    .w_full()
                    .h(px(48.))
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        Icon::default()
                            .path(I::Layers.path())
                            .size_4()
                            .text_color(cx.theme().primary),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.rows.len().to_string()),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("picture-manager-close")
                            .ghost()
                            .size(px(30.))
                            .accessibility_id("picture-manager-close")
                            .accessibility_label(close)
                            .icon(Icon::default().path(I::X.path()).size_4())
                            .on_click(
                                cx.listener(|this, _, _, cx| this.request(Manage::Dismiss, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .min_h_0()
                    .flex_1()
                    .child(
                        v_flex()
                            .id("picture-manager-list")
                            .role(Role::ListBox)
                            .aria_label(title)
                            .size_full()
                            .min_h_0()
                            .p_2()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .when(self.rows.is_empty(), |panel| {
                                panel.items_center().justify_center().child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(lang.text("暂无贴图", "No pins")),
                                )
                            })
                            .children(
                                self.rows
                                    .iter()
                                    .enumerate()
                                    .map(|(i, row)| self.row(i, row, scale, cx)),
                            ),
                    )
                    // Kit's full-size overlay must stay outside the tracked
                    // children. Otherwise End scrolls through padding alone.
                    .vertical_scrollbar(&self.scroll),
            );
        if let Some(id) = self.confirming {
            let message = lang.text("关闭实时贴图？", "Close this live pin?");
            let cancel = lang.text("取消", "Cancel");
            body = body.child(
                v_flex()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .items_center()
                    .justify_center()
                    .gap_4()
                    .bg(cx.theme().background)
                    .child(div().text_sm().child(message))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("picture-manager-cancel")
                                    .ghost()
                                    .label(cancel)
                                    .accessibility_id("picture-manager-cancel")
                                    .accessibility_label(cancel)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.confirming = None;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("picture-manager-confirm")
                                    .primary()
                                    .label(close)
                                    .accessibility_id("picture-manager-confirm")
                                    .accessibility_label(close)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.request(Manage::Close(id, true), cx)
                                    })),
                            ),
                    ),
            );
        }
        body
    }
}
pub struct Locator;
impl Render for Locator {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .border_3()
            .border_color(cx.theme().primary)
            .rounded_md()
    }
}
