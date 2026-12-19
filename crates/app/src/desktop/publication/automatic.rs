//! A successful copy hands its exact pixels to the application, independently
//! of the capture window. One writer and one waiting image share two slots.
use super::super::{ActionRequest, Dispatch};
use super::{Target, file_name};
use async_channel::{Receiver, Sender};
use gpui_kit::{App, AppContext as _, AsyncApp, Subscription, Task};
use lexift_capture::Image;
use lexift_ui::Msg;
use std::{
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

const LIMIT: usize = 2;

struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn acquire(count: &Arc<AtomicUsize>) -> Option<Self> {
        count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < LIMIT).then_some(n + 1)
            })
            .ok()
            .map(|_| Self(count.clone()))
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct Job {
    target: Target,
    name: String,
    image: Arc<Image>,
    failure: Msg,
    _slot: Slot,
}

#[derive(Clone)]
pub(super) struct Access(Weak<Port>);

struct Port {
    queue: Sender<Job>,
    waiting: Receiver<Job>,
    count: Arc<AtomicUsize>,
    stop: AtomicBool,
    notice: Mutex<Option<Msg>>,
}

impl Port {
    fn channel() -> (Arc<Self>, Receiver<Job>) {
        let (queue, jobs) = async_channel::bounded(LIMIT);
        let port = Arc::new(Self {
            queue,
            waiting: jobs.clone(),
            count: Arc::new(AtomicUsize::new(0)),
            stop: AtomicBool::new(false),
            notice: Mutex::new(None),
        });
        (port, jobs)
    }

    fn report(&self, message: Msg) -> bool {
        self.notice
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(message)
            .is_none()
    }
    fn interrupt(&self) {
        self.queue.close();
        self.stop.store(true, Ordering::Release);
        if self.count.load(Ordering::Acquire) != 0 {
            // A synchronous encoder can still be inside the active write.
            // Drop all not-yet-started pixel references immediately.
            while self.waiting.try_recv().is_ok() {}
            self.report(Msg::AutoSaveInterrupted);
        }
    }
}

impl Target {
    /// Call once, immediately after confirmed copy. Freeze the destination
    /// and filename here, even if a later edit changes the settings.
    pub(in crate::desktop) fn enqueue_auto_save(
        &self,
        frame: &Arc<Image>,
        pinned: bool,
    ) -> Option<Msg> {
        if !self.prefs.auto_save {
            return None;
        }
        let failure = if pinned {
            Msg::PinAutoSaveFailed
        } else {
            Msg::AutoSaveFailed
        };
        let Some(port) = self.automatic.0.upgrade() else {
            return Some(failure);
        };
        let Some(slot) = Slot::acquire(&port.count) else {
            return Some(if pinned {
                Msg::PinAutoSaveBusy
            } else {
                Msg::AutoSaveBusy
            });
        };
        port.queue
            .try_send(Job {
                target: self.clone(),
                name: file_name(&self.prefs),
                image: frame.clone(),
                failure,
                _slot: slot,
            })
            .err()
            .map(|_| failure)
    }
}

impl Job {
    fn run(self, cancel: &AtomicBool) -> Option<Msg> {
        #[cfg(feature = "native-tests")]
        self.delay_fixture();
        let live = || !cancel.load(Ordering::Acquire);
        let outcome = self
            .target
            .quick_named(self.name, &self.image, cancel, live);
        (outcome.is_err() && live()).then_some(self.failure)
    }

    #[cfg(feature = "native-tests")]
    fn delay_fixture(&self) {
        let Ok(root) = self.target.proof() else {
            return;
        };
        let path = root.join("auto-delay");
        let Ok(meta) = path.symlink_metadata() else {
            return;
        };
        if !meta.is_file() || meta.is_symlink() || meta.len() != 4 {
            return;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return;
            }
        }
        if std::fs::read(path).is_ok_and(|bytes| bytes == b"hold") {
            std::thread::sleep(Duration::from_millis(3500));
        }
    }
}

pub(in crate::desktop) struct Automatic {
    port: Arc<Port>,
    finished: Receiver<()>,
    _worker: Task<()>,
    _shutdown: Subscription,
}

impl Automatic {
    pub(in crate::desktop) fn new(dispatch: Dispatch, cx: &mut App) -> Self {
        let (port, jobs) = Port::channel();
        let (done, finished) = async_channel::bounded(1);
        let worker_port = port.clone();
        let worker = cx.background_spawn(async move {
            while let Ok(job) = jobs.recv().await {
                if worker_port.stop.load(Ordering::Acquire) {
                    break;
                }
                if let Some(message) = job.run(&worker_port.stop)
                    && worker_port.report(message)
                {
                    // The desktop checks the pending notice on every wake.
                    // A saturated inbox already guarantees one.
                    let _ = dispatch.try_send(ActionRequest::AutoSaveNotice);
                }
            }
            done.close();
        });
        let shutdown_port = port.clone();
        let shutdown = cx.on_app_quit(move |_| {
            shutdown_port.interrupt();
            async {}
        });
        Self {
            port,
            finished,
            _worker: worker,
            _shutdown: shutdown,
        }
    }

    pub(super) fn access(&self) -> Access {
        Access(Arc::downgrade(&self.port))
    }

    pub(in crate::desktop) fn take_notice(&self) -> Option<Msg> {
        self.port
            .notice
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    /// Give accepted images a bounded chance to finish on a normal quit.
    /// Force-close and teardown use the same publication cancellation guard.
    pub(in crate::desktop) async fn finish(&self, cx: &AsyncApp) -> Option<Msg> {
        self.port.queue.close();
        let timeout = cx.background_executor().timer(Duration::from_secs(2));
        futures_lite::future::race(
            async {
                let _ = self.finished.recv().await;
            },
            timeout,
        )
        .await;
        self.port.interrupt();
        self.take_notice()
    }
}

impl Drop for Automatic {
    fn drop(&mut self) {
        self.port.interrupt();
    }
}

#[cfg(test)]
mod tests {
    use super::{Access, Arc, Image, Msg, Ordering, Port, Target};
    use lexift_capture::{Rect, filename::Prefix, preferences::Preferences};

    fn destination(port: &Arc<Port>) -> Target {
        Target {
            prefs: Preferences {
                auto_save: true,
                prefix: Prefix::parse(" 文档 2.0 ").unwrap(),
                ..Default::default()
            },
            automatic: Access(Arc::downgrade(port)),
            #[cfg(not(feature = "native-tests"))]
            version: None,
            #[cfg(feature = "native-tests")]
            evidence: None,
            #[cfg(feature = "native-tests")]
            kind: "capture",
        }
    }

    fn sample() -> Arc<Image> {
        Arc::new(Image::new(Rect::new(0, 0, 1, 1), vec![12, 17, 78, 120]).unwrap())
    }

    #[test]
    fn limit_counts_the_active_writer_and_preserves_the_original_pixels_and_name() {
        let (port, jobs) = Port::channel();
        let mut target = destination(&port);
        let frame = sample();
        target.prefs.directory = Some("first".into());
        assert_eq!(target.enqueue_auto_save(&frame, false), None);
        let first = jobs.try_recv().unwrap();
        assert!(Arc::ptr_eq(&first.image, &frame));
        target.prefs.prefix = Prefix::default();
        target.prefs.directory = Some("second".into());
        assert!(first.name.starts_with("文档 2.0-"));
        assert_eq!(
            first.target.prefs.directory.as_deref(),
            Some(std::path::Path::new("first"))
        );
        assert_eq!(target.enqueue_auto_save(&frame, true), None);
        assert_eq!(
            target.enqueue_auto_save(&frame, true),
            Some(Msg::PinAutoSaveBusy)
        );
        assert_eq!(
            target.enqueue_auto_save(&frame, false),
            Some(Msg::AutoSaveBusy)
        );
        assert_eq!(Arc::strong_count(&frame), 3);
        assert_eq!(jobs.len(), 1);
        drop(first);
        assert_eq!(target.enqueue_auto_save(&frame, false), None);
        assert_eq!(jobs.try_recv().unwrap().failure, Msg::PinAutoSaveFailed);
        assert!(jobs.try_recv().unwrap().name.starts_with("Lexift-"));
        assert_eq!(port.count.load(Ordering::Acquire), 0);
        assert_eq!(Arc::strong_count(&frame), 1);
    }

    #[test]
    fn disabled_missing_and_closed_destinations_do_not_leak_slots_or_claim_success() {
        let (port, jobs) = Port::channel();
        let mut target = destination(&port);
        let frame = sample();
        target.prefs.auto_save = false;
        assert_eq!(target.enqueue_auto_save(&frame, false), None);
        assert!(jobs.is_empty());
        target.prefs.auto_save = true;
        assert_eq!(target.enqueue_auto_save(&frame, true), None);
        assert_eq!(
            jobs.try_recv().unwrap().run(&port.stop),
            Some(Msg::PinAutoSaveFailed)
        );
        assert_eq!(target.enqueue_auto_save(&frame, false), None);
        assert_eq!(
            jobs.try_recv().unwrap().run(&port.stop),
            Some(Msg::AutoSaveFailed)
        );
        port.queue.close();
        assert_eq!(
            target.enqueue_auto_save(&frame, false),
            Some(Msg::AutoSaveFailed)
        );
        assert_eq!(port.count.load(Ordering::Acquire), 0);
        drop(port);
        assert_eq!(
            target.enqueue_auto_save(&frame, true),
            Some(Msg::PinAutoSaveFailed)
        );
        assert_eq!(Arc::strong_count(&frame), 1);
    }

    #[test]
    fn interrupt_only_warns_while_work_is_unfinished_and_releases_queued_pixels() {
        let (port, jobs) = Port::channel();
        let target = destination(&port);
        let frame = sample();
        assert!(port.report(Msg::AutoSaveFailed));
        assert!(!port.report(Msg::PinAutoSaveFailed));
        assert_eq!(
            port.notice.lock().unwrap().take(),
            Some(Msg::PinAutoSaveFailed)
        );
        assert_eq!(target.enqueue_auto_save(&frame, false), None);
        let item = jobs.try_recv().unwrap();
        let queued = sample();
        let discarded = Arc::downgrade(&queued);
        assert_eq!(target.enqueue_auto_save(&queued, false), None);
        drop(queued);
        assert!(discarded.upgrade().is_some());
        port.interrupt();
        assert!(discarded.upgrade().is_none());
        assert!(jobs.is_empty());
        assert_eq!(
            port.notice.lock().unwrap().take(),
            Some(Msg::AutoSaveInterrupted)
        );
        assert_eq!(item.run(&port.stop), None);
        port.interrupt();
        assert!(port.notice.lock().unwrap().is_none());
        assert_eq!(Arc::strong_count(&frame), 1);
    }
}
