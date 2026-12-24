//! Single stream ownership. The app receives at most one unconsumed frame
//! and dispatches only changes of geometry or lifetime to the command queue.
use super::*;
use lexift_live_pin::{Frame, Pause, Request, Stream, Update};
use ui::{LiveFrame, LivePause};

pub(super) struct Active {
    pub id: u64,
    _worker: Task<()>,
    _shutdown: Subscription,
}

fn bitmap(frame: Frame) -> Result<LiveFrame, Error> {
    LiveFrame::new(frame.serial, frame.width, frame.height, frame.bgra)
}

#[cfg(feature = "native-tests")]
fn record_retirement(
    scope: save::destination::Scope,
    at_exit: bool,
    orderly: bool,
) -> Result<(), Error> {
    if scope.marker("live-retirement-arm").ok().as_deref() != Some("mixed") {
        return Ok(());
    }
    let name = match (at_exit, orderly) {
        (true, true) => "live-retirement-exit",
        (false, true) => "live-retirement-closed",
        (_, false) => "live-retirement-unverified",
    };
    let file = scope.root.as_ref().ok_or(Error::InvalidSource)?.join(name);
    scope.verify(&file)?;
    std::fs::File::create_new(file)
        .map(drop)
        .map_err(|_| Error::Write)
}

impl Desktop {
    pub(super) fn stop_live_pin(&mut self) {
        if let Some(retirement) = &self.pictures.live_retirement {
            retirement.request();
        }
        self.pictures.live = None;
    }

    // A closed or frozen owner may still be releasing its last WGC surface.
    // Wait only for this session. A timeout cannot release its single-stream
    // permit or allow the next request to steal it.
    pub(in crate::desktop) async fn drain_live_pin(&mut self, cx: &mut AsyncApp) -> bool {
        #[cfg(feature = "native-tests")]
        let at_exit = self.pictures.live.is_some();
        self.stop_live_pin();
        let Some(retirement) = &self.pictures.live_retirement else {
            return true;
        };
        let timeout = cx.background_executor().timer(Duration::from_millis(1250));
        let done = futures_lite::future::race(
            async {
                retirement.wait().await;
                true
            },
            async move {
                timeout.await;
                false
            },
        )
        .await;
        #[cfg(feature = "native-tests")]
        if self.profile.evidence.is_some() {
            let orderly = done && retirement.retired_before_job_close();
            let scope = save::destination::Scope::new(&self.profile);
            // All test evidence is empty and profile-scoped. A missing or
            // failed receipt remains an explicit failure in the harness.
            let _ = cx
                .background_spawn(async move { record_retirement(scope, at_exit, orderly) })
                .await;
        }
        if done {
            self.pictures.live_retirement = None;
        }
        done
    }

    pub(in crate::desktop) fn raise_live_pin(&self, cx: &mut AsyncApp) {
        if let Some(live) = self.pictures.live.as_ref()
            && let Some(entry) = self.pictures.entries.get(&live.id)
        {
            self.raise_exported_pin(entry.source.origin, cx);
        }
    }
    pub(in crate::desktop) async fn pin_live(
        &mut self,
        candidate: lexift_capture::WindowCandidate,
        region: Option<Region>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.pictures.live.is_some() {
            return Err(Error::Busy.into());
        }
        let request = Request::new(candidate, region)?;
        if !self.drain_live_pin(cx).await {
            return Err(Error::Busy.into());
        }
        let stream = Stream::start(request)?;
        let retirement = stream.retirement();
        self.pictures.live_retirement = Some(retirement.clone());
        // Also signal an external app shutdown which bypassed the regular
        // command path. This callback never relies on the desktop inbox.
        let shutdown = cx.update(|cx| {
            cx.on_app_quit(move |_| {
                let retirement = retirement.clone();
                retirement.request();
                async move { retirement.wait().await }
            })
        });
        let timer = cx.background_executor().timer(Duration::from_secs(5));
        let first = futures_lite::future::race(stream.receive(), async move {
            timer.await;
            Update::Ended(lexift_live_pin::Failure::Unavailable)
        })
        .await;
        let first = match first {
            Update::Frame(frame) => bitmap(frame)?,
            Update::Pause(_) => return Err(Error::InvalidSource.into()),
            Update::Ended(reason) => return Err(reason.into()),
        };
        let copy = first.clone();
        let document = cx
            .background_spawn(async move { copy.document(Origin::LiveFrame) })
            .await?;
        let source = Identity::new(
            self.studio.images.origin().ok_or(Error::Limit)?,
            Origin::LiveFrame,
        );
        self.mount_picture(document, true, false, source, cx)
            .await?;
        let (&id, entry) = self
            .pictures
            .entries
            .iter()
            .find(|(_, entry)| entry.source.origin == source.origin)
            .ok_or(Error::Stale)?;
        let handle = entry.handle;
        let mut dimensions = first.dimensions();
        let Some(owner) = view(handle, cx) else {
            self.remove_picture(id, cx);
            return Err(Error::Stale.into());
        };
        if !owner.update(cx, |editor, cx| editor.start_live(first, cx)) {
            self.remove_picture(id, cx);
            return Err(Error::Render.into());
        }
        let owner = owner.downgrade();
        let dispatch = self.dispatch.clone();
        let task = cx.spawn(async move |cx| {
            loop {
                match stream.receive().await {
                    Update::Frame(frame) => {
                        let Ok(frame) = bitmap(frame) else {
                            break;
                        };
                        let size = frame.dimensions();
                        if size != dimensions {
                            let change = ActionRequest::Pictures(Input::LiveSize(id, size));
                            if dispatch.send(change).await.is_err() {
                                return;
                            }
                            dimensions = size;
                        }
                        if !owner
                            .update(cx, |v, cx| v.push_frame(frame, cx))
                            .unwrap_or(false)
                        {
                            return;
                        }
                    }
                    Update::Pause(why) => {
                        let notice = match why {
                            Pause::Minimized => LivePause::Minimized,
                            Pause::OutsideClient => LivePause::OutsideClient,
                            Pause::Limit => LivePause::Limit,
                        };
                        if owner.update(cx, |v, cx| v.pause_live(notice, cx)).is_err() {
                            return;
                        }
                    }
                    Update::Ended(_) => break,
                }
            }
            let _ = dispatch
                .send(ActionRequest::Pictures(Input::Freeze(id)))
                .await;
        });
        self.pictures.live = Some(Active {
            id,
            _worker: task,
            _shutdown: shutdown,
        });
        self.refresh_manager(cx);
        Ok(())
    }

    pub(super) fn live_size(
        &mut self,
        id: u64,
        size: [u32; 2],
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.pictures.live.as_ref().is_none_or(|live| live.id != id) {
            return Ok(());
        }
        let Some(pin) = self.pictures.entries.get(&id).and_then(|entry| entry.pin) else {
            return Ok(());
        };
        if let Some(change) = self.pictures.pins.live_size(pin, size)? {
            if change.after().capture_hidden
                && self
                    .pictures
                    .owner(pin)
                    .is_some_and(|e| self.borrowed_pin(e.handle))
            {
                // Keep the latest geometry for normal restoration. The borrowed
                // recording window must keep the last presented frame and size.
                self.pictures.pins.ack(&change, true);
                return Ok(());
            }
            self.transitions(vec![change], cx)?;
        }
        Ok(())
    }
    pub(super) async fn freeze_live_pin(
        &mut self,
        id: u64,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.pictures.live.as_ref().is_none_or(|live| live.id != id) {
            return Ok(());
        }
        let Some(entry) = self.pictures.entries.get(&id).copied() else {
            return Ok(());
        };
        let Some(pin) = entry.pin else { return Ok(()) };
        if self
            .pictures
            .menu
            .as_ref()
            .is_some_and(|menu| menu.owner == id)
        {
            self.dismiss_picture_menu(true, cx);
        }
        let Some(owner) = view(entry.handle, cx) else {
            return Ok(());
        };
        let Some(frame) = owner.update(cx, |v, cx| v.stop_live(cx)) else {
            return Ok(());
        };
        let prepared = cx
            .background_spawn(async move { frame.document(Origin::Pin) })
            .await;
        let state = match prepared.and_then(|document| self.pictures.pins.freeze(pin, document)) {
            Ok(state) => state,
            Err(error) => {
                owner.update(cx, |v, cx| v.pause_live(LivePause::Stopped, cx));
                return Err(error.into());
            }
        };
        self.stop_live_pin();
        let document = self
            .pictures
            .pins
            .get(pin)
            .ok_or(Error::Stale)?
            .document()
            .clone();
        let changed = entry.handle.update(cx, |_, w, cx| {
            owner.update(cx, |v, cx| v.freeze_live(document, state, w, cx))
        })?;
        if !changed {
            return Err(Error::Stale.into());
        }
        if !state.capture_hidden || !self.borrowed_pin(entry.handle) {
            pins::apply(entry, state, false, cx)?;
        }
        self.refresh_manager(cx);
        Ok(())
    }
}
