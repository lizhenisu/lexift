//! Two-phase presentation, with one replacement while the compositor owns a
//! frame. Freezing takes the last acknowledged bitmap, never a queued update.
use super::*;
use gpui_kit::{
    AnyElement, InteractiveElement as _, IntoElement, ParentElement as _, RenderImage, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    assets::IconName as I,
    component::{ActiveTheme as _, Icon, h_flex},
    px,
};
use lexift_picture::{Image, Origin, Rect, Result};

#[derive(Clone)]
pub struct LiveFrame {
    serial: u64,
    bitmap: Arc<RenderImage>,
}
impl LiveFrame {
    pub fn new(serial: u64, width: u32, height: u32, bgra: Vec<u8>) -> Result<Self> {
        let expected = u64::from(width) * u64::from(height);
        if serial == 0
            || width == 0
            || height == 0
            || width > 16384
            || height > 16384
            || expected > lexift_picture::MAX_PIXELS
            || expected * 4 != bgra.len() as u64
        {
            return Err(Error::InvalidSize);
        }
        let buffer = image::RgbaImage::from_raw(width, height, bgra).ok_or(Error::InvalidSize)?;
        Ok(Self {
            serial,
            bitmap: Arc::new(RenderImage::new([image::Frame::new(buffer)])),
        })
    }
    pub fn dimensions(&self) -> [u32; 2] {
        let size = self.bitmap.size(0);
        [u32::from(size.width), u32::from(size.height)]
    }
    pub fn document(&self, origin: Origin) -> Result<Document> {
        let [w, h] = self.dimensions();
        let mut data = self.bitmap.as_bytes(0).ok_or(Error::Render)?.to_vec();
        for px in data.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        let image = Image::new(Rect::new(0, 0, w as i32, h as i32), data)
            .map_err(|_| Error::InvalidSize)?;
        Document::from_image(image, origin)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LivePause {
    Minimized,
    OutsideClient,
    Limit,
    Stopped,
}

pub(super) struct Channel {
    shown: LiveFrame,
    staged: Option<LiveFrame>,
    waiting: Option<LiveFrame>,
    in_flight: bool,
    pause: Option<LivePause>,
    stopped: bool,
}
impl Channel {
    fn discard(&mut self, cx: &mut App) {
        if let Some(stage) = self.staged.take() {
            cx.drop_image(stage.bitmap, None);
        }
        self.waiting = None;
        self.in_flight = false;
    }
}
impl PictureEditor {
    pub fn start_live(&mut self, first: LiveFrame, cx: &mut Context<Self>) -> bool {
        if self.pin.is_none()
            || self.editing
            || self.live.is_some()
            || self.document.size() != first.dimensions()
        {
            return false;
        }
        self.stop_rendering();
        self.drop_pixels(cx);
        self.live = Some(Channel {
            shown: first,
            staged: None,
            waiting: None,
            in_flight: false,
            pause: None,
            stopped: false,
        });
        cx.notify();
        true
    }
    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }
    pub fn live_size(&self) -> Option<[u32; 2]> {
        self.live.as_ref().map(|v| v.shown.dimensions())
    }
    pub fn push_frame(&mut self, next: LiveFrame, cx: &mut Context<Self>) -> bool {
        let Some(channel) = &mut self.live else {
            return false;
        };
        let latest = channel
            .waiting
            .as_ref()
            .or(channel.staged.as_ref())
            .unwrap_or(&channel.shown);
        if channel.stopped || latest.serial >= next.serial {
            return false;
        }
        channel.pause = None;
        if !self.pin_state.is_some_and(|s| s.visible()) {
            return true;
        }
        if channel.in_flight {
            channel.waiting = Some(next);
        } else {
            channel.staged = Some(next);
            cx.notify();
        }
        true
    }
    pub fn pause_live(&mut self, pause: LivePause, cx: &mut Context<Self>) {
        if let Some(channel) = &mut self.live {
            channel.discard(cx);
            channel.pause = Some(pause);
            cx.notify();
        }
    }
    pub fn stop_live(&mut self, cx: &mut Context<Self>) -> Option<LiveFrame> {
        let channel = self.live.as_mut()?;
        channel.discard(cx);
        channel.stopped = true;
        cx.notify();
        Some(channel.shown.clone())
    }
    pub fn freeze_live(
        &mut self,
        document: Document,
        state: PinState,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(id) = self.pin else { return false };
        if self.live_size() != Some(document.size()) {
            return false;
        }
        let Some(mut channel) = self.live.take() else {
            return false;
        };
        channel.discard(cx);
        // Rebuild the canvas with this final resolution. Retain the same HWND
        // and presented texture until the first static edit is committed.
        let mut editor = Self::pin(id, document, state, w, cx);
        editor.installed = Some(Installed {
            bitmap: channel.shown.bitmap,
            original: None,
            provisional: false,
        });
        *self = editor;
        cx.notify();
        true
    }
    pub(super) fn release_live(&mut self, cx: &mut App) {
        if let Some(mut channel) = self.live.take() {
            channel.discard(cx);
            cx.drop_image(channel.shown.bitmap, None);
        }
    }
    pub(super) fn frame_for_paint(&self) -> Option<&Arc<RenderImage>> {
        let v = self.live.as_ref()?;
        Some(&v.staged.as_ref().unwrap_or(&v.shown).bitmap)
    }
    pub(super) fn stage_paint(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = &mut self.live else { return };
        if v.stopped || v.in_flight || v.staged.is_none() {
            return;
        }
        let Some(serial) = v.staged.as_ref().map(|frame| frame.serial) else {
            return;
        };
        v.in_flight = true;
        let owner = cx.weak_entity();
        w.on_next_frame(move |_, cx| {
            let _ = owner.update(cx, |editor, cx| editor.ack(serial, cx));
        });
    }
    fn ack(&mut self, serial: u64, cx: &mut Context<Self>) {
        let Some(v) = &mut self.live else { return };
        if v.stopped || !v.in_flight || v.staged.as_ref().is_none_or(|next| next.serial != serial) {
            return;
        }
        if !self.pin_state.is_some_and(|state| state.visible()) {
            v.discard(cx);
            return;
        }
        let Some(presented) = v.staged.take() else {
            return;
        };
        let old = std::mem::replace(&mut v.shown, presented);
        cx.drop_image(old.bitmap, None);
        v.in_flight = false;
        if let Some(latest) = v.waiting.take() {
            v.staged = Some(latest);
            cx.notify();
        }
    }
    pub(super) fn pause_badge(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pause = self.live.as_ref()?.pause?;
        let lang = cx.global::<Appearance>().language();
        let status = match pause {
            LivePause::Minimized => lang.text("源窗口已最小化", "Window minimized"),
            LivePause::OutsideClient => lang.text("选区超出窗口", "Outside window"),
            LivePause::Limit => lang.text("窗口尺寸超限", "Window too large"),
            LivePause::Stopped => lang.text("采集已停止", "Capture stopped"),
        };
        let wide = self.layout.width() > 204.;
        let badge = h_flex()
            .id("picture-live-status")
            .role(Role::Status)
            .test_support()
            .accessibility_id("picture-live-status")
            .aria_label(status)
            .absolute()
            .bottom(px(8.))
            .left(px(8.))
            .gap_1()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(cx.theme().background)
            .text_color(cx.theme().muted_foreground)
            .text_xs()
            .child(Icon::default().path(I::Pause.path()).size_3());
        Some(if wide { badge.child(status) } else { badge }.into_any_element())
    }
}
