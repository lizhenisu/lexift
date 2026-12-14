//! Geometry-only, one in-flight query and one replaceable pending point.
use super::{Board, Physical, Rect};
use gpui_kit::{AppContext, Context, Task};
use lexift_capture::{ElementQuery, ElementQueryResult, Graph, Navigation, WindowCandidate};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// The host validates the frozen native owner again in the worker.
pub trait Elements: Send + Sync {
    fn prepare(&self, cancelled: &AtomicBool) -> bool;
    fn query(&self, point: ElementQuery, cancelled: &AtomicBool) -> Option<ElementQueryResult>;
    fn retire(&self);
}

pub(super) struct Targets {
    windows: Vec<WindowCandidate>,
    provider: Option<Arc<dyn Elements>>,
    stop: Arc<AtomicBool>,
    session: u64,
    serial: u64,
    desktop: Rect,
    pub(super) windows_only: bool,
    fallback: Option<Rect>,
    element: Option<Rect>,
    leaf: Option<(WindowCandidate, Rect, Instant)>,
    nav: Navigation,
    last: Option<ElementQuery>,
    pending: Option<ElementQuery>,
    started: bool,
    worker: Option<Task<()>>,
}

impl Drop for Targets {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(provider) = &self.provider {
            provider.retire()
        }
    }
}

impl Targets {
    pub(super) fn new(
        session: u64,
        windows: Vec<WindowCandidate>,
        provider: Option<Arc<dyn Elements>>,
        desktop: Rect,
    ) -> Self {
        Self {
            session,
            windows,
            provider,
            desktop,
            serial: 0,
            windows_only: false,
            fallback: None,
            element: None,
            leaf: None,
            nav: Navigation::default(),
            stop: Arc::default(),
            last: None,
            pending: None,
            started: false,
            worker: None,
        }
    }
    pub(super) fn leave_live(&mut self) {
        // The desktop still owns the live frame and its query broker. Cancel
        // this view's task but retain the broker for a later return to live.
        self.provider = None;
    }
    pub(super) fn highlighted(&self) -> Option<Rect> {
        self.element.or(self.fallback)
    }
    pub(super) fn scroll(&mut self, delta: f32) {
        if self.element.is_some() {
            self.element = self.nav.scroll(delta);
        }
    }
    pub(super) fn invalidate(&mut self) {
        self.last = None;
        self.pending = None;
        self.fallback = None;
        self.element = None;
        self.leaf = None;
        self.nav = Default::default();
    }
    pub(super) fn lookup(&mut self, p: Physical, host: usize, cx: &mut Context<Board>) {
        let Some(window) = self
            .windows
            .iter()
            .filter(|item| item.bounds.contains(p))
            .min_by_key(|item| item.order)
            .copied()
        else {
            self.invalidate();
            return;
        };
        self.fallback = window.bounds.intersection(self.desktop);
        if self.windows_only || self.provider.is_none() {
            self.last = None;
            self.element = None;
            self.pending = None;
            self.leaf = None;
            return;
        }
        if self.leaf.is_some_and(|(w, b, at)| {
            w == window && b.contains(p) && at.elapsed() < Duration::from_millis(160)
        }) {
            return;
        }
        self.leaf = None;
        self.element = None;
        self.serial = self.serial.wrapping_add(1);
        let query = ElementQuery {
            session: self.session,
            request: self.serial,
            host: host as u64,
            point: p,
            window,
        };
        self.last = Some(query.clone());
        self.pending = Some(query);
        self.pump(cx);
    }
    fn pump(&mut self, cx: &mut Context<Board>) {
        if self.worker.is_some() {
            return;
        }
        let (Some(query), Some(provider)) = (self.pending.take(), self.provider.clone()) else {
            return;
        };
        let original = query.clone();
        let stop = self.stop.clone();
        let first = !self.started;
        self.started = true;
        let desktop = self.desktop;
        let identity = self.stop.clone();
        self.worker = Some(cx.spawn(async move |weak, cx| {
            let result = cx
                .background_spawn(async move {
                    if first && !provider.prepare(&stop) {
                        return None;
                    }
                    if stop.load(Ordering::Acquire) {
                        return None;
                    }
                    let result = provider.query(query.clone(), &stop)?;
                    if query != result.query || stop.load(Ordering::Acquire) {
                        return None;
                    }
                    let windows = [query.window];
                    let graph = Graph::new(result.elements, &windows);
                    let leaf = if result.leaf {
                        graph.leaf_bounds(&windows, desktop, query.point)
                    } else {
                        None
                    };
                    Some((graph, leaf))
                })
                .await;
            let _ = weak.update(cx, |board, cx| {
                let targets = &mut board.targets;
                if !Arc::ptr_eq(&identity, &targets.stop) {
                    return;
                }
                targets.worker = None;
                if targets.last.as_ref() == Some(&original) {
                    targets.accept(&original, result);
                    cx.notify();
                }
                targets.pump(cx);
            });
        }));
    }
    fn accept(&mut self, query: &ElementQuery, result: Option<(Graph, Option<Rect>)>) {
        if let Some((graph, leaf)) = result {
            self.element = self
                .nav
                .point(&graph, &[query.window], self.desktop, query.point);
            self.leaf = leaf.map(|bounds| (query.window, bounds, Instant::now()));
        } else {
            self.element = None;
            self.leaf = None;
            self.nav = Default::default();
        }
    }
}
