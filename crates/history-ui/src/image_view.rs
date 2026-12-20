use super::*;
use controls::{alert, button, caption, empty, glyph, icon, prompt, window_shell};
use std::time::SystemTime;
use time::{OffsetDateTime, UtcOffset};

pub struct ImageHistory {
    focus: FocusHandle,
    scroll: ScrollHandle,
    selected: Option<Ticket>,
    selected_index: usize,
    pressed: Option<Ticket>,
    thumbnails: Vec<Texture>,
    preview: Option<Texture>,
    #[cfg(test)]
    painted: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    offset: Option<UtcOffset>,
    controller: Option<AnyEntity>,
    _subscriptions: [Subscription; 3],
}

// The history budget charges one UI copy per unique preview, not per
// logical origin. Keep the source alive while matching by allocation.
struct Texture {
    source: Arc<images::Preview>,
    bitmap: Arc<RenderImage>,
}
impl Texture {
    fn new(row: &images::Row, bgra: &image::RgbaImage) -> Self {
        Self {
            source: row.preview.clone(),
            bitmap: Arc::new(RenderImage::new([image::Frame::new(bgra.clone())])),
        }
    }
    fn matches(&self, row: &images::Row) -> bool {
        Arc::ptr_eq(&self.source, &row.preview)
    }
}
fn kind(value: images::Kind) -> Label {
    match value {
        images::Kind::Screenshot => Label::Screenshot,
        images::Kind::LongImage => Label::Scrolling,
        images::Kind::Imported => Label::Imported,
    }
}
fn dimensions(row: &images::Row) -> String {
    format!("{} × {}", row.width, row.height)
}
fn timestamp(value: SystemTime, local: Option<UtcOffset>) -> String {
    let utc = OffsetDateTime::from(value);
    let stamp = local.map_or(utc, |offset| utc.to_offset(offset));
    let suffix = if local.is_some() { "" } else { " UTC" };
    format!(
        "{:02}-{:02}  {:02}:{:02}{suffix}",
        u8::from(stamp.month()),
        stamp.day(),
        stamp.hour(),
        stamp.minute()
    )
}

impl EventEmitter<ImageEvent> for ImageHistory {}
impl Focusable for ImageHistory {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl ImageHistory {
    #[cfg(test)]
    pub(super) fn list_range(&self) -> Pixels {
        self.scroll.max_offset().y
    }

    #[cfg(test)]
    pub(super) fn painted_preview(&self) -> Option<Bounds<Pixels>> {
        self.painted.get()
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let appearance = cx.observe_global::<Appearance>(|_, cx| cx.notify());
        let status = cx.observe_global::<ImageStatus>(|this, cx| this.sync(cx));
        let release = cx.on_release(|this, cx| {
            this.drop_preview(cx);
            for thumb in this.thumbnails.drain(..) {
                cx.drop_image(thumb.bitmap, None);
            }
        });
        let mut page = Self {
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            selected: None,
            selected_index: 0,
            pressed: None,
            thumbnails: Vec::new(),
            preview: None,
            #[cfg(test)]
            painted: Default::default(),
            offset: UtcOffset::current_local_offset().ok(),
            controller: None,
            _subscriptions: [appearance, status, release],
        };
        page.focus.focus(window, cx);
        page.sync(cx);
        page
    }
    pub fn attach(&mut self, controller: AnyEntity) {
        self.controller = Some(controller)
    }
    pub fn controller<T: 'static>(&self) -> Option<Entity<T>> {
        self.controller.clone()?.downcast().ok()
    }
    pub fn selected(&self) -> Option<Ticket> {
        self.selected
    }
    fn drop_preview(&mut self, cx: &mut App) {
        #[cfg(test)]
        self.painted.set(None);
        if let Some(image) = self.preview.take() {
            cx.drop_image(image.bitmap, None);
        }
    }
    fn update_preview(&mut self, row: Option<&images::Row>, cx: &mut App) {
        if let (Some(image), Some(row)) = (&self.preview, row)
            && image.matches(row)
        {
            return;
        }
        self.drop_preview(cx);
        self.preview = row.map(|r| Texture::new(r, r.preview.large_bgra()));
    }
    #[cfg(test)]
    pub(super) fn cached_textures(&self) -> Vec<std::sync::Weak<RenderImage>> {
        self.thumbnails
            .iter()
            .chain(&self.preview)
            .map(|image| Arc::downgrade(&image.bitmap))
            .collect()
    }
    fn sync(&mut self, cx: &mut Context<Self>) {
        let snapshot = cx
            .try_global::<ImageStatus>()
            .map(|s| s.snapshot.clone())
            .unwrap_or_default();
        self.thumbnails.retain(|image| {
            if snapshot.rows().iter().any(|row| image.matches(row)) {
                true
            } else {
                cx.drop_image(image.bitmap.clone(), None);
                false
            }
        });
        let mut next = None;
        for (i, row) in snapshot.rows().iter().enumerate() {
            if self
                .selected
                .is_some_and(|v| v.origin() == row.ticket.origin())
            {
                next = Some(i);
            }
            if !self.thumbnails.iter().any(|image| image.matches(row)) {
                self.thumbnails
                    .push(Texture::new(row, row.preview.thumbnail_bgra()));
            }
        }
        let next = next.unwrap_or(0);
        let current = snapshot.rows().get(next).map(|v| v.ticket);
        // A newer image can move the same ticket below the fold. Preserve
        // the preview texture and only reposition on an actual list change.
        let moved = self.selected_index != next;
        let replaced = self.selected != current;
        self.selected_index = next;
        if replaced {
            self.selected = current;
            self.update_preview(snapshot.rows().get(next), cx);
        }
        if current.is_some() && (moved || replaced) {
            self.scroll.scroll_to_item(next);
        }
        cx.notify();
    }
    fn select(&mut self, ticket: Ticket, cx: &mut Context<Self>) {
        let Some(snapshot) = cx.try_global::<ImageStatus>().map(|s| s.snapshot.clone()) else {
            return;
        };
        let Some(index) = snapshot.rows().iter().position(|r| r.ticket == ticket) else {
            return;
        };
        if self.selected != Some(ticket) {
            self.selected = Some(ticket);
            self.selected_index = index;
            self.update_preview(snapshot.rows().get(index), cx);
        }
        // Keyboard navigation at a list boundary can target the same
        // selection after the user scrolled it out of view with the wheel.
        self.scroll.scroll_to_item(index);
        cx.notify();
    }
    fn action(&self, action: ImageEvent, cx: &mut Context<Self>) {
        let Some(state) = cx.try_global::<ImageStatus>() else {
            return;
        };
        let ticket = match action {
            ImageEvent::Copy(t)
            | ImageEvent::Save(t)
            | ImageEvent::Pin(t)
            | ImageEvent::Edit(t)
                if !state.editing =>
            {
                t
            }
            ImageEvent::Delete(t) => t,
            _ => return,
        };
        if self.selected == Some(ticket) && state.snapshot.get(ticket).is_some() && !state.busy {
            cx.emit(action);
        }
    }
    fn activate(
        &mut self,
        ticket: Ticket,
        event: &ClickEvent,
        action: ImageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The toolbar survives an update of the selected origin. A press
        // made before the replacement must never act on its newer version.
        if matches!(event, ClickEvent::Mouse(_)) {
            if self.pressed.take() != Some(ticket) {
                return;
            }
            // A mouse click may leave keyboard focus on a different button,
            // including Delete. Enter should now open the selected image.
            self.focus.focus(window, cx);
        }
        self.action(action, cx);
    }
    fn clear(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(status) = cx.try_global::<ImageStatus>() else {
            return;
        };
        if status.busy || status.snapshot.rows().is_empty() {
            return;
        }
        let revision = status.snapshot.revision();
        let view = cx.weak_entity();
        Confirmation::open(
            window,
            cx,
            |cx| prompt(false, cx),
            move |_, cx| {
                if let Some(status) = cx.try_global::<ImageStatus>()
                    && !status.busy
                    && status.snapshot.revision() == revision
                    && let Some(review) = status.snapshot.confirm_clear()
                {
                    let _ = view.update(cx, |_, cx| cx.emit(ImageEvent::Clear(review)));
                }
            },
        );
    }
    fn keyboard(&mut self, key: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if key.keystroke.modifiers != Modifiers::default() || window.has_active_dialog(cx) {
            return;
        }
        if key.keystroke.key == "escape" {
            cx.stop_propagation();
            cx.emit(ImageEvent::Close);
            return;
        }
        if !self.focus.is_focused(window) {
            return;
        }
        let Some(ticket) = self.selected else { return };
        let Some(status) = cx.try_global::<ImageStatus>() else {
            return;
        };
        let rows = status.snapshot.rows();
        let Some(ix) = rows.iter().position(|r| r.ticket == ticket) else {
            return;
        };
        match key.keystroke.key.as_str() {
            "up" | "down" => {
                let to = if key.keystroke.key == "up" {
                    ix.saturating_sub(1)
                } else {
                    (ix + 1).min(rows.len() - 1)
                };
                self.select(rows[to].ticket, cx);
            }
            "enter" if !key.is_held => self.action(ImageEvent::Edit(ticket), cx),
            _ => return,
        }
        cx.stop_propagation();
    }
    fn header(&self, state: &ImageStatus, compact: bool, cx: &mut Context<Self>) -> Div {
        let title = Label::Images.get(cx);
        let mut drag = h_flex()
            .id("images-title")
            .test_support()
            .role(Role::Heading)
            .accessibility_id("images-title")
            .aria_label(title)
            .flex_1()
            .min_w_0()
            .gap_2()
            .pl_4()
            .h_full()
            .child(
                icon(IconName::Images)
                    .size_5()
                    .text_color(cx.theme().primary),
            )
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(ImageEvent::Drag)),
            );
        if !compact {
            drag = drag.child(caption(Label::Session.get(cx), cx).text_xs());
        }
        let mut header = h_flex()
            .w_full()
            .h(px(52.))
            .flex_shrink_0()
            .gap_2()
            .pr_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(drag);
        if !state.snapshot.rows().is_empty() {
            header = header.child(
                button("images-clear", Label::ClearImages, cx)
                    .small()
                    .ghost()
                    .disabled(state.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.clear(window, cx))),
            );
        }
        header.child(
            glyph("images-close", Label::Close, IconName::X, cx)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(ImageEvent::Close))),
        )
    }
    fn row(&self, row: &images::Row, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let ticket = row.ticket;
        let id: SharedString = format!("images-row-{}", ticket.origin().value()).into();
        let selected = self.selected == Some(ticket);
        let title = kind(row.kind).get(cx);
        let size = dimensions(row);
        let time = timestamp(row.updated, self.offset);
        let description = format!("{title} · {size} · {time}");
        let title = if compact && row.kind == images::Kind::LongImage {
            Label::CompactScrolling.get(cx)
        } else {
            title
        };
        let mut item = h_flex()
            .id(id.clone())
            .test_support()
            .accessibility_id(id)
            .role(Role::ListBoxOption)
            .aria_label(description)
            .aria_selected(selected)
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .p_2()
            .gap_2()
            .rounded(cx.theme().radius_lg)
            .cursor_pointer();
        if selected {
            item = item
                .bg(cx.theme().accent)
                .text_color(cx.theme().accent_foreground);
        } else {
            item = item.hover(|s| s.bg(cx.theme().muted));
        }
        let thumb = if compact { 44. } else { 64. };
        if compact {
            item = item.py_1();
        }
        if let Some(image) = self.thumbnails.iter().find(|image| image.matches(row)) {
            item = item.child(
                h_flex()
                    .flex_none()
                    .size(px(thumb))
                    .overflow_hidden()
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().background)
                    .child(
                        img(image.bitmap.clone())
                            .size_full()
                            .aspect_square()
                            .object_fit(ObjectFit::Contain),
                    ),
            );
        }
        let detail = v_flex()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .text_sm()
                    .line_height(px(if compact { 20. } else { 22. }))
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .child(title),
            )
            .child(
                caption(size, cx)
                    .text_xs()
                    .line_height(px(if compact { 16. } else { 20. }))
                    .truncate(),
            )
            .child(
                caption(time, cx)
                    .text_xs()
                    .line_height(px(if compact { 16. } else { 20. }))
                    .truncate(),
            );
        item.child(detail)
            .capture_any_mouse_down(cx.listener(move |this, _, _, _| this.pressed = Some(ticket)))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if matches!(event, ClickEvent::Mouse(_)) && this.pressed.take() != Some(ticket) {
                    return;
                }
                this.focus.focus(window, cx);
                this.select(ticket, cx);
                if event.click_count() == 2 {
                    this.action(ImageEvent::Edit(ticket), cx);
                }
            }))
            .into_any_element()
    }
    fn workspace(&self, status: &ImageStatus, compact: bool, cx: &mut Context<Self>) -> Div {
        let list = v_flex()
            .id("images-list")
            .role(Role::ListBox)
            .accessibility_id("images-list")
            .aria_label(Label::Images.get(cx))
            .size_full()
            .min_h_0()
            .p_2()
            .gap_1()
            .border_r_1()
            .border_color(cx.theme().border)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(
                status
                    .snapshot
                    .rows()
                    .iter()
                    .map(|row| self.row(row, compact, cx)),
            );
        // A full-size overlay inside the padded scroll area would increase
        // the scroll range and count as an extra row in scroll_to_item.
        let list = div()
            .relative()
            .w(px(if compact { 187. } else { 246. }))
            .h_full()
            .flex_none()
            .child(list)
            .vertical_scrollbar(&self.scroll);
        let mut canvas = v_flex()
            .id("images-preview")
            .test_support()
            .role(Role::Group)
            .accessibility_id("images-preview")
            .aria_label(Label::Preview.get(cx))
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .overflow_hidden()
            .p_4()
            .items_center()
            .justify_center()
            .bg(cx.theme().muted);
        if let Some(image) = &self.preview
            && self
                .selected
                .and_then(|t| status.snapshot.get(t))
                .is_some_and(|r| image.matches(r))
        {
            // GPUI's img requests its intrinsic aspect ratio during layout.
            // A portrait source can enlarge a percentage-sized child beyond
            // the footer before ObjectFit runs. Fit both layers to the same
            // final padded viewport without giving the bitmap a layout vote.
            let mut frame = div()
                .relative()
                .w_full()
                .flex_1()
                .min_h_0()
                .overflow_hidden();
            if image.source.has_transparency() {
                let (w, h) = image.source.large_bgra().dimensions();
                frame = frame.child(lexift_ui::transparency_grid(Some([w, h]), cx));
            }
            let bitmap = image.bitmap.clone();
            #[cfg(test)]
            let painted = self.painted.clone();
            let preview = gpui_kit::canvas(
                |_, _, _| (),
                move |area, _, window, _| {
                    if area.size.width <= px(0.) || area.size.height <= px(0.) {
                        return;
                    }
                    let bounds = ObjectFit::Contain.get_bounds(area, bitmap.size(0));
                    #[cfg(test)]
                    painted.set(Some(bounds));
                    let _ = window.paint_image(area, bounds, Corners::default(), bitmap, 0, false);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full();
            canvas = canvas.child(frame.child(preview));
        }
        h_flex()
            .w_full()
            .min_h_0()
            .min_w_0()
            .flex_1()
            .child(list)
            .child(canvas)
    }
    fn actions(
        &self,
        row: &images::Row,
        status: &ImageStatus,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let ticket = row.ticket;
        let mut bar = h_flex()
            .capture_any_mouse_down(cx.listener(move |this, _, _, _| this.pressed = Some(ticket)))
            .w_full()
            .flex_shrink_0()
            .h(px(56.))
            .px_3()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border);
        let edit = button("images-edit", Label::Edit, cx)
            .primary()
            .icon(icon(IconName::Pencil))
            .disabled(status.busy || status.editing)
            .on_click(cx.listener(move |this, e, w, cx| {
                this.activate(ticket, e, ImageEvent::Edit(ticket), w, cx)
            }));
        bar = bar.child(edit);
        for (id, label, mark, event) in [
            (
                "images-copy",
                Label::Copy,
                IconName::Copy,
                ImageEvent::Copy(ticket),
            ),
            (
                "images-save",
                Label::Save,
                IconName::Save,
                ImageEvent::Save(ticket),
            ),
            (
                "images-pin",
                Label::PinImage,
                IconName::Pin,
                ImageEvent::Pin(ticket),
            ),
        ] {
            let control = if compact {
                glyph(id, label, mark, cx)
            } else {
                button(id, label, cx).ghost().icon(icon(mark))
            };
            bar = bar.child(control.disabled(status.busy || status.editing).on_click(
                cx.listener(move |this, e, w, cx| this.activate(ticket, e, event, w, cx)),
            ));
        }
        if status.busy {
            bar = bar.child(Spinner::new().small());
        }
        bar.child(div().flex_1()).child(
            glyph("images-delete", Label::Delete, IconName::Trash, cx)
                .disabled(status.busy)
                .on_click(cx.listener(move |this, e, w, cx| {
                    this.activate(ticket, e, ImageEvent::Delete(ticket), w, cx)
                })),
        )
    }
}
impl Render for ImageHistory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = window.viewport_size().width < px(624.);
        let mut shell = window_shell(&self.focus, cx).on_key_down(cx.listener(Self::keyboard));
        let Some(status) = cx.try_global::<ImageStatus>().cloned() else {
            return shell.child(alert("images-error", Label::Unavailable, cx));
        };
        shell = shell.child(self.header(&status, compact, cx));
        if let Some(row) = self.selected.and_then(|ticket| status.snapshot.get(ticket)) {
            shell = shell.child(self.workspace(&status, compact, cx));
            if let Some(error) = status.error {
                shell = shell.child(h_flex().w_full().px_3().py_2().child(alert(
                    "images-error",
                    error.label(),
                    cx,
                )));
            } else if status.editing {
                shell = shell.child(caption(Label::Editing.get(cx), cx).px_3().py_2());
            }
            shell = shell.child(self.actions(row, &status, compact, cx));
        } else {
            shell = shell.child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .child(empty(
                        IconName::Images,
                        Label::ImageEmpty,
                        Label::ImageHint,
                        cx,
                    )),
            );
        }
        shell
    }
}
