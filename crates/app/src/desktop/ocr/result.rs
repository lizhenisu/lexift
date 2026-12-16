use super::*;
#[cfg(not(feature = "native-tests"))]
use lexift_platform::clipboard;

const MAX_PENDING_COPIES: usize = 1;
static ACTIVE_COPIES: AtomicUsize = AtomicUsize::new(0);
struct Layout {
    requested: Option<(i32, i32)>,
}

fn place(
    state: &mut Layout,
    wanted: i32,
    window: &mut Window,
    cx: &mut App,
) -> std::io::Result<()> {
    let Some((width, height)) = state.requested else {
        return Ok(());
    };
    let old = NativeWindow::from_window(window)?.bounds()?;
    let monitor = Monitor::at_point(old.x() + old.width() / 2, old.y() + old.height() / 2)?;
    let expected = monitor.position(width, height, 0.);
    if expected.width().abs_diff(old.width()) > 2 || expected.height().abs_diff(old.height()) > 2 {
        state.requested = None;
        return Ok(());
    }
    let size = monitor.position(width, wanted, 0.);
    let work = monitor.work_area();
    let top = (old.y()).clamp(work.y(), work.y() + work.height() - size.height());
    let bounds = Rect::new(old.x(), top, old.width(), size.height());
    if old != bounds {
        surface::place(window, cx, bounds)?;
    }
    state.requested = Some((width, wanted));
    Ok(())
}

fn copy(
    view: &Entity<OcrResult>,
    ticket: ui::CopyTicket,
    window: &mut Window,
    cx: &mut App,
    #[cfg(feature = "native-tests")] evidence: Option<std::path::PathBuf>,
) {
    use ui::CopyFeedback;
    let Some(text) = view.read(cx).copy_text(ticket) else {
        return;
    };
    let front = Foreground::capture()
        .filter(|_| NativeWindow::from_window(window).is_ok_and(|w| w.is_foreground()));
    let Some((owner, permit)) =
        front.zip(context::Permit::acquire(&ACTIVE_COPIES, MAX_PENDING_COPIES))
    else {
        view.update(cx, |v, cx| v.finish_copy(ticket, CopyFeedback::Failed, cx));
        return;
    };
    #[cfg(not(feature = "native-tests"))]
    let stamp = clipboard::version();
    let weak = view.downgrade();
    cx.spawn(async move |cx| {
        let feedback = cx
            .background_spawn(async move {
                let _permit = permit;
                if Foreground::capture() != Some(owner) {
                    return CopyFeedback::Failed;
                }
                #[cfg(feature = "native-tests")]
                {
                    use sha2::{Digest, Sha256};
                    if let Some(dir) = evidence {
                        let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
                        let pending = dir.join("ocr-copy.tmp");
                        if std::fs::write(&pending, digest)
                            .and_then(|_| std::fs::rename(pending, dir.join("ocr-copy.sha256")))
                            .is_ok()
                        {
                            return CopyFeedback::Copied;
                        }
                    }
                    CopyFeedback::Failed
                }
                #[cfg(not(feature = "native-tests"))]
                match stamp
                    .ok_or(clipboard::Error::Unavailable)
                    .and_then(|version| clipboard::write_text_if_active(version, &text, owner))
                {
                    Ok(_) => CopyFeedback::Copied,
                    Err(clipboard::Error::Changed) => CopyFeedback::ClipboardChanged,
                    Err(_) => CopyFeedback::Failed,
                }
            })
            .await;
        let _ = weak.update(cx, |view, cx| view.finish_copy(ticket, feedback, cx));
    })
    .detach();
}

fn options() -> WindowOptions {
    WindowOptions {
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}

impl Desktop {
    pub(super) async fn open_ocr_progress(
        &self,
        id: u64,
        monitor: Monitor,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<Handle> {
        let title = cx.update(|cx| {
            cx.global::<Appearance>()
                .language()
                .text("Lexift Next · 正在识别", "Lexift Next · Recognizing text")
        });
        let bounds = monitor.position(ui::PROGRESS_WIDTH, ui::PROGRESS_HEIGHT, 0.75);
        let dispatch = self.dispatch.clone();
        surface::open(
            cx,
            WindowRole::SelectionToolbar,
            title,
            bounds,
            options(),
            move |window, cx| {
                windows::sync_appearance(window, cx);
                let progress = cx.new(OcrProgress::new);
                progress.focus_handle(cx).focus(window, cx);
                window
                    .subscribe(&progress, cx, move |_, event: &ui::Event, window, _| {
                        if *event == ui::Event::Close {
                            let _ = dispatch.try_send(ActionRequest::Ocr(Input::Cancel(id)));
                            window.remove_window();
                        }
                    })
                    .detach();
                progress
            },
        )
        .await
    }

    pub(super) async fn ocr_error(
        &mut self,
        err: Error,
        monitor: Monitor,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        #[cfg(feature = "native-tests")]
        {
            self.ocr.fixture = None;
        }
        self.ocr.retry_source = Foreground::capture();
        self.open_result(ui::View::Failed(err), monitor, cx).await
    }

    pub(in crate::desktop) async fn open_result(
        &mut self,
        initial: ui::View,
        monitor: Monitor,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if let Some(prior) = self.ocr.output.take() {
            let _ = prior.update(cx, |_, w, _| w.remove_window());
        }
        let title = cx.update(|cx| {
            cx.global::<Appearance>()
                .language()
                .text("Lexift Next · 识别结果", "Lexift Next · Recognized text")
        });
        let bounds = monitor.position(ui::WIDTH, ui::HEIGHT, 0.37);
        let dispatch = self.dispatch.clone();
        #[cfg(feature = "native-tests")]
        let evidence = self.profile.evidence.clone();
        // GPUI can render and emit a size suggestion before the host assigns
        // physical monitor coordinates. Only compare against native geometry
        // after preparation, or the provisional frame looks like a user resize.
        let ready = std::rc::Rc::new(std::cell::Cell::new(false));
        let mounted = ready.clone();
        let handle = surface::open(
            cx,
            WindowRole::Translation,
            title,
            bounds,
            options(),
            move |window, cx| {
                windows::sync_appearance(window, cx);
                let view = cx.new(|cx| OcrResult::new(initial, window, cx));
                view.focus_handle(cx).focus(window, cx);
                let mut state = Layout {
                    requested: Some((ui::WIDTH, ui::HEIGHT)),
                };
                window
                    .subscribe(
                        &view,
                        cx,
                        move |view, event: &ui::Event, window, cx| match *event {
                            ui::Event::Drag => {
                                let _ =
                                    NativeWindow::from_window(window).and_then(|n| n.start_drag());
                            }
                            ui::Event::Resize(h) => {
                                if mounted.get() {
                                    let _ = place(&mut state, h, window, cx);
                                }
                            }
                            ui::Event::Close => window.remove_window(),
                            ui::Event::Copy(ticket) => copy(
                                &view,
                                ticket,
                                window,
                                cx,
                                #[cfg(feature = "native-tests")]
                                evidence.clone(),
                            ),
                            event => {
                                if dispatch
                                    .try_send(ActionRequest::Ocr(Input::Result(
                                        window.window_handle(),
                                        event,
                                    )))
                                    .is_err()
                                {
                                    let msg =
                                        cx.global::<Appearance>().language().label(Msg::QueueFull);
                                    window.push_notification(
                                        feedback(NotificationType::Error, msg),
                                        cx,
                                    );
                                }
                            }
                        },
                    )
                    .detach();
                view
            },
        )
        .await?;
        handle.update(cx, |root, window, cx| {
            let result = NativeWindow::from_window(window)
                .and_then(|n| n.configure_translation(ui::MIN_WIDTH, ui::MIN_HEIGHT));
            if result.is_err() {
                window.remove_window();
            } else if let Ok(view) = root.view().clone().downcast::<OcrResult>() {
                ready.set(true);
                view.update(cx, |v, cx| v.remeasure(cx));
            }
            result
        })??;
        self.ocr.output = Some(handle);
        Ok(())
    }

    pub(super) async fn result_action(
        &mut self,
        owner: AnyWindowHandle,
        event: ui::Event,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(handle) = self
            .ocr
            .output
            .filter(|h| AnyWindowHandle::from(*h) == owner)
        else {
            return Ok(());
        };
        let Some(view) = cx.update(|cx| {
            handle
                .read(cx)
                .ok()?
                .view()
                .clone()
                .downcast::<OcrResult>()
                .ok()
        }) else {
            return Ok(());
        };
        match event {
            ui::Event::Settings => self.open_settings(Some(Page::Ocr), cx).await?,
            ui::Event::Translate => {
                let text = cx.update(|cx| view.read(cx).translation_text(cx));
                if let Some(text) = text {
                    self.translate_recognized(text.to_string(), Monitor::at_cursor()?, None, cx)
                        .await?;
                }
            }
            ui::Event::Retry => {
                #[cfg(feature = "native-tests")]
                if self.ocr.fixture == Some(entry::OcrFixture::Failed) {
                    handle.update(cx, |_, w, cx| {
                        view.update(cx, |v, cx| {
                            v.set_view(ui::View::Ready(SAMPLE.to_owned()), w, cx)
                        })
                    })?;
                    self.ocr.fixture = Some(entry::OcrFixture::Ready);
                    return Ok(());
                }
                let Some(target) = self.ocr.retry_source.take() else {
                    return Ok(());
                };
                let restored = handle.update(cx, |_, w, _| {
                    let ok = Foreground::capture() == Some(target)
                        || NativeWindow::from_window(w)
                            .and_then(|n| target.restore_if_owned(&n))
                            .unwrap_or(false);
                    w.remove_window();
                    ok
                })?;
                if restored {
                    // Let the old topmost client leave the composition before
                    // freezing the source. Never retry onto another foreground.
                    cx.background_executor()
                        .timer(Duration::from_millis(35))
                        .await;
                    let next = Invocation::capture();
                    if next.source() == Some(target) {
                        self.toggle_ocr(next, cx).await?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    #[cfg(feature = "native-tests")]
    pub(in crate::desktop) async fn test_ocr_result(
        &mut self,
        sample: entry::OcrFixture,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        use entry::OcrFixture;
        self.ocr.fixture = Some(sample);
        let monitor = Monitor::at_cursor()?;
        let value = match sample {
            OcrFixture::Ready => ui::View::Ready(SAMPLE.to_string()),
            OcrFixture::Long => ui::View::Ready([SAMPLE; 80].join("\n")),
            OcrFixture::Failed => ui::View::Failed(Error::NoText),
            OcrFixture::Busy => {
                let id = self.ocr.next();
                self.ocr.output = Some(self.open_ocr_progress(id, monitor, cx).await?);
                return Ok(());
            }
        };
        self.open_result(value, monitor, cx).await
    }
}

#[cfg(feature = "native-tests")]
const SAMPLE: &str = "Morning light\n早上好，你好世界。\n아침 햇살";
