//! Native effects are requested first and committed only after the target
//! acknowledges the exact operation. No native window or capture handle lives here.
use crate::{
    Change, Document, Error, Image, Opacity, Origin, Placement, Policy, Result, Screen, Session,
    Snapshot, Wheel, document::MemoryLedger,
};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

pub const MAX_IMAGE_PINS: usize = 128;
pub const MAX_PIN_BYTES: usize = 512 * 1024 * 1024;
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PinId(u64);
impl PinId {
    pub fn value(self) -> u64 {
        self.0
    }
    fn next() -> Result<Self> {
        NEXT_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .map(Self)
            .map_err(|_| Error::Limit)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinState {
    pub placement: Placement,
    pub policy: Policy,
    pub topmost: bool,
    pub shadow: bool,
    pub hidden: bool,
    pub capture_hidden: bool,
    pub marks_hidden: bool,
}
impl PinState {
    fn new(placement: Placement) -> Self {
        Self {
            placement,
            policy: Policy::default(),
            topmost: true,
            shadow: true,
            hidden: false,
            capture_hidden: false,
            marks_hidden: false,
        }
    }
    pub fn visible(self) -> bool {
        !self.hidden && !self.capture_hidden
    }
    pub fn interactive(self) -> bool {
        self.visible() && !self.policy.passthrough
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PinAction {
    Lock(bool),
    Passthrough(bool),
    Opacity(Opacity),
    Topmost(bool),
    Shadow(bool),
    Hidden(bool),
    CaptureHidden(bool),
    HideMarks(bool),
    Move { dx: i32, dy: i32, screen: Screen },
    Preset(u16),
    Fit,
    Wheel { point: [f64; 2], delta: f64 },
    WorkArea(Screen),
}
impl PinAction {
    fn geometry(self) -> bool {
        matches!(
            self,
            Self::Move { .. } | Self::Preset(_) | Self::Fit | Self::Wheel { .. }
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinTask {
    Copy,
    Save,
    Ocr,
}

#[derive(Clone)]
pub struct Transition {
    id: PinId,
    key: Arc<()>,
    after: PinState,
}
impl Transition {
    pub fn id(&self) -> PinId {
        self.id
    }
    pub fn after(&self) -> PinState {
        self.after
    }
}

pub struct PinOutput {
    id: PinId,
    cancel: Arc<AtomicBool>,
    snapshot: Snapshot,
    published: Option<Arc<Image>>,
    task: PinTask,
    marks: bool,
}
impl PinOutput {
    pub fn id(&self) -> PinId {
        self.id
    }
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }
    pub fn task(&self) -> PinTask {
        self.task
    }
    pub fn cancelled(&self) -> &AtomicBool {
        &self.cancel
    }
    pub fn render(&self) -> Result<Image> {
        crate::check(&self.cancel)?;
        if let Some(frame) = &self.published {
            return Ok((**frame).clone());
        }
        self.snapshot.render_visible(self.marks, &self.cancel)
    }
}

pub struct Pin {
    document: Document,
    live: bool,
    state: PinState,
    pending: Option<Transition>,
    operation: Option<Arc<AtomicBool>>,
    wheel: Wheel,
    drag: Option<Placement>,
}
impl Pin {
    fn new(mut document: Document, state: PinState) -> Self {
        let live = document.origin() == Origin::LiveFrame;
        document.bind_pin();
        Self {
            document,
            live,
            state,
            pending: None,
            operation: None,
            wheel: Wheel::default(),
            drag: None,
        }
    }
    pub fn document(&self) -> &Document {
        &self.document
    }
    pub fn is_live(&self) -> bool {
        self.live
    }
    pub fn state(&self) -> PinState {
        self.state
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.operation.is_some() || self.drag.is_some()
    }
    fn transition(&mut self, id: PinId, after: PinState) -> Transition {
        let token = Transition {
            id,
            key: Arc::new(()),
            after,
        };
        self.pending = Some(token.clone());
        token
    }
    fn abort(&mut self) {
        if let Some(key) = self.operation.take() {
            key.store(true, Ordering::Release);
        }
        self.pending = None;
        self.drag = None;
    }
}
impl Drop for Pin {
    fn drop(&mut self) {
        self.abort();
    }
}

struct Closed {
    identity: Arc<()>,
    published: Option<crate::document::Published>,
    snapshot: Snapshot,
    state: PinState,
}
pub struct Restore {
    id: PinId,
    key: Arc<()>,
    document: Document,
    state: PinState,
}
impl Restore {
    /// Reserve identity before creating a hidden native surface. A failed
    /// first frame leaves the closed record intact for the next attempt.
    pub fn id(&self) -> PinId {
        self.id
    }
    pub fn document(&self) -> &Document {
        &self.document
    }
    pub fn state(&self) -> PinState {
        self.state
    }
}

#[derive(Default)]
pub struct Pins {
    pins: BTreeMap<PinId, Pin>,
    editor: Option<PinId>,
    closed: Option<Closed>,
    retired: bool,
}
impl Pins {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn get(&self, id: PinId) -> Option<&Pin> {
        self.pins.get(&id)
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (PinId, &Pin)> {
        self.pins.iter().map(|(&id, p)| (id, p))
    }
    pub fn len(&self) -> usize {
        self.pins.len()
    }
    pub fn is_empty(&self) -> bool {
        self.pins.is_empty()
    }
    pub fn editing(&self) -> Option<PinId> {
        self.editor
    }
    pub fn resident_bytes(&self) -> usize {
        self.ledger(None, None, true)
    }
    fn ledger(&self, except: Option<PinId>, extra: Option<&Document>, closed: bool) -> usize {
        let mut memory = MemoryLedger::default();
        for (id, pin) in self.iter() {
            if Some(id) != except {
                memory.add(pin.document.frozen(), pin.document.session());
                memory.add_published(pin.document.published.as_ref());
            }
        }
        if closed && let Some(last) = &self.closed {
            memory.add(last.snapshot.frozen(), last.snapshot.session());
            memory.add_published(last.published.as_ref());
        }
        if let Some(doc) = extra {
            memory.add(doc.frozen(), doc.session());
            memory.add_published(doc.published.as_ref());
        }
        memory.bytes
    }
    pub fn can_insert(&self, document: &Document) -> Result<()> {
        if self.retired {
            return Err(Error::Stale);
        }
        if self.len() >= MAX_IMAGE_PINS {
            return Err(Error::Limit);
        }
        if document.origin() == Origin::LiveFrame && self.pins.values().any(|pin| pin.live) {
            return Err(Error::Busy);
        }
        if self.ledger(None, Some(document), true) > MAX_PIN_BYTES {
            return Err(Error::OutOfMemory);
        }
        Ok(())
    }
    /// Reserve the identity for a hidden first frame. Discard it on failed reveal.
    pub fn insert(&mut self, document: Document, placement: Placement) -> Result<PinId> {
        self.can_insert(&document)?;
        if document.pin_size() != placement.source_size() {
            return Err(Error::InvalidSize);
        }
        let id = PinId::next()?;
        self.pins
            .insert(id, Pin::new(document, PinState::new(placement)));
        Ok(id)
    }
    pub fn request(&mut self, id: PinId, action: PinAction) -> Result<Option<Transition>> {
        let pin = self.pins.get_mut(&id).ok_or(Error::Stale)?;
        if pin.busy() {
            return Err(Error::Busy);
        }
        let editing = self.editor == Some(id);
        let mut state = pin.state;
        if state.capture_hidden
            && !matches!(
                action,
                PinAction::CaptureHidden(_)
                    | PinAction::WorkArea(_)
                    | PinAction::Passthrough(false)
            )
        {
            return Err(Error::Busy);
        }
        if state.hidden
            && !matches!(
                action,
                PinAction::Hidden(_)
                    | PinAction::CaptureHidden(_)
                    | PinAction::WorkArea(_)
                    | PinAction::Passthrough(false)
            )
        {
            return Err(Error::InvalidAction);
        }
        if state.policy.passthrough
            && !matches!(
                action,
                PinAction::Passthrough(false)
                    | PinAction::Hidden(_)
                    | PinAction::CaptureHidden(_)
                    | PinAction::WorkArea(_)
            )
        {
            return Err(Error::InvalidAction);
        }
        if action.geometry() && state.policy.locked {
            return Err(Error::Locked);
        }
        if editing
            && (action.geometry()
                || matches!(
                    action,
                    PinAction::Passthrough(true)
                        | PinAction::Opacity(_)
                        | PinAction::Hidden(true)
                        | PinAction::CaptureHidden(true)
                ))
        {
            return Err(Error::Busy);
        }
        match action {
            PinAction::Lock(value) => state.policy.locked = value,
            PinAction::Passthrough(value) => state.policy.passthrough = value,
            PinAction::Opacity(value) => state.policy.opacity = value,
            PinAction::Topmost(value) => state.topmost = value,
            PinAction::Shadow(value) => state.shadow = value,
            PinAction::Hidden(value) => state.hidden = value,
            PinAction::CaptureHidden(value) => state.capture_hidden = value,
            PinAction::HideMarks(value) => state.marks_hidden = value,
            PinAction::Move { dx, dy, screen } => {
                state.placement = state.placement.moved(dx, dy, screen)?
            }
            PinAction::WorkArea(screen) => state.placement = state.placement.rehome(screen)?,
            PinAction::Fit => {
                state.placement =
                    Placement::fit(state.placement.source_size(), state.placement.screen())?
            }
            PinAction::Preset(percent) => state.placement = state.placement.preset(percent)?,
            PinAction::Wheel { point, delta } => {
                let steps = pin.wheel.add_delta(delta);
                if steps == 0 {
                    return Ok(None);
                }
                state.placement = state.placement.wheel(point, steps)?;
            }
        }
        if state == pin.state {
            return Ok(None);
        }
        Ok(Some(pin.transition(id, state)))
    }
    pub fn ack(&mut self, token: &Transition, success: bool) -> bool {
        let Some(pin) = self.pins.get_mut(&token.id) else {
            return false;
        };
        if !pin
            .pending
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(&p.key, &token.key))
        {
            return false;
        }
        pin.pending = None;
        if success {
            pin.state = token.after;
        }
        true
    }

    /// User hide is independent of capture suspension. A failed native transition
    /// leaves that pin unchanged, including when another pin in the batch succeeds.
    pub fn visibility(&mut self, hidden: bool, temporary: bool) -> Result<Vec<Transition>> {
        if self.retired {
            return Err(Error::Stale);
        }
        if self.editor.is_some()
            || self
                .pins
                .values()
                .any(|pin| pin.busy() || (!temporary && pin.state.capture_hidden))
        {
            return Err(Error::Busy);
        }
        let mut changes = Vec::new();
        for (&id, pin) in &mut self.pins {
            let mut state = pin.state;
            if temporary {
                state.capture_hidden = hidden;
            } else {
                state.hidden = hidden;
            }
            if state != pin.state {
                changes.push(pin.transition(id, state));
            }
        }
        Ok(changes)
    }
    /// Recovery may supersede a pending enable. A late native reply cannot
    /// accidentally restore pass-through after the user recovered controls.
    pub fn recover_input(&mut self, only: Option<PinId>) -> Vec<Transition> {
        let mut changes = Vec::new();
        for (&id, pin) in &mut self.pins {
            if only.is_some_and(|target| id != target) {
                continue;
            }
            let mut pending = pin.pending.as_ref().map_or(pin.state, Transition::after);
            if !pending.policy.passthrough {
                continue;
            }
            pending.policy.passthrough = false;
            changes.push(pin.transition(id, pending));
        }
        changes
    }
    pub fn begin_drag(&mut self, id: PinId) -> Result<Placement> {
        let pin = self.pins.get_mut(&id).ok_or(Error::Stale)?;
        if pin.state.policy.locked {
            return Err(Error::Locked);
        }
        if pin.busy() || self.editor == Some(id) || !pin.state.interactive() {
            return Err(Error::Busy);
        }
        pin.drag = Some(pin.state.placement);
        Ok(pin.state.placement)
    }
    pub fn drag_to(&self, id: PinId, dx: i32, dy: i32, screen: Screen) -> Result<Placement> {
        self.pins
            .get(&id)
            .and_then(|p| p.drag)
            .ok_or(Error::Stale)?
            .moved(dx, dy, screen)
    }
    /// Pass None on capture loss/escape. Confirm only the position actually
    /// applied by the native host.
    pub fn finish_drag(&mut self, id: PinId, applied: Option<Placement>) -> Result<Placement> {
        let pin = self.pins.get_mut(&id).ok_or(Error::Stale)?;
        let start = pin.drag.take().ok_or(Error::Stale)?;
        let next = applied.unwrap_or(start);
        if next.source_size() != start.source_size() || next.zoom() != start.zoom() {
            return Err(Error::InvalidSize);
        }
        pin.state.placement = next;
        Ok(next)
    }
    pub fn begin_edit(&mut self, id: PinId) -> Result<&Document> {
        let pin = self.pins.get(&id).ok_or(Error::Stale)?;
        if pin.live {
            return Err(Error::InvalidAction);
        }
        if self.editor.is_some() || pin.busy() || !pin.state.interactive() {
            return Err(Error::Busy);
        }
        self.editor = Some(id);
        Ok(&pin.document)
    }
    pub fn end_edit(&mut self, id: PinId) -> bool {
        if self.editor != Some(id) {
            return false;
        }
        self.editor = None;
        true
    }
    pub fn accept_annotations(
        &mut self,
        id: PinId,
        baseline: &Snapshot,
        session: Session,
    ) -> Result<()> {
        if self.editor != Some(id) {
            return Err(Error::Stale);
        }
        self.adopt(id, baseline, session)
    }
    /// Apply a rendered revision from the owner of this pin, including
    /// transformations performed from the passive pin's context menu.
    pub fn adopt(&mut self, id: PinId, baseline: &Snapshot, session: Session) -> Result<()> {
        let pin = self.pins.get(&id).ok_or(Error::Stale)?;
        if pin.live {
            return Err(Error::InvalidAction);
        }
        if pin.busy() {
            return Err(Error::Busy);
        }
        let old = pin.document.session();
        if pin.state.policy.locked
            && (session.image_orientation != old.image_orientation
                || session.image_scale != old.image_scale
                || session.image_crop != old.image_crop)
        {
            return Err(Error::Locked);
        }
        let crop = session.image_crop != old.image_crop;
        let mut next = pin.document.clone();
        next.accept_annotations(baseline, session)?;
        self.update_document(id, next, crop)
    }
    fn update_document(&mut self, id: PinId, document: Document, crop: bool) -> Result<()> {
        if self.ledger(Some(id), Some(&document), true) > MAX_PIN_BYTES {
            return Err(Error::OutOfMemory);
        }
        let pin = self.pins.get_mut(&id).ok_or(Error::Stale)?;
        let placement = pin.state.placement.reframe(document.pin_size(), crop)?;
        pin.document = document;
        pin.state.placement = placement;
        Ok(())
    }
    pub fn propose(&self, id: PinId, change: Change) -> Result<Option<crate::Candidate>> {
        let pin = self.pins.get(&id).ok_or(Error::Stale)?;
        if pin.live {
            return Err(Error::InvalidAction);
        }
        if pin.busy() || !pin.state.interactive() {
            return Err(Error::Busy);
        }
        if pin.state.policy.locked && pin.document.changes_geometry(change) {
            return Err(Error::Locked);
        }
        pin.document.propose(change)
    }
    pub fn commit(&mut self, id: PinId, ready: crate::Ready) -> Result<Arc<Image>> {
        let pin = self.pins.get(&id).ok_or(Error::Stale)?;
        if pin.busy() || !pin.state.interactive() {
            return Err(Error::Busy);
        }
        let old = pin.document.session();
        let mut next = pin.document.clone();
        let image = next.commit(ready)?;
        let after = next.session();
        let crop = after.image_crop != old.image_crop;
        if pin.state.policy.locked
            && (crop
                || after.image_scale != old.image_scale
                || after.image_orientation != old.image_orientation)
        {
            return Err(Error::Locked);
        }
        self.update_document(id, next, crop)?;
        Ok(image)
    }
    pub fn begin_output(&mut self, id: PinId, task: PinTask) -> Result<PinOutput> {
        if self.pins.get(&id).is_some_and(|p| p.live) {
            return Err(Error::InvalidAction);
        }
        let pin = self.pins.get_mut(&id).ok_or(Error::Stale)?;
        if pin.busy() || !pin.state.interactive() {
            return Err(Error::Busy);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        pin.operation = Some(cancel.clone());
        Ok(PinOutput {
            id,
            cancel,
            task,
            published: (self.editor != Some(id) && task != PinTask::Ocr)
                .then(|| {
                    pin.document
                        .published_image(pin.state.marks_hidden)
                        .cloned()
                })
                .flatten(),
            snapshot: pin.document.snapshot(),
            marks: task != PinTask::Ocr && !pin.state.marks_hidden,
        })
    }
    pub fn current_output(&self, job: &PinOutput) -> bool {
        self.pins.get(&job.id).is_some_and(|pin| {
            pin.operation.as_ref().is_some_and(|marker| {
                Arc::ptr_eq(marker, &job.cancel)
                    && pin.document.current(&job.snapshot)
                    && !marker.load(Ordering::Acquire)
            })
        })
    }
    pub fn finish_output(&mut self, job: &PinOutput) -> bool {
        if !self.current_output(job) {
            return false;
        }
        self.pins.get_mut(&job.id).expect("verified pin").operation = None;
        true
    }
    pub fn cancel_output(&mut self, id: PinId) -> bool {
        let Some(cancel) = self.pins.get_mut(&id).and_then(|p| p.operation.take()) else {
            return false;
        };
        cancel.store(true, Ordering::Release);
        true
    }
    /// Reconcile a change of the source's size. Hide, zoom, lock and pointer
    /// policies all belong to the same host window throughout capture.
    pub fn live_size(&mut self, id: PinId, size: [u32; 2]) -> Result<Option<Transition>> {
        let pin = self.pins.get_mut(&id).ok_or(Error::Stale)?;
        if !pin.live || pin.busy() {
            return Err(Error::Stale);
        }
        let mut state = pin.state;
        if state.placement.source_size() == size {
            return Ok(None);
        }
        state.placement = state
            .placement
            .reframe(size, false)
            .or_else(|_| Placement::fit(size, state.placement.screen()))?;
        Ok(Some(pin.transition(id, state)))
    }
    /// Replace only the source. Ordinary controls and closing semantics become
    /// available after the host hands off the last acknowledged display frame.
    pub fn freeze(&mut self, id: PinId, mut still: Document) -> Result<PinState> {
        let pin = self.pins.get(&id).ok_or(Error::Stale)?;
        if !pin.live || pin.busy() || still.origin() != Origin::Pin {
            return Err(Error::Stale);
        }
        if self.ledger(Some(id), Some(&still), true) > MAX_PIN_BYTES {
            return Err(Error::OutOfMemory);
        }
        let mut state = pin.state;
        state.placement = state
            .placement
            .reframe(still.size(), false)
            .or_else(|_| Placement::fit(still.size(), state.placement.screen()))?;
        still.bind_pin();
        let pin = self.pins.get_mut(&id).ok_or(Error::Stale)?;
        pin.document = still;
        pin.state = state;
        pin.live = false;
        Ok(state)
    }
    /// User closure keeps only the last ordinary still document. An abandoned
    /// first frame or an unconfirmed live window must use discard instead.
    pub fn close(&mut self, id: PinId) -> bool {
        let Some(mut pin) = self.pins.remove(&id) else {
            return false;
        };
        if self.editor == Some(id) {
            self.editor = None;
        }
        pin.abort();
        if pin.live {
            return false;
        }
        let mut state = pin.state;
        state.policy.passthrough = false;
        state.capture_hidden = false;
        state.hidden = false;
        self.closed = Some(Closed {
            identity: Arc::new(()),
            snapshot: pin.document.snapshot(),
            published: pin.document.published.clone(),
            state,
        });
        true
    }
    pub fn discard(&mut self, id: PinId) -> bool {
        if self.editor == Some(id) {
            self.editor = None;
        }
        self.pins.remove(&id).is_some()
    }
    pub fn can_restore(&self) -> bool {
        self.closed.is_some() && !self.retired && self.editor.is_none()
    }
    /// Keep a still reachable pin on its own display even when the request
    /// came from a different one. Use fresh work areas and DPI on every try.
    pub fn prepare_restore_across(
        &self,
        displays: impl IntoIterator<Item = Screen>,
        fallback: Screen,
    ) -> Result<Restore> {
        let placement = self.closed.as_ref().ok_or(Error::Stale)?.state.placement;
        let bounds = placement.bounds();
        let origin = lexift_capture::Point {
            x: bounds.left,
            y: bounds.top,
        };
        let target = displays
            .into_iter()
            .filter_map(|screen| {
                let overlap = bounds.intersection(screen.area)?;
                let visible = u64::from(overlap.width()) * u64::from(overlap.height());
                Some(((screen.area.contains(origin), visible), screen))
            })
            .max_by_key(|(score, _)| *score)
            .map_or(fallback, |(_, screen)| screen);
        self.prepare_restore(target)
    }
    pub fn prepare_restore(&self, screen: Screen) -> Result<Restore> {
        if self.editor.is_some() {
            return Err(Error::Busy);
        }
        let closed = self.closed.as_ref().ok_or(Error::Stale)?;
        let mut document = closed.snapshot.reopen(Origin::Pin)?;
        document.published = closed.published.clone();
        let mut state = closed.state;
        state.placement = state.placement.rehome(screen)?;
        Ok(Restore {
            id: PinId::next()?,
            key: closed.identity.clone(),
            document,
            state,
        })
    }
    /// Failure to create the new window drops only this proposal and preserves
    /// the last-closed record. Successful restoration consumes it exactly once.
    pub fn commit_restore(&mut self, restore: Restore) -> Result<PinId> {
        if !self
            .closed
            .as_ref()
            .is_some_and(|c| Arc::ptr_eq(&c.identity, &restore.key))
        {
            return Err(Error::Stale);
        }
        if self.editor.is_some() {
            return Err(Error::Busy);
        }
        if self.len() >= MAX_IMAGE_PINS {
            return Err(Error::Limit);
        }
        if self.ledger(None, Some(&restore.document), false) > MAX_PIN_BYTES {
            return Err(Error::OutOfMemory);
        }
        let id = restore.id;
        self.pins
            .insert(id, Pin::new(restore.document, restore.state));
        self.closed = None;
        Ok(id)
    }
    pub fn restore(&mut self, screen: Screen) -> Result<PinId> {
        let candidate = self.prepare_restore(screen)?;
        self.commit_restore(candidate)
    }
    pub fn shutdown(&mut self) {
        self.retired = true;
        self.editor = None;
        self.closed = None;
        self.pins.clear();
    }
}
