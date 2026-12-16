//! One pending picker or encoder per batch. Each successful image is admitted
//! before the next crop begins, so a 256-rectangle plan never buffers 256 crops.
use super::super::{pictures::save::destination::Scope, publication};
use super::*;
use lexift_capture::batch::Area;
use lexift_history::images;
use std::{collections::VecDeque, path::PathBuf};

static EXPORTS: AtomicUsize = AtomicUsize::new(0);
type Artifact = Option<images::Prepared>;
enum Answer {
    Chosen(Result<Option<String>, lexift_picture::Error>),
    Published(u64, Option<Artifact>),
}
struct Pending {
    request: u64,
    result: async_channel::Receiver<Answer>,
    _job: Task<()>,
}

pub(super) struct Queue {
    revision: u64,
    items: VecDeque<(usize, Area)>,
    source: Frozen,
    cursor: Option<lexift_capture::Cursor>,
    folder: Option<PathBuf>,
    stem: String,
    owner: Option<Foreground>,
    pending: Pending,
    stopped: Arc<AtomicBool>,
    failed: bool,
}
impl Drop for Queue {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release)
    }
}

struct File {
    area: Area,
    number: usize,
    target: PathBuf,
    name: String,
    source: Frozen,
    cursor: Option<lexift_capture::Cursor>,
    owner: Foreground,
    stop: Arc<AtomicBool>,
    scope: Scope,
}
impl File {
    fn publish(&self) -> Option<Artifact> {
        let _permit = context::Permit::acquire(&EXPORTS, 1)?;
        let live =
            || !self.stop.load(Ordering::Acquire) && Foreground::capture() == Some(self.owner);
        if !live() {
            return None;
        }
        self.scope.validate(&self.target).ok()?;
        #[cfg(feature = "native-tests")]
        if let Some(root) = &self.scope.root
            && root
                .join(format!("batch-fail-{}", self.number))
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && !m.is_symlink())
        {
            return None;
        }
        #[cfg(feature = "native-tests")]
        if let Some(root) = &self.scope.root
            && root
                .join(format!("batch-pause-{}", self.number))
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && !m.is_symlink())
        {
            // A deterministic mid-export pause for exercising the real Stop
            // command. The production binary has no fixture paths or delay.
            std::thread::sleep(Duration::from_millis(1250));
            if !live() {
                return None;
            }
        }
        let bounds = self.area.bounds;
        let mut session = lexift_annotation::Session::new();
        session.image_source = Some(bounds);
        session.image_cursor = self
            .cursor
            .as_ref()
            .filter(|c| c.intersects(bounds))
            .cloned()
            .map(Arc::new);
        let image =
            Arc::new(lexift_annotation::render(&session, &self.source, bounds, &self.stop).ok()?);
        let asset = lexift_picture::Snapshot::from_session(
            self.source.clone(),
            session,
            lexift_picture::Origin::Screenshot,
        )
        .ok()
        .and_then(|snapshot| {
            images::Prepared::new(
                images::Kind::Screenshot,
                snapshot,
                image.clone(),
                false,
                &self.stop,
            )
            .ok()
        });
        if !live() {
            return None;
        }
        self.scope.validate(&self.target).ok()?;
        publication::Target::publish_unique(
            &self.target,
            format!("{}-{}.png", self.name, self.number),
            &image,
            &self.stop,
            live,
        )
        .ok()?;
        Some(asset)
    }
}

impl Desktop {
    pub(in crate::desktop) async fn capture_multiple(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.studio.active() || self.scrolling.active() || self.recording_busy() {
            self.studio_busy(cx);
            return Ok(());
        }
        self.capture_screen(Invocation::capture(), cx).await?;
        if let Some(freeze) = self.studio.pending.as_mut() {
            freeze.multiple = true
        }
        Ok(())
    }
    pub(super) fn stop_batch(&mut self) {
        if let Some(q) = &self.studio.batch {
            q.stopped.store(true, Ordering::Release)
        }
    }
    pub(super) fn begin_batch(&mut self, cx: &mut AsyncApp) {
        if self.studio.batch.is_some() || self.studio.write.is_some() {
            return;
        }
        let request = self.studio.next();
        let Some(group) = self.studio.live.as_mut() else {
            return;
        };
        if !group.owns_focus(cx) || !group.valid(cx) || group.suspended {
            return;
        }
        let id = group.id;
        let Some(work) = group.board.update(cx, |b, cx| b.begin_batch(cx)) else {
            return;
        };
        if !group.hide(cx) {
            group.board.update(cx, |b, cx| {
                b.batch_finished(work.revision, true, cx);
            });
            if group.suspended {
                self.end_studio(cx)
            }
            return;
        }
        group.board.update(cx, |b, cx| b.pause(cx));
        let owner = Foreground::capture();
        let scope = Scope::new(&self.profile);
        let dispatch = self.dispatch.clone();
        let (tx, result) = async_channel::bounded(1);
        let job = cx.spawn(async move |cx| {
            let choice = scope.select(cx).await;
            if tx.try_send(Answer::Chosen(choice)).is_ok() {
                let _ = dispatch
                    .send(ActionRequest::Studio(Input::Batch(id, request)))
                    .await;
            }
        });
        self.studio.batch = Some(Queue {
            revision: work.revision,
            items: work.items.into(),
            source: work.source,
            cursor: work.cursor,
            folder: None,
            stem: publication::Target::batch_stem(),
            owner,
            pending: Pending {
                request,
                result,
                _job: job,
            },
            failed: false,
            stopped: Arc::new(AtomicBool::new(false)),
        });
    }

    pub(super) async fn batch_ready(
        &mut self,
        id: u64,
        request: u64,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.studio.live.as_ref().is_none_or(|g| g.id != id)
            || self
                .studio
                .batch
                .as_ref()
                .is_none_or(|q| q.pending.request != request)
        {
            return Ok(());
        }
        let Some(mut queue) = self.studio.batch.take() else {
            return Ok(());
        };
        let Some(group) = self.studio.live.as_mut() else {
            return Ok(());
        };
        let board = group.board.clone();
        let revision = queue.revision;
        match queue.pending.result.try_recv() {
            Ok(Answer::Chosen(choice)) => {
                if queue.owner != Foreground::capture() || !group.resume(cx) {
                    self.end_studio(cx);
                    return Ok(());
                }
                queue.owner = Foreground::capture();
                board.update(cx, |b, cx| b.arm(cx));
                match choice {
                    Ok(Some(path)) => queue.folder = Some(path.into()),
                    Ok(None) | Err(lexift_picture::Error::Cancelled) => {}
                    Err(_) => queue.failed = true,
                }
            }
            Ok(Answer::Published(slot, answer)) => {
                let written = answer.is_some();
                let mut history_failed = false;
                if written {
                    let images = &mut self.studio.images;
                    let accepted = answer.flatten().and_then(|asset| {
                        let source = images.origin()?;
                        let ticket = images.begin(source)?;
                        Some(images.complete(ticket, asset))
                    });
                    history_failed = !matches!(accepted, Some(images::Admission::Accepted));
                    self.history_images_changed(cx);
                } else if !queue.stopped.load(Ordering::Acquire) {
                    queue.failed = true
                }
                if written || !queue.stopped.load(Ordering::Acquire) {
                    board.update(cx, |b, cx| {
                        b.batch_item(revision, slot, written, history_failed, cx)
                    });
                }
            }
            Err(_) => queue.failed = true,
        }
        if let (Some(folder), Some(owner)) = (&queue.folder, queue.owner)
            && Some(owner) == Foreground::capture()
            && !queue.stopped.load(Ordering::Acquire)
            && let Some((number, area)) = queue.items.pop_front()
        {
            let request = self.studio.next();
            let slot = area.id;
            let file = File {
                area,
                number,
                target: folder.clone(),
                name: queue.stem.clone(),
                source: queue.source.clone(),
                cursor: queue.cursor.clone(),
                owner,
                stop: queue.stopped.clone(),
                scope: Scope::new(&self.profile),
            };
            let (tx, result) = async_channel::bounded(1);
            let dispatch = self.dispatch.clone();
            let job = cx.spawn(async move |cx| {
                let outcome = cx.background_spawn(async move { file.publish() }).await;
                if tx.try_send(Answer::Published(slot, outcome)).is_ok() {
                    let _ = dispatch
                        .send(ActionRequest::Studio(Input::Batch(id, request)))
                        .await;
                }
            });
            queue.pending = Pending {
                request,
                result,
                _job: job,
            };
            self.studio.batch = Some(queue);
            return Ok(());
        }
        let result = board.update(cx, |b, cx| b.batch_finished(revision, queue.failed, cx));
        if let Some((true, history_failed)) = result {
            self.end_studio(cx);
            let recorded = self
                .profile
                .record(lexift_studio_ui::MULTIPLE, cx)
                .await
                .is_ok();
            self.sync_system(None, cx);
            if !recorded || history_failed {
                self.receipt(Msg::HistorySaveFailed, cx).await?
            }
        }
        Ok(())
    }
}
