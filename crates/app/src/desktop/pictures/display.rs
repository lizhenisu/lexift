use super::*;

pub(super) fn screen(monitor: Monitor) -> Screen {
    let area = monitor.work_area();
    Screen::new(
        Region::new(
            area.x(),
            area.y(),
            area.x() + area.width(),
            area.y() + area.height(),
        ),
        f64::from(monitor.dpi()) / 96.,
    )
}
pub(super) fn native(area: Region) -> Rect {
    Rect::new(
        area.left,
        area.top,
        area.width() as i32,
        area.height() as i32,
    )
}
pub(super) fn editor_bounds(size: [u32; 2], screen: Screen) -> Rect {
    let [w, h] = ui::editor_size(size, screen.area, screen.scale as f32);
    let a = screen.area;
    Rect::new(
        a.left + ((a.width() - w) / 2) as i32,
        a.top + ((a.height() - h) / 2) as i32,
        w as i32,
        h as i32,
    )
}

/// The producer and the destination have distinct native windows. Until
/// the prepared first frame is shown the producer still owns cancellation.
#[derive(Clone)]
pub(super) struct Transfer {
    owner: Foreground,
    stop: Arc<AtomicBool>,
}

impl Transfer {
    pub(super) fn new(owner: Foreground, stop: Arc<AtomicBool>) -> Self {
        Self { owner, stop }
    }

    fn check(&self) -> Result<(), Error> {
        if self.stop.load(Ordering::Acquire) {
            Err(Error::Cancelled)
        } else if Foreground::capture() != Some(self.owner) {
            Err(Error::Stale)
        } else {
            Ok(())
        }
    }
}

pub(super) struct Opening {
    pub document: Document,
    pub pin: Option<(PinId, PinState)>,
    pub source: Identity,
    pub monitor: Screen,
    pub hidden: bool,
    pub clipboard_pin: bool,
    pub transfer: Option<Transfer>,
}

impl Desktop {
    pub(in crate::desktop) async fn show_scroll_window(
        &mut self,
        document: Document,
        pin: bool,
        origin: images::Origin,
        owner: Foreground,
        stop: Arc<AtomicBool>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if document.origin() != Origin::LongCapture {
            return Err(Error::InvalidSource.into());
        }
        let source = Identity::new(origin, document.origin());
        let transfer = Transfer::new(owner, stop);
        self.mount_bound_picture(document, pin, false, source, Some(transfer), cx)
            .await
    }

    pub(super) async fn mount_picture(
        &mut self,
        document: Document,
        pin: bool,
        hidden: bool,
        source: Identity,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.mount_bound_picture(document, pin, hidden, source, None, cx)
            .await
    }

    pub(super) async fn mount_bound_picture(
        &mut self,
        document: Document,
        pin: bool,
        hidden: bool,
        source: Identity,
        transfer: Option<Transfer>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if let Some(delivery) = &transfer {
            delivery.check()?;
        }
        let monitor = screen(Monitor::at_cursor()?);
        if !pin
            && let Some(entry) = self
                .pictures
                .entries
                .values()
                .find(|entry| entry.pin.is_none())
        {
            if entry.source.origin == source.origin {
                entry
                    .handle
                    .update(cx, |_, window, _| NativeWindow::from_window(window)?.show())??;
                return Ok(());
            }
            return Err(Error::Busy.into());
        }
        let mut opening = Opening {
            // Pins::insert binds the document to Origin::Pin.
            clipboard_pin: pin && document.origin() == Origin::Clipboard,
            document,
            pin: None,
            source,
            monitor,
            hidden,
            transfer,
        };
        if pin {
            let placement = Placement::fit(opening.document.pin_size(), monitor)?;
            let id = self
                .pictures
                .pins
                .insert(opening.document.clone(), placement)?;
            if hidden
                && let Some(change) = self.pictures.pins.request(id, PinAction::HideMarks(true))?
            {
                self.pictures.pins.ack(&change, true);
            }
            let accepted = self.pictures.pins.get(id).ok_or(Error::Stale)?;
            opening.document = accepted.document().clone();
            opening.pin = Some((id, accepted.state()));
        }
        let pin = opening.pin;
        if let Err(error) = self.display_picture(opening, cx).await {
            if let Some((id, _)) = pin {
                self.pictures.pins.discard(id);
            }
            return Err(error);
        }
        Ok(())
    }

    pub(super) async fn display_picture(
        &mut self,
        opening: Opening,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<u64> {
        let Opening {
            document,
            pin,
            source,
            monitor,
            hidden,
            clipboard_pin,
            transfer,
        } = opening;
        let imported = import::imported_window(clipboard_pin, document.origin());
        #[cfg(feature = "native-tests")]
        let source_view = match (source.kind, document.origin()) {
            (Kind::LongImage, Origin::LongCapture) => {
                Some(publication::scroll_proof::Stage::Window)
            }
            (Kind::LongImage, Origin::Pin) => Some(publication::scroll_proof::Stage::Editor),
            _ => None,
        };
        let id = self.pictures.next()?;
        let dispatch = self.dispatch.clone();
        let (role, title, bounds, options) = match pin {
            Some((_, state)) => (
                WindowRole::ImagePin,
                surface::Title::new("Lexift Next · 图片贴图", "Lexift Next · Image pin"),
                native(state.placement.bounds()),
                WindowOptions {
                    window_background: WindowBackgroundAppearance::Transparent,
                    ..Default::default()
                },
            ),
            None => (
                WindowRole::ImageEditor,
                surface::Title::new("Lexift Next · 图片编辑器", "Lexift Next · Image editor"),
                editor_bounds(document.size(), monitor),
                WindowOptions {
                    window_min_size: Some(size(px(440.), px(348.))),
                    ..TitleBar::window_options()
                },
            ),
        };
        let foreground = self.import_owner(cx);
        let (ready, wait) = async_channel::bounded::<Result<(), Error>>(1);
        let ocr = self.profile.saved.ocr_enabled();
        let latest = self.pictures.reading.latest.clone();
        let dimensions = dimensions::reader(&self.profile);
        #[cfg(feature = "native-tests")]
        let probe = if pin.is_some() {
            Default::default()
        } else {
            timing::meter(&self.profile, cx).await
        };
        let handle = surface::prepare(cx, role, title, bounds, options, move |window, cx| {
            windows::sync_appearance(window, cx);
            let owner = cx.new(|cx| {
                let mut editor = match pin {
                    Some((id, state)) => PictureEditor::pin(id, document, state, window, cx),
                    #[cfg(feature = "native-tests")]
                    None => PictureEditor::measured(document, probe, window, cx),
                    #[cfg(not(feature = "native-tests"))]
                    None => PictureEditor::new(document, window, cx),
                };
                editor.set_screen(monitor, cx);
                editor.set_dimension_clipboard(dimensions);
                editor.set_output_enabled(OutputKind::Ocr, ocr, cx);
                if hidden && pin.is_none() {
                    editor.set_marks_hidden(true, cx);
                }
                editor
            });
            if pin.is_none() {
                owner.focus_handle(cx).focus(window, cx);
            }
            let weak = owner.downgrade();
            window.on_window_should_close(cx, move |w, cx| {
                let Some(owner) = weak.upgrade() else {
                    return true;
                };
                owner.update(cx, |editor, cx| editor.request_close(w, cx));
                false
            });
            window
                .subscribe(&owner, cx, move |owner, event: &PictureEvent, w, cx| {
                    let input = match *event {
                        PictureEvent::Ready { .. } => {
                            let _ = ready.try_send(Ok(()));
                            return;
                        }
                        PictureEvent::Failed(failure) => {
                            let _ = ready.try_send(Err(failure));
                            return;
                        }
                        PictureEvent::Menu { client } => {
                            let Ok(bounds) = NativeWindow::from_window(w).and_then(|n| n.bounds())
                            else {
                                return;
                            };
                            Input::Menu(
                                id,
                                lexift_capture::Point {
                                    x: bounds.x().saturating_add(client.x),
                                    y: bounds.y().saturating_add(client.y),
                                },
                            )
                        }
                        PictureEvent::Output(ref job) => {
                            Input::Output(id, job.id, CopyGuard::capture(job, w, cx))
                        }
                        PictureEvent::CancelOutput(request) => Input::CancelOutput(id, request),
                        PictureEvent::Close => Input::Close(id),
                        PictureEvent::PinAction(action) => Input::Window(id, action),
                        PictureEvent::BeginEdit => Input::Edit(id, true),
                        PictureEvent::EndEdit => Input::Edit(id, false),
                        PictureEvent::Freeze => Input::Freeze(id),
                        PictureEvent::Changed { .. } => Input::Changed(id),
                    };
                    if dispatch.try_send(ActionRequest::Pictures(input)).is_err() {
                        match input {
                            Input::Close(_) => w.remove_window(),
                            Input::Output(_, op, _) => {
                                owner.update(cx, |editor, cx| {
                                    editor.finish_output(op, Outcome::Failed(Error::Busy), w, cx)
                                });
                            }
                            _ => {}
                        }
                    } else if let PictureEvent::Output(output) = event
                        && output.kind.recognizes()
                    {
                        latest.posted(&output.cancel);
                    }
                })
                .detach();
            owner
        })
        .await?;
        let mut previous = None;
        let shown = async {
            wait.recv().await??;
            #[cfg(feature = "native-tests")]
            let refuse = clipboard_pin
                && inject_fault(
                    save::destination::Scope::new(&self.profile),
                    "lexift-pin-reveal",
                    cx,
                )
                .await;
            if let Some(delivery) = &transfer {
                #[cfg(feature = "native-tests")]
                if let Some(stage) = source_view
                    && let Some(root) = self.profile.evidence.clone()
                {
                    use crate::desktop::publication::scroll_proof;
                    let pending = delivery.clone();
                    let allowed = cx
                        .background_spawn(async move {
                            scroll_proof::hold(&root, stage, &pending.stop, || {
                                Foreground::capture() == Some(pending.owner)
                            })
                            .is_ok()
                        })
                        .await;
                    if !allowed {
                        delivery.check()?;
                        return Err(Error::Stale.into());
                    }
                }
                delivery.check()?;
            } else if (pin.is_none() || clipboard_pin) && foreground != self.import_owner(cx) {
                return Err(Error::Cancelled.into());
            }
            // The first frame was prepared asynchronously. Keep the hidden
            // window disposable until the original operation is still allowed.
            if imported {
                self.permit_image_import()?;
            }
            let reveal = |cx: &mut AsyncApp| -> anyhow::Result<()> {
                #[cfg(feature = "native-tests")]
                if refuse {
                    return Err(Error::Read.into());
                }
                handle.update(cx, |_, window, _| {
                    let native = NativeWindow::from_window(window)?;
                    if let Some((_, state)) = pin {
                        lexift_platform::pictures::apply(
                            &native,
                            bounds,
                            state.topmost,
                            state.policy.passthrough,
                            false,
                            true,
                            state.shadow,
                        )?;
                    } else {
                        native.show()?;
                    }
                    window.refresh();
                    Ok::<(), std::io::Error>(())
                })??;
                Ok::<(), anyhow::Error>(())
            };
            if clipboard_pin {
                return self.reveal_clipboard_pin(cx, reveal);
            }
            if pin.is_none() {
                previous = self.pause_for_picture(cx)?;
            }
            reveal(cx)
        }
        .await;
        if let Err(error) = shown {
            remove(handle, cx);
            return Err(error);
        }
        self.pictures.entries.insert(
            id,
            Entry {
                handle,
                source,
                pin: pin.map(|p| p.0),
                previous,
            },
        );
        if clipboard_pin {
            self.raise_exported_pin(source.origin, cx);
        }
        self.history_images_changed(cx);
        self.refresh_manager(cx);
        Ok(id)
    }
}
