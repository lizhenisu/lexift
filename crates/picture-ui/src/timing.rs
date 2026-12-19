//! Opt-in timing of controlled image windows. No text, pixel, path, window
//! handle or image payload is retained. The final report crosses one channel
//! only after both the window and its last background calculation retire.
use gpui_kit::Window;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

const LIMIT: usize = 512;

#[derive(Clone, Copy)]
pub struct Reading {
    pub epoch: u64,
    pub event: &'static str,
    pub micros: u64,
}

#[derive(Default)]
pub struct Report {
    pub events: Vec<Reading>,
    pub truncated: bool,
}

type SendReport = Box<dyn FnOnce(Report) + Send>;
struct Recorder {
    origin: Instant,
    pause_next_change: AtomicBool,
    report: Mutex<Report>,
    send: Mutex<Option<SendReport>>,
}
impl Recorder {
    fn mark(&self, epoch: u64, event: &'static str) {
        let mut report = self.report.lock().unwrap_or_else(|e| e.into_inner());
        if report.events.len() == LIMIT {
            report.truncated = true;
            return;
        }
        report.events.push(Reading {
            epoch,
            event,
            micros: self.origin.elapsed().as_micros().min(u64::MAX as u128) as u64,
        });
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.mark(0, "released");
        let Some(send) = self
            .send
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        else {
            return;
        };
        let report = std::mem::take(self.report.get_mut().unwrap_or_else(|e| e.into_inner()));
        send(report);
    }
}

#[derive(Clone, Default)]
pub struct Probe(Option<Arc<Recorder>>);

impl Probe {
    pub fn new(pause_next_change: bool, send: impl FnOnce(Report) + Send + 'static) -> Self {
        Self(Some(Arc::new(Recorder {
            origin: Instant::now(),
            pause_next_change: AtomicBool::new(pause_next_change),
            report: Mutex::new(Report::default()),
            send: Mutex::new(Some(Box::new(send))),
        })))
    }

    pub(crate) fn mark(&self, epoch: u64, event: &'static str) {
        if let Some(trace) = &self.0 {
            trace.mark(epoch, event);
        }
    }

    pub(crate) fn pause(&self, epoch: u64, cancel: &AtomicBool) {
        let Some(trace) = &self.0 else { return };
        if !trace.pause_next_change.swap(false, Ordering::AcqRel) {
            return;
        }
        trace.mark(epoch, "delay");
        for _ in 0..200 {
            if cancel.load(Ordering::Acquire) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    pub(crate) fn paint(&self, epoch: u64, window: &mut Window) {
        let Some(trace) = &self.0 else { return };
        trace.mark(epoch, "render");
        let weak = Arc::downgrade(trace);
        // A next-frame callback bounds GPUI presentation time. Actual
        // compositor pixels are checked separately by the native fixture.
        window.on_next_frame(move |_, _| {
            if let Some(trace) = weak.upgrade() {
                trace.mark(epoch, "next_frame");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trace_waits_for_the_last_job_and_bounds_rapid_events() {
        let (send, recv) = std::sync::mpsc::sync_channel(1);
        let view = Probe::new(false, move |report| send.try_send(report).unwrap());
        let worker = view.clone();
        view.mark(1, "scene");
        worker.mark(1, "compute");
        drop(view);
        assert!(recv.try_recv().is_err());
        worker.mark(1, "cancelled");
        drop(worker);
        let complete = recv.try_recv().unwrap();
        assert!(!complete.truncated);
        assert_eq!(complete.events.len(), 4);
        assert_eq!(complete.events[3].event, "released");
        assert!(
            complete
                .events
                .windows(2)
                .all(|w| w[0].micros <= w[1].micros)
        );
        assert!(recv.try_recv().is_err());
        let (send, recv) = std::sync::mpsc::sync_channel(1);
        let view = Probe::new(false, move |report| send.try_send(report).unwrap());
        for _ in 0..1000 {
            view.mark(2, "viewport")
        }
        drop(view);
        let full = recv.try_recv().unwrap();
        assert!(full.truncated);
        assert_eq!(full.events.len(), LIMIT);
    }
}
