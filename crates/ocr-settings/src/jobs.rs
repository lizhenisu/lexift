use super::*;
use lexift_ocr::{Progress, Stage};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Operation {
    Inspect,
    Refresh,
    Acquire(Pack),
    Remove(Pack),
}

impl Operation {
    pub fn pack(self) -> Option<Pack> {
        match self {
            Self::Acquire(pack) | Self::Remove(pack) => Some(pack),
            _ => None,
        }
    }

    pub fn allowed(self, status: &OcrStatus, snapshot: Option<Resources>) -> bool {
        if status.capture_busy {
            return false;
        }
        let Some(resources) = snapshot else {
            return matches!(self, Self::Inspect | Self::Refresh);
        };
        let pending = resources.base.status == Status::PendingRemoval;
        match self {
            Self::Inspect | Self::Refresh => true,
            Self::Acquire(pack) => {
                !pending
                    && !matches!(status.source, Source::Offline)
                    && (pack == Pack::Base || resources.base.ready())
                    && !resources.get(pack).ready()
            }
            Self::Remove(pack) => !pending && resources.get(pack).status != Status::Missing,
        }
    }
}

enum Message {
    Progress(Progress),
    Done {
        resources: Option<Resources>,
        error: Option<Error>,
    },
}

pub(super) struct Job {
    pub operation: Operation,
    pub progress: Option<Progress>,
    cancelled: Arc<AtomicBool>,
    wake: mpsc::SyncSender<()>,
    _task: Task<()>,
}

impl Job {
    pub fn interrupted(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        let _ = self.wake.try_send(());
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn execute(
    status: OcrStatus,
    operation: Operation,
    cancel: &AtomicBool,
    wake: mpsc::Receiver<()>,
    output: async_channel::Sender<Message>,
) {
    let engine = &status.engine;
    let result = if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        match operation {
            Operation::Inspect => engine.resources(),
            Operation::Refresh => match engine.refresh() {
                Ok(snapshot) if snapshot.base.status == Status::PendingRemoval => {
                    engine.cleanup_pending()
                }
                other => other,
            },
            Operation::Remove(pack) => engine.remove(pack),
            Operation::Acquire(pack) => {
                let publish = |progress: Progress| {
                    if !cancel.load(Ordering::Acquire) {
                        let _ = output.force_send(Message::Progress(progress));
                    }
                };
                match status.source {
                    Source::Offline => Err(Error::Unsupported),
                    Source::Remote => engine.download(pack, cancel, publish),
                    Source::Archives { base, korean } => {
                        let file = if pack == Pack::Base { base } else { korean };
                        engine.install(pack, &file, cancel, |progress| {
                            publish(progress);
                            if progress.received == 0 && progress.stage == Stage::Transfer {
                                let _ = wake.recv_timeout(Duration::from_millis(1200));
                            }
                        })
                    }
                }
            }
        }
    };
    let error = result.as_ref().err().copied();
    let resources = result.ok().or_else(|| {
        if matches!(operation, Operation::Inspect) || output.is_closed() {
            return None;
        }
        engine.resources().ok()
    });
    // There is only one producer. The terminal message supersedes any
    // unrendered progress, even when the settings window was not visible.
    let _ = output.force_send(Message::Done { resources, error });
}

impl OcrSettings {
    pub(super) fn start(
        &mut self,
        operation: Operation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(status) = cx.try_global::<OcrStatus>().cloned() else {
            return;
        };
        if self.is_busy() || !operation.allowed(&status, self.resources) {
            return;
        }
        self.epoch = self.epoch.wrapping_add(1);
        self.failure = None;
        let epoch = self.epoch;
        let (output, input) = async_channel::bounded(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        let (wake, waiting) = mpsc::sync_channel(1);
        let task = cx.spawn_in(window, async move |owner, cx| {
            let _worker = cx.background_spawn(async move {
                execute(status, operation, &stop, waiting, output);
            });
            loop {
                let message = input.recv().await.unwrap_or(Message::Done {
                    resources: None,
                    error: Some(Error::Runtime),
                });
                let done = matches!(message, Message::Done { .. });
                let valid = cx
                    .update(|_, cx| {
                        owner
                            .update(cx, |this, cx| {
                                if this.epoch != epoch || this.job.is_none() {
                                    return false;
                                }
                                match message {
                                    Message::Progress(progress) => {
                                        if let Some(job) = &mut this.job
                                            && !job.interrupted()
                                            && operation.pack() == Some(progress.pack)
                                        {
                                            job.progress = Some(progress);
                                            cx.notify();
                                        }
                                    }
                                    Message::Done { resources, error } => {
                                        this.job.take();
                                        this.resources = resources;
                                        this.failure = error
                                            .filter(|e| *e != Error::Cancelled)
                                            .map(|e| (operation, e));
                                        cx.emit(OcrEvent::Resources(resources));
                                        cx.emit(OcrEvent::ResourceBusy(false));
                                        cx.notify();
                                    }
                                }
                                true
                            })
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if !valid || done {
                    break;
                }
            }
        });
        self.job = Some(Job {
            operation,
            progress: None,
            cancelled,
            wake,
            _task: task,
        });
        cx.emit(OcrEvent::ResourceBusy(true));
        cx.notify();
    }

    pub(super) fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = &self.job
            && matches!(job.operation, Operation::Acquire(_))
        {
            job.cancel();
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Message, Operation, execute};
    use crate::{Error, LocalOcr, OcrStatus, Pack, Status};
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        time::Duration,
    };

    #[test]
    fn cancellation_during_real_staging_discards_progress_and_temporary_files() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("ocr");
        let state = OcrStatus::new(LocalOcr::new(path.clone()), true, None, false).with_archives(
            temp.path().join("never-open-base"),
            temp.path().join("never-open-korean"),
        );
        let cancel = Arc::new(AtomicBool::new(false));
        let token = cancel.clone();
        let (interrupt, waiting) = mpsc::sync_channel(1);
        let (sender, receiver) = async_channel::bounded(1);
        let worker = std::thread::spawn(move || {
            execute(
                state,
                Operation::Acquire(Pack::Base),
                &token,
                waiting,
                sender,
            )
        });
        let timer = std::time::Instant::now();
        while receiver.is_empty() {
            assert!(timer.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(std::fs::read_dir(&path).unwrap().next().is_some());
        cancel.store(true, Ordering::Release);
        interrupt.try_send(()).unwrap();
        worker.join().unwrap();
        let Message::Done { resources, error } = receiver.try_recv().unwrap() else {
            panic!("stale progress")
        };
        assert_eq!(error, Some(Error::Cancelled));
        assert_eq!(resources.unwrap().base.status, Status::Missing);
        assert!(receiver.is_closed() && receiver.is_empty());
        assert_eq!(std::fs::read_dir(path).unwrap().count(), 0);
    }
}
