//! Freeze the full image in the host and keep only one scaled texture here.
//! All disk, clipboard, encoder and native-picker operations use scoped replies.
use super::*;
use crate::labels::{Label as L, issue};
use gpui_kit::{
    assets::IconName as I,
    component::{
        ActiveTheme, Disableable, Icon, Selectable, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState, Paste, Textarea, TextareaState},
        scroll::ScrollableElement,
        select::{Select, SelectEvent, SelectItem, SelectState},
        v_flex,
    },
    *,
};
use lexift_capture::{
    CustomPreferences, SizeAxis, paths,
    presets::CustomPresets,
    save::{Dimensions, SavePaths, acceptable, named_sizes},
};
use lexift_picture::{Image, ImageFormat, Result, screenshot_save_filename};
use lexift_ui::{Confirmation, Language};
use std::path::Path;
mod choices;
mod draft;
mod layout;
mod tags;
#[cfg(test)]
mod tests;
mod words;
use choices::{Options, Pick};
use words::Text;

pub struct Thumbnail {
    bitmap: Arc<RenderImage>,
    dimensions: [u32; 2],
    has_transparency: bool,
}
impl Thumbnail {
    /// One bounded sample pass on the worker. Preserve straight alpha and keep
    /// JPEG's white background in the presentation instead of a second bitmap.
    pub fn prepare(image: &Image, cancel: &AtomicBool) -> Result<Self> {
        let (w, h) = (image.width(), image.height());
        if w == 0
            || h == 0
            || u64::from(w) * u64::from(h) > lexift_picture::MAX_PIXELS
            || image.pixels.len() != w as usize * h as usize * 4
        {
            return Err(Error::InvalidSource);
        }
        let ratio = (800. / f64::from(w)).min(368. / f64::from(h)).min(1.);
        let [ow, oh] = [w, h].map(|s| (f64::from(s) * ratio).round().max(1.) as u32);
        let mut pixels = Vec::with_capacity((ow * oh * 4) as usize);
        let mut has_transparency = false;
        for y in 0..oh {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let iy = (u64::from(2 * y + 1) * u64::from(h) / u64::from(2 * oh)) as u32;
            for x in 0..ow {
                let ix = (u64::from(2 * x + 1) * u64::from(w) / u64::from(2 * ow)) as u32;
                let index = ((iy * w + ix) * 4) as usize;
                let color = &image.pixels[index..index + 4];
                has_transparency |= color[3] != u8::MAX;
                pixels.extend_from_slice(&[color[2], color[1], color[0], color[3]]);
            }
        }
        let data = image::RgbaImage::from_raw(ow, oh, pixels).ok_or(Error::Render)?;
        Ok(Self {
            bitmap: Arc::new(RenderImage::new([image::Frame::new(data)])),
            dimensions: [w, h],
            has_transparency,
        })
    }
}

#[derive(Default)]
pub struct SaveOptions {
    pub directory: Option<String>,
    pub tags: Option<SavePaths>,
    pub presets: Option<CustomPresets>,
    pub last_size: Option<[u32; 2]>,
    pub png_only: bool,
    pub replace: bool,
    /// Synthetic builds never display a personal folder or parent path.
    pub isolated: bool,
}

#[derive(Clone)]
pub enum SaveEvent {
    Select {
        directory: Option<String>,
        name: String,
        format: ImageFormat,
        size: [u32; 2],
    },
    Replace {
        size: [u32; 2],
    },
    Browse,
    Directory(String),
    Tags {
        expected: SavePaths,
        next: SavePaths,
    },
    Paste,
    Manage(Option<CustomPreferences>),
    Cancel,
    Drag,
}

pub enum SaveReply {
    Ready,
    Failed(Error),
    Replace {
        directory: String,
        name: String,
    },
    Directory(String),
    UnknownDirectory,
    Tags(Option<SavePaths>),
    Text(String),
    Destination {
        directory: String,
        name: String,
        format: ImageFormat,
    },
    Unreadable,
    Presets(CustomPresets),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Waiting {
    Publish,
    Browse,
    Tags,
    Paste,
    Presets,
}

#[derive(Clone, Copy)]
enum Notice {
    Caption(Text),
    Problem(Error),
}
impl Notice {
    fn get(self, cx: &App) -> &'static str {
        match self {
            Self::Caption(t) => t.get(cx),
            Self::Problem(Error::InvalidName) => L::NameError.get(cx),
            Self::Problem(Error::Busy) => cx
                .global::<Appearance>()
                .language()
                .label(lexift_ui::Msg::SaveLocked),
            Self::Problem(e) => issue(e).get(cx),
        }
    }
}
struct TagDraft {
    previous: Option<String>,
    path: Option<String>,
    deleting: bool,
}
pub struct SavePreview {
    back: FocusHandle,
    thumbnail: Thumbnail,
    dimensions: Dimensions,
    options: SaveOptions,
    name: Entity<TextareaState>,
    prior_name: SharedString,
    tag_name: Entity<InputState>,
    sides: [Entity<InputState>; 2],
    values: [String; 2],
    format: ImageFormat,
    sizes: Entity<SelectState<Options>>,
    favourites: Entity<SelectState<Options>>,
    selected: Option<Pick>,
    language: Language,
    waiting: Option<Waiting>,
    ended: bool,
    notice: Option<Notice>,
    edit: Option<TagDraft>,
    paste_selection: Option<(SharedString, std::ops::Range<usize>)>,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SaveEvent> for SavePreview {}
impl Focusable for SavePreview {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.options.replace {
            self.back.clone()
        } else {
            self.name.focus_handle(cx)
        }
    }
}
impl SavePreview {
    pub fn new(
        thumbnail: Thumbnail,
        suggestion: String,
        options: SaveOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let format = if options.png_only {
            ImageFormat::Png
        } else {
            ImageFormat::from_name(&suggestion).unwrap_or(ImageFormat::Png)
        };
        let dimensions = Dimensions::new(thumbnail.dimensions).expect("prepared dimensions");
        let prior_name: SharedString = suggestion.clone().into();
        let name = cx.new(|cx| {
            TextareaState::new(window, cx)
                .default_value(suggestion)
                .soft_wrap(true)
                .auto_grow(1, 4)
                .submit_on_enter(true)
        });
        let tag_name = cx.new(|cx| InputState::new(window, cx).validate(|v, _| v.len() <= 1024));
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &name,
            window,
            |this, field, event, w, cx| match event {
                InputEvent::Change if !field.read(cx).is_composing() => this.changed_name(w, cx),
                InputEvent::PressEnter { shift: false, .. }
                    if this.editable() && !w.has_active_dialog(cx) =>
                {
                    this.submit(cx)
                }
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe(&tag_name, |this, _, event, cx| match event {
            InputEvent::Change => {
                this.notice = None;
                cx.notify()
            }
            InputEvent::PressEnter { .. } => this.save_tag(false, cx),
            _ => {}
        }));
        let values = [SizeAxis::Width, SizeAxis::Height].map(|axis| dimensions.text(axis));
        let sides = std::array::from_fn(|i| {
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(values[i].clone())
                    .validate(|v, _| v.len() <= 96)
            });
            subscriptions.push(cx.subscribe_in(
                &field,
                window,
                move |this, field, event, window, cx| {
                    if let InputEvent::Change = event
                        && !field.read(cx).is_composing()
                    {
                        let value = field.read(cx).value().to_string();
                        this.resize(i, value, window, cx);
                    }
                },
            ));
            field
        });
        let sizes = cx.new(|cx| {
            let mut state = SelectState::new(
                choices::sizes(&options, dimensions.original(), cx),
                None,
                window,
                cx,
            );
            state.set_selected_value(&Pick::Original, window, cx);
            state
        });
        subscriptions.push(cx.subscribe_in(&sizes, window, |this, _, event, w, cx| {
            if let SelectEvent::Confirm(Some(pick)) = event {
                this.choose_size(*pick, w, cx)
            }
        }));
        let favourites = cx.new(|cx| SelectState::new(choices::tags(&options), None, window, cx));
        subscriptions.push(
            cx.subscribe_in(&favourites, window, |this, _, event, _, cx| {
                if let SelectEvent::Confirm(Some(Pick::Tag(index))) = event
                    && this.editable()
                    && let Some(row) = this
                        .options
                        .tags
                        .as_ref()
                        .and_then(|tags| tags.entries.get(*index))
                {
                    this.request(
                        Waiting::Browse,
                        SaveEvent::Directory(row.directory.clone()),
                        cx,
                    );
                }
            }),
        );
        subscriptions.push(cx.observe_global_in::<Appearance>(window, |this, w, cx| {
            let lang = cx.global::<Appearance>().language();
            if lang != this.language {
                this.language = lang;
                this.refresh_sizes(w, cx);
            }
            cx.notify();
        }));
        subscriptions
            .push(cx.on_release(|this, cx| cx.drop_image(this.thumbnail.bitmap.clone(), None)));
        let this = Self {
            back: cx.focus_handle(),
            thumbnail,
            dimensions,
            options,
            format,
            name,
            prior_name,
            tag_name,
            sides,
            values,
            sizes,
            favourites,
            selected: Some(Pick::Original),
            language: cx.global::<Appearance>().language(),
            waiting: None,
            ended: false,
            notice: None,
            edit: None,
            paste_selection: None,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        this.refresh_tags(window, cx);
        if this.options.replace {
            this.back.focus(window, cx);
        } else {
            this.name.update(cx, |field, cx| {
                field.focus(window, cx);
                field.select_all(window, cx);
            });
        }
        this
    }
    fn editable(&self) -> bool {
        !self.ended && self.waiting.is_none() && !self.options.replace && self.edit.is_none()
    }
    fn composing(&self, cx: &App) -> bool {
        self.name.read(cx).is_composing()
            || self.tag_name.read(cx).is_composing()
            || self.sides.iter().any(|f| f.read(cx).is_composing())
    }
    fn request(&mut self, waiting: Waiting, event: SaveEvent, cx: &mut Context<Self>) {
        if self.ended || self.waiting.is_some() {
            return;
        }
        self.waiting = Some(waiting);
        self.notice = None;
        cx.emit(event);
        cx.notify();
    }
    /// A window close dismisses the top prompt before it can cancel the preview.
    pub fn request_close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if w.has_active_dialog(cx) {
            w.close_dialog(cx);
        } else {
            self.cancel(cx);
        }
    }
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.ended {
            self.ended = true;
            cx.emit(SaveEvent::Cancel);
        }
    }
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.waiting.is_none() && (self.edit.is_some() || self.options.replace) {
            self.options.replace = false;
            self.edit = None;
            self.notice = None;
            self.name.update(cx, |f, cx| f.focus(window, cx));
            cx.notify();
        } else if !matches!(
            self.waiting,
            Some(Waiting::Tags | Waiting::Presets | Waiting::Browse)
        ) {
            self.cancel(cx)
        }
    }
    fn filename(&self, cx: &App) -> Option<String> {
        let value = self.name.read(cx).value();
        if value.contains(['\n', '\r', '\0']) {
            return None;
        }
        screenshot_save_filename(value.as_ref(), self.format)
    }
    fn changed_name(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // A soft wrap is presentation only. Reject actual line breaks and
        // oversized edits as a whole, never publish a silently shortened name.
        let value = self.name.read(cx).value();
        if value.len() > 2048 || value.contains(['\n', '\r', '\0']) {
            self.name.update(cx, |field, cx| {
                field.set_value(self.prior_name.clone(), w, cx)
            });
            self.notice = Some(Notice::Problem(Error::InvalidName));
        } else {
            self.prior_name = value;
            self.notice = None;
        }
        cx.notify()
    }
    fn set_name(&mut self, value: String, w: &mut Window, cx: &mut Context<Self>) {
        self.prior_name = value.into();
        self.name.update(cx, |field, cx| {
            field.set_value(self.prior_name.clone(), w, cx)
        });
    }
    fn choose(&mut self, format: ImageFormat, w: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() || self.format == format || self.options.png_only {
            return;
        }
        let value = self.name.read(cx).value();
        if let Some(name) = format.switch(&value) {
            self.set_name(name, w, cx);
        }
        self.format = format;
        self.notice = None;
        cx.notify();
    }
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.ended || self.waiting.is_some() || self.composing(cx) {
            return;
        }
        if self.edit.is_some() {
            return self.save_tag(false, cx);
        }
        let Some(size) = self.dimensions.size() else {
            return;
        };
        let Some(name) = self.filename(cx) else {
            return;
        };
        let event = if self.options.replace {
            SaveEvent::Replace { size }
        } else {
            SaveEvent::Select {
                directory: self.options.directory.clone(),
                name,
                format: self.format,
                size,
            }
        };
        self.request(Waiting::Publish, event, cx);
    }
    fn paste(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !self.name.focus_handle(cx).is_focused(w) {
            // Native proof builds never hand this action off to the system
            // clipboard if the source field has moved during automation.
            if self.options.isolated {
                cx.stop_propagation();
            }
            return;
        }
        cx.stop_propagation();
        if !self.editable() || self.composing(cx) {
            return;
        }
        let name = self.name.read(cx);
        self.paste_selection = Some((name.value(), name.selected_range()));
        self.request(Waiting::Paste, SaveEvent::Paste, cx);
    }
    pub fn reply(&mut self, reply: SaveReply, w: &mut Window, cx: &mut Context<Self>) {
        if self.ended {
            return;
        }
        let Some(waiting) = self.waiting.take() else {
            return;
        };
        let mut focus = true;
        self.notice = None;
        if waiting == Waiting::Paste {
            let name = self.name.read(cx);
            if self
                .paste_selection
                .take()
                .is_none_or(|(v, range)| name.value() != v || name.selected_range() != range)
                || name.is_composing()
                || !self.name.focus_handle(cx).is_focused(w)
            {
                cx.notify();
                return;
            }
        }
        if waiting == Waiting::Publish {
            self.options.replace = false
        }
        match reply {
            SaveReply::Ready => {}
            SaveReply::Failed(e) => self.notice = Some(Notice::Problem(e)),
            SaveReply::UnknownDirectory => self.notice = Some(Notice::Caption(Text::BadDirectory)),
            SaveReply::Unreadable => self.notice = Some(Notice::Caption(Text::BadPaste)),
            SaveReply::Directory(directory) if waiting == Waiting::Browse => {
                if let Some(edit) = self.edit.as_mut() {
                    edit.path = Some(directory)
                } else {
                    self.options.directory = Some(directory)
                }
            }
            SaveReply::Replace { directory, name } if waiting == Waiting::Publish => {
                self.options.directory = Some(directory);
                self.set_name(name, w, cx);
                self.options.replace = true;
            }
            SaveReply::Text(value) if waiting == Waiting::Paste => {
                if value.contains(['\n', '\r', '\0']) || value.len() > 2048 {
                    self.notice = Some(Notice::Problem(Error::InvalidName));
                } else if !value.is_empty() {
                    self.name.update(cx, |f, cx| f.replace(value, w, cx));
                    self.changed_name(w, cx);
                }
            }
            SaveReply::Destination {
                directory,
                name,
                format,
            } if waiting == Waiting::Paste => {
                if (self.options.png_only && format != ImageFormat::Png)
                    || screenshot_save_filename(&name, format).is_none()
                {
                    self.notice = Some(Notice::Problem(Error::InvalidName));
                } else {
                    self.options.directory = Some(directory);
                    self.format = format;
                    self.set_name(name, w, cx);
                }
            }
            SaveReply::Tags(saved) if waiting == Waiting::Tags => {
                if let Some(tags) = saved {
                    if let Some(edit) = self.edit.take()
                        && !edit.deleting
                    {
                        self.options.directory = edit.path
                    }
                    self.options.tags = Some(tags);
                } else {
                    self.notice = Some(Notice::Caption(Text::TagsFailed))
                }
            }
            SaveReply::Presets(saved) if waiting == Waiting::Presets => {
                self.options.presets = Some(saved);
                self.selected = None;
                self.refresh_sizes(w, cx);
                focus = false;
            }
            _ => return,
        }
        self.refresh_tags(w, cx);
        if self.options.replace {
            self.back.focus(w, cx);
        } else if focus {
            if self.edit.is_some() {
                self.tag_name.update(cx, |field, cx| field.focus(w, cx));
            } else {
                self.name.update(cx, |field, cx| field.focus(w, cx));
            }
        }
        cx.notify();
    }
}
