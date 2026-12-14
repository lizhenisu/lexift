use super::{Callback, Counts, Kind, drawing::Ink};
use gpui_kit::{
    component::{
        ActiveTheme, Icon, IconName, Selectable, Sizable,
        button::Button,
        input::{Input, InputEvent, InputState},
    },
    *,
};
use lexift_platform::{Foreground, NativeWindow};
use lexift_ui::Language;
use serde_json::{Value, json};
use std::rc::Rc;

pub(super) struct Sample {
    kind: Kind,
    source: Option<Foreground>,
    counts: Rc<Counts>,
    language: Language,
    input: Option<Entity<InputState>>,
    _subscription: Option<Subscription>,
    revision: u64,
    rendered_revision: u64,
    frames: u64,
    ink: Ink,
    animation: Option<Task<()>>,
}

impl Drop for Sample {
    fn drop(&mut self) {
        self.counts.released.set(self.counts.released.get() + 1);
    }
}

impl Sample {
    pub(super) fn new(
        kind: Kind,
        source: Option<Foreground>,
        counts: Rc<Counts>,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        counts.created.set(counts.created.get() + 1);
        let input = (kind == Kind::Panel).then(|| {
            let label = language.text("搜索命令…", "Search commands…");
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(label));
            input.update(cx, |input, cx| input.focus(window, cx));
            counts.inputs.set(counts.inputs.get() + 1);
            let metrics = counts.clone();
            App::observe_release(cx, &input, move |_, _| {
                metrics.inputs.set(metrics.inputs.get() - 1)
            })
            .detach();
            input
        });
        let subscription = input.as_ref().map(|input| {
            let live = Callback::new(&counts);
            cx.subscribe(input, move |this, _, event, cx| {
                let _keep_alive = &live;
                if matches!(event, InputEvent::Change) {
                    this.revision += 1;
                    cx.notify();
                }
            })
        });
        Self {
            kind,
            source,
            counts,
            language,
            input,
            _subscription: subscription,
            revision: 0,
            rendered_revision: 0,
            frames: 0,
            ink: Ink::default(),
            animation: None,
        }
    }

    pub(super) fn dismiss(&self, window: &mut Window) -> std::io::Result<()> {
        let result = if let Some(source) = self.source {
            NativeWindow::from_window(window)
                .and_then(|native| source.restore_if_owned(&native).map(|_| ()))
        } else {
            Ok(())
        };
        window.remove_window();
        result
    }

    pub(super) fn status(&self, window: &Window, cx: &App) -> anyhow::Result<Value> {
        let native = NativeWindow::from_window(window)?;
        let bounds = native.bounds()?;
        let input = self.input.as_ref().map(|input| input.read(cx));
        let gpu = window.gpu_specs();
        Ok(json!({
            "visible":window.is_visible(), "active":native.is_foreground(),
            "focused":input.is_some_and(|input|input.focus_handle(cx).is_focused(window)),
            "composing":input.is_some_and(InputState::is_composing),
            "matched":input.is_some_and(|input| input.value().as_ref()=="设置"),
            "chars":input.map_or(0,|input|input.value().chars().count()),
            "dpi":native.dpi()?, "scale":window.scale_factor(),
            "bounds":[bounds.x(),bounds.y(),bounds.width(),bounds.height()],
            "viewport":[window.viewport_size().width.as_f32(),window.viewport_size().height.as_f32()],
            "frames":self.frames, "revision":self.revision, "rendered_revision":self.rendered_revision,
            "gpu":gpu.as_ref().map(|s|s.device_name.as_str()),"software":gpu.as_ref().map(|s|s.is_software_emulated),
            "language":self.language.tag(), "ink":self.ink.status(),
        }))
    }

    pub(super) fn start_animation(
        &mut self,
        count: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let epoch = self.ink.start(count);
        let counts = self.counts.clone();
        self.animation = Some(cx.spawn_in(window, async move |weak, cx| {
            for number in 1..=count {
                // One in-flight frame. Dropping the window drops the task, and
                // no delivery can keep either the view or its renderer alive.
                let frame = cx
                    .background_spawn(async move { super::drawing::raster(number) })
                    .await;
                let callback = Callback::new(&counts);
                let (signal, done) = async_channel::bounded(1);
                let target = weak.clone();
                cx.on_next_frame(move |window, cx| {
                    let _callback = callback;
                    let _ = target.update(cx, |this, cx| {
                        if this.ink.advance(epoch) && this.ink.show_frame(frame, window) {
                            cx.notify();
                            let _ = signal.try_send(());
                        }
                    });
                });
                if done.recv().await.is_err() {
                    break;
                }
            }
        }));
    }

    fn settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_5()
            .p_6()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_lg()
                    .child(Icon::default().path(gpui_kit::assets::IconName::Languages.path()))
                    .child(self.language.text("显示语言", "Display language")),
            )
            .child(
                div().flex().items_center().gap_3().children(
                    [
                        (Language::SimplifiedChinese, "简体中文"),
                        (Language::English, "English"),
                    ]
                    .map(|(language, label)| {
                        Button::new(language.tag())
                            .outline()
                            .large()
                            .label(label)
                            .selected(self.language == language)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.language = language;
                                cx.notify();
                            }))
                    }),
                ),
            )
    }
}

impl Render for Sample {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames += 1;
        self.rendered_revision = self.revision;
        let body = div().size_full().capture_key_down(cx.listener(
            |this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape"
                    && !this
                        .input
                        .as_ref()
                        .is_some_and(|input| input.read(cx).is_composing())
                {
                    cx.stop_propagation();
                    let _ = this.dismiss(window);
                }
            },
        ));
        match self.kind {
            Kind::Panel => body.flex().flex_col().justify_center().px_5().child(
                Input::new(self.input.as_ref().expect("panel input"))
                    .id("probe-query")
                    .large()
                    .prefix(Icon::new(IconName::Search).text_color(cx.theme().muted_foreground))
                    .aria_label(self.language.text("搜索命令", "Search commands"))
                    .accessibility_id("probe-query"),
            ),
            Kind::Settings => body.child(self.settings(cx)),
            Kind::Hint => body
                .flex()
                .items_center()
                .gap_3()
                .px_5()
                .child(Icon::new(IconName::CircleCheck).text_color(cx.theme().success))
                .child(self.language.text("已切换语言", "Language changed")),
            Kind::Overlay => body
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        this.ink.begin(event.position);
                        cx.notify();
                    }),
                )
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                    if this.ink.push(event.position) {
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseUpEvent, _, cx| {
                        this.ink.finish(event.position);
                        cx.notify();
                    }),
                )
                .on_scroll(cx.listener(|this, _, _, cx| {
                    this.ink.scroll();
                    cx.notify();
                }))
                .child(self.ink.canvas())
                .child(
                    div()
                        .absolute()
                        .right_4()
                        .top_4()
                        .p_2()
                        .bg(cx.theme().background)
                        .child(self.ink.number().to_string()),
                ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Counts, Kind, Language, Sample};
    use gpui_kit::{
        AppContext as _, TestAppContext, base::Root, px, size, test::TestWindowExt as _,
    };
    use std::rc::Rc;

    #[gpui_kit::test]
    fn opening_focus_accepts_unicode_and_closing_releases_listeners(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let counts = Rc::new(Counts::default());
        for language in [Language::English, Language::SimplifiedChinese] {
            let window = cx.open_window(size(px(568.), px(92.)), |window, cx| {
                let view = cx
                    .new(|cx| Sample::new(Kind::Panel, None, counts.clone(), language, window, cx));
                Root::new(view, window, cx)
            });
            cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                let field = window.find("probe-query");
                assert_eq!(field.focused(), Some(true));
                assert_eq!(
                    field.label(),
                    Some(language.text("搜索命令", "Search commands"))
                );
                assert!(field.bounds().left() > px(0.));
                assert!(field.bounds().right() < px(568.));
                window.input("设置X", cx);
                window.press("backspace", cx);
                assert_eq!(window.find("probe-query").value(), Some("设置"));
                assert_eq!(counts.callbacks.get(), 1);
                window.press("escape", cx);
            })
            .unwrap();
            cx.run_until_parked();
            assert_eq!(counts.created.get(), counts.released.get());
            assert_eq!(counts.callbacks.get(), 0);
            assert_eq!(counts.inputs.get(), 0);
        }
    }
}
