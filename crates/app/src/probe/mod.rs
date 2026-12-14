//! Line-oriented, bounded control channel for the native validation scripts.
mod drawing;
mod view;
use crate::surface;
use anyhow::{Context as _, bail, ensure};
use gpui_kit::{base::Root, *};
use lexift_platform::{Foreground, Monitor, NativeWindow, Rect, WindowRole};
use lexift_ui::Language;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    io::{BufRead, Read, Write},
    rc::Rc,
};
use view::Sample;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Panel,
    Settings,
    Hint,
    Overlay,
}

impl Kind {
    fn parse(value: &str) -> anyhow::Result<Self> {
        match value {
            "panel" => Ok(Self::Panel),
            "settings" => Ok(Self::Settings),
            "hint" => Ok(Self::Hint),
            "overlay" => Ok(Self::Overlay),
            _ => bail!("unknown surface"),
        }
    }

    fn role(self) -> WindowRole {
        match self {
            Self::Panel => WindowRole::Panel,
            Self::Settings => WindowRole::Settings,
            Self::Hint => WindowRole::Hint,
            Self::Overlay => WindowRole::Overlay,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Panel => "Lexift Next · Panel",
            Self::Settings => "Lexift Next · Settings",
            Self::Hint => "Lexift Next · Hint",
            Self::Overlay => "Lexift Next · Overlay",
        }
    }

    fn position(self, screen: &str) -> anyhow::Result<Rect> {
        let monitor = match screen {
            "cursor" => Monitor::at_cursor()?,
            "primary" | "secondary" => Monitor::all()?
                .into_iter()
                .find(|display| display.is_primary() == (screen == "primary"))
                .context("display unavailable")?,
            _ => bail!("invalid display"),
        };
        Ok(match self {
            Self::Panel => monitor.position(568, 92, 0.23),
            Self::Settings => monitor.position(540, 260, 0.5),
            Self::Hint => monitor.position(288, 72, 0.88),
            Self::Overlay => monitor.position(640, 400, 0.5),
        })
    }
}

#[derive(Default)]
struct Counts {
    created: Cell<usize>,
    released: Cell<usize>,
    inputs: Cell<usize>,
    callbacks: Cell<usize>,
}

/// Tracks the closure itself, independent of the owning view's destructor.
struct Callback(Rc<Counts>);
impl Callback {
    fn new(counts: &Rc<Counts>) -> Self {
        counts.callbacks.set(counts.callbacks.get() + 1);
        Self(counts.clone())
    }
}
impl Drop for Callback {
    fn drop(&mut self) {
        self.0.callbacks.set(self.0.callbacks.get() - 1);
    }
}

struct Session {
    language: Language,
    counts: Rc<Counts>,
    handles: Vec<(Kind, WindowHandle<Root>)>,
}

impl Session {
    fn find(&mut self, kind: Kind, cx: &mut AsyncApp) -> Option<WindowHandle<Root>> {
        cx.update(|cx| self.handles.retain(|(_, handle)| handle.read(cx).is_ok()));
        self.handles
            .iter()
            .find(|(key, _)| *key == kind)
            .map(|(_, handle)| *handle)
    }

    async fn perform(&mut self, command: &str, cx: &mut AsyncApp) -> anyhow::Result<Value> {
        if matches!(command, "suspend" | "resume") {
            surface::set_rendering(cx, command == "resume").await?;
            return Ok(json!({"rendering":cx.update(|cx|cx.graphical_environment().is_some())}));
        }
        if command == "stats" {
            let counts = &self.counts;
            return Ok(json!({
                "windows":cx.update(|cx|cx.windows().len()),
                "rendering":cx.update(|cx|cx.graphical_environment().is_some()),
                "created":counts.created.get(), "released":counts.released.get(),
                "callbacks":counts.callbacks.get(), "inputs":counts.inputs.get(),
            }));
        }
        let tokens = command.split_ascii_whitespace().collect::<Vec<_>>();
        ensure!(tokens.len() >= 2, "expected action and surface");
        let kind = Kind::parse(tokens[1])?;
        let previous = self.find(kind, cx);
        let screen = tokens.get(2).copied().unwrap_or("cursor");
        if tokens[0] == "open" {
            ensure!(previous.is_none(), "already open");
            let source = (kind == Kind::Panel).then(Foreground::capture).flatten();
            let bounds = kind.position(screen)?;
            let counts = self.counts.clone();
            let language = self.language;
            let handle = surface::open(
                cx,
                kind.role(),
                kind.title(),
                bounds,
                WindowOptions::default(),
                move |window, cx| {
                    cx.new(|cx| Sample::new(kind, source, counts, language, window, cx))
                },
            )
            .await?;
            self.handles.push((kind, handle));
            return Ok(json!({}));
        }
        if tokens[0] == "status" && previous.is_none() {
            return Ok(json!({"visible":false}));
        }
        let handle = previous.context("window closed")?;
        handle.update(cx, |root, window, cx| {
            let view = root
                .view()
                .clone()
                .downcast::<Sample>()
                .ok()
                .context("sample missing")?;
            match tokens.as_slice() {
                ["close", _] => view.read(cx).dismiss(window)?,
                ["status", _] => return view.read(cx).status(window, cx),
                ["move", _, _] => surface::place(window, cx, kind.position(screen)?)?,
                ["place", _, x, y, w, h] => {
                    let rect = Rect::new(x.parse()?, y.parse()?, w.parse()?, h.parse()?);
                    ensure!(
                        (160..=4096).contains(&rect.width())
                            && (60..=2160).contains(&rect.height()),
                        "invalid size"
                    );
                    surface::place(window, cx, rect)?;
                }
                ["pass", "overlay", flag] => {
                    NativeWindow::from_window(window)?.set_passthrough(switch(flag)?)?
                }
                ["exclude", _, flag] => {
                    NativeWindow::from_window(window)?.set_capture_exclusion(switch(flag)?)?
                }
                ["animate", "overlay", count] => {
                    let count = count.parse::<u32>()?;
                    ensure!((1..=240).contains(&count), "invalid frame count");
                    view.update(cx, |sample, cx| sample.start_animation(count, window, cx));
                }
                _ => bail!("invalid command"),
            }
            Ok(json!({}))
        })?
    }
}

fn switch(value: &str) -> anyhow::Result<bool> {
    match value {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => bail!("expected on or off"),
    }
}

pub(super) fn serve(language: Language, cx: &mut App) {
    // stdin and blocking stdout never run in the rendering loop. One in-flight
    // request bounds both memory and the number of pending UI operations.
    let (send, receive) = async_channel::bounded::<String>(1);
    let (respond, replies) = async_channel::bounded::<Value>(1);
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        let mut output = std::io::stdout().lock();
        if writeln!(output, "{}", json!({"ready":true}))
            .and_then(|_| output.flush())
            .is_err()
        {
            return;
        }
        loop {
            let mut line = String::new();
            if !matches!(input.by_ref().take(256).read_line(&mut line), Ok(1..=255)) {
                break;
            }
            let command = line.trim();
            let quit = command == "quit";
            if !quit && send.send_blocking(command.to_string()).is_err() {
                break;
            }
            let reply = if quit {
                json!({"ok":true})
            } else if let Ok(value) = replies.recv_blocking() {
                value
            } else {
                break;
            };
            if writeln!(output, "{reply}")
                .and_then(|_| output.flush())
                .is_err()
                || quit
            {
                break;
            }
        }
    });
    cx.spawn(async move |cx| {
        let mut session = Session {
            language,
            counts: Rc::default(),
            handles: Vec::with_capacity(4),
        };
        while let Ok(command) = receive.recv().await {
            let response = match session.perform(&command, cx).await {
                Ok(mut value) => {
                    value["ok"] = json!(true);
                    value
                }
                Err(error) => json!({"ok":false,"error":error.to_string()}),
            };
            if respond.send(response).await.is_err() {
                break;
            }
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}
