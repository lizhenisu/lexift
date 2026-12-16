//! WGC callbacks notify but never own a window handle, view, or video frame.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem},
    core::Result,
};

pub(super) struct Notice {
    pending: AtomicBool,
    closed: AtomicBool,
    wake: Box<dyn Fn() + Send + Sync>,
}
impl Notice {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            pending: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            wake: Box::new(wake),
        })
    }
    pub(super) fn signal(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            (self.wake)()
        }
    }
    pub fn consume(&self) -> bool {
        self.pending.store(false, Ordering::Release);
        !self.closed.load(Ordering::Acquire)
    }
}

pub(super) struct Subscription {
    pool: Direct3D11CaptureFramePool,
    item: GraphicsCaptureItem,
    frame: i64,
    closed: i64,
}
impl Subscription {
    pub fn new(
        pool: &Direct3D11CaptureFramePool,
        item: &GraphicsCaptureItem,
        notice: &Arc<Notice>,
    ) -> Result<Self> {
        let weak = Arc::downgrade(notice);
        let frame = pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            if let Some(owner) = weak.upgrade() {
                owner.signal()
            }
            Ok(())
        }))?;
        let weak = Arc::downgrade(notice);
        let closed = item
            .Closed(&TypedEventHandler::new(move |_, _| {
                if let Some(owner) = weak.upgrade() {
                    owner.closed.store(true, Ordering::Release);
                    owner.signal()
                }
                Ok(())
            }))
            .inspect_err(|_| {
                let _ = pool.RemoveFrameArrived(frame);
            })?;
        Ok(Self {
            pool: pool.clone(),
            item: item.clone(),
            frame,
            closed,
        })
    }
}
impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.pool.RemoveFrameArrived(self.frame);
        let _ = self.item.RemoveClosed(self.closed);
    }
}
