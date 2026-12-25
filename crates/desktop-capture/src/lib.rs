//! Window and cursor metadata coupled to a physical desktop snapshot.
//! No UI object or document content crosses the geometry service boundary.
use lexift_capture::{Cursor, Frame, Frozen, Layer, Rect, WindowCandidate};
use lexift_capture::{ElementCandidate, ElementQuery, ElementQueryResult, Point};
use lexift_platform::freeze::Desktop;
use std::io;
use std::sync::atomic::AtomicBool;
#[cfg(windows)]
mod cursor;
#[cfg(all(windows, feature = "window-pointer-proof"))]
pub use cursor::proof::window::WindowPointerFixture;
#[cfg(all(windows, feature = "pointer-proof"))]
pub use cursor::proof::{PointerFixture, PointerPose};
#[cfg(windows)]
mod elements;
#[cfg(any(windows, test))]
mod layout;
#[cfg(windows)]
mod native;
pub mod scroll;

#[derive(Clone, Copy, Default, Eq, PartialEq, Debug)]
pub struct Options {
    pub windows: bool,
    pub cursor: bool,
}

/// A recording owner explicitly requests a sample for each eligible frame.
/// Creating the sampler performs no OS work. No cursor handle, image, timer
/// or previous position survives a call. The returned pixels belong to the caller.
#[derive(Default)]
#[non_exhaustive]
pub struct RecordingCursor {}

impl RecordingCursor {
    pub const fn new() -> Self {
        Self {}
    }

    /// Physical destination rectangle, after recording-bound adjustments.
    /// A hidden, unconfirmed or wholly clipped cursor leaves the frame clean.
    pub fn sample(&mut self, region: Rect) -> Option<Cursor> {
        #[cfg(all(windows, not(any(test, feature = "native-tests"))))]
        return cursor::read_recording(region);
        #[cfg(any(not(windows), test, feature = "native-tests"))]
        {
            let _ = region;
            None
        }
    }
}

/// All screen pixels are immutable. An unreliable occlusion sequence
/// disables multi-window selection without invalidating manual cropping.
#[derive(Clone)]
pub struct Scene {
    pub desktop: Desktop,
    pub windows: Vec<WindowCandidate>,
    pub layers: Option<Vec<Layer>>,
    pub cursor: Option<Cursor>,
    #[cfg(windows)]
    threads: std::collections::HashMap<lexift_capture::WindowToken, u32>,
    #[cfg(windows)]
    broker: std::sync::Arc<elements::Broker>,
}

impl Scene {
    pub fn from_desktop(desktop: Desktop) -> Self {
        Self {
            desktop,
            windows: Vec::new(),
            layers: None,
            cursor: None,
            #[cfg(windows)]
            threads: std::collections::HashMap::new(),
            #[cfg(windows)]
            broker: Default::default(),
        }
    }
    pub fn is_current(&self, window: WindowCandidate) -> bool {
        #[cfg(windows)]
        {
            #[cfg(feature = "native-tests")]
            if fixture::process().ok() != Some(window.process_id) {
                return false;
            }
            self.windows.contains(&window)
                && self
                    .threads
                    .get(&window.window)
                    .is_some_and(|&tid| native::matches(window, tid))
        }
        #[cfg(not(windows))]
        {
            let _ = window;
            false
        }
    }
    /// Optional, once per fresh scene, from a background task in parallel
    /// with the host's first paint. Only initializes the COM client. A slow
    /// startup never blocks manual input or extends the point query budget.
    pub fn prepare_queries(&self, cancel: &AtomicBool) -> io::Result<()> {
        #[cfg(windows)]
        return self.broker.wait_ready(cancel);
        #[cfg(not(windows))]
        {
            let _ = cancel;
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    /// Consult a bounded geometry-only helper from an application background
    /// task. On error keep the original window candidate, never a previous
    /// element. On return still verify the active session and request.
    pub fn query(
        &self,
        query: ElementQuery,
        cancel: &AtomicBool,
    ) -> io::Result<ElementQueryResult> {
        #[cfg(windows)]
        {
            if cancel.load(std::sync::atomic::Ordering::Acquire)
                || !query.window.bounds.contains(query.point)
                || !self.is_current(query.window)
            {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let thread = self.threads[&query.window.window];
            let request = elements::Request {
                window: query.window,
                point: query.point,
                thread,
            };
            let hit = self.broker.run(request, cancel)?;
            if !self.is_current(query.window) || cancel.load(std::sync::atomic::Ordering::Acquire) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(ElementQueryResult {
                query,
                elements: hit.nodes,
                leaf: hit.leaf,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (query, cancel);
            Err(io::ErrorKind::Unsupported.into())
        }
    }
    pub fn elements(
        &self,
        window: WindowCandidate,
        point: Point,
        cancel: &AtomicBool,
    ) -> io::Result<Vec<ElementCandidate>> {
        let query = ElementQuery {
            window,
            point,
            session: 0,
            request: 0,
            host: 0,
        };
        self.query(query, cancel).map(|r| r.elements)
    }
    /// Permanently retire pending work, including any helpers held by
    /// retained frame-history clones of this same scene.
    pub fn retire_queries(&self) {
        #[cfg(windows)]
        self.broker.close()
    }
    pub fn frozen(&self) -> lexift_capture::Result<Frozen> {
        Frozen::new(
            self.desktop
                .frames()
                .iter()
                .map(|f| Frame::new(rect(f.bounds()), f.dpi(), f.shared_rgba()))
                .collect::<lexift_capture::Result<Vec<_>>>()?,
        )
    }
}

/// Dispatch only for the private --capture-elements-worker argument.
pub fn serve_worker() -> io::Result<()> {
    #[cfg(windows)]
    return elements::serve();
    #[cfg(not(windows))]
    Err(io::ErrorKind::Unsupported.into())
}

/// One shot, before displaying any selection or toolbar windows. Metadata
/// is best effort. A capture error itself always aborts the complete request.
pub fn snapshot(options: Options) -> io::Result<Scene> {
    #[cfg(windows)]
    {
        #[cfg(feature = "native-tests")]
        fixture::process()?;
        std::thread::scope(|scope| {
            let warm = options
                .windows
                .then(|| {
                    std::thread::Builder::new()
                        .name("lexift-screen-prepare".into())
                        .spawn_scoped(scope, elements::Broker::prepared)
                        .ok()
                })
                .flatten();
            native::sync()?;
            let before = options.windows.then(native::layout).and_then(Result::ok);
            let pointer = options.cursor.then(cursor::read).flatten();
            let mut scene = Scene::from_desktop(lexift_platform::freeze::desktop()?);
            scene.cursor = pointer;
            if let Some(first) = before
                && let Ok(second) = native::layout()
            {
                let (layout, reliable) = first.stable(second);
                scene.windows = layout.windows;
                scene.threads = layout.threads;
                scene.layers = reliable.then_some(layout.layers);
            }
            if let Some(task) = warm
                && let Ok(broker) = task.join()
                && !scene.windows.is_empty()
            {
                scene.broker = std::sync::Arc::new(broker);
            }
            Ok(scene)
        })
    }
    #[cfg(not(windows))]
    {
        let _ = options;
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn rect(r: lexift_platform::Rect) -> Rect {
    Rect::new(
        r.x(),
        r.y(),
        r.x().saturating_add(r.width()),
        r.y().saturating_add(r.height()),
    )
}

fn denied<T>() -> io::Result<T> {
    Err(io::ErrorKind::PermissionDenied.into())
}

#[cfg(all(windows, feature = "native-tests"))]
mod fixture;
#[cfg(all(windows, feature = "native-tests"))]
pub use fixture::restrict_capture_for_test;
/// Match the disposable foreground fixture while its original process
/// handle is live. A recycled process ID grants no access.
#[cfg(feature = "native-tests")]
pub fn is_fixture(process_id: u32) -> bool {
    #[cfg(windows)]
    return process_id != 0 && fixture::process().ok() == Some(process_id);
    #[cfg(not(windows))]
    {
        let _ = process_id;
        false
    }
}
#[cfg(feature = "native-tests")]
pub use scroll::restrict_viewport_for_test;

#[cfg(all(not(windows), feature = "native-tests"))]
pub fn restrict_capture_for_test(_: u32) -> io::Result<()> {
    denied()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recording_tests_never_sample_a_user_pointer() {
        let mut sampler = RecordingCursor::new();
        for region in [Rect::default(), Rect::new(-500, -200, 500, 600)] {
            assert!(sampler.sample(region).is_none());
        }
    }

    #[test]
    fn physical_projection_shares_each_buffer_without_coordinate_or_scale_loss() {
        let f = lexift_platform::freeze::Frame::with_dpi(
            lexift_platform::Rect::new(-140, -20, 90, 40),
            120,
            vec![88; 90 * 40 * 4],
        )
        .unwrap();
        let pixels = f.shared_rgba();
        let scene = Scene::from_desktop(Desktop::from_frames(vec![f]).unwrap());
        let frozen = scene.frozen().unwrap();
        assert_eq!(frozen.bounds(), Rect::new(-140, -20, -50, 20));
        assert_eq!(frozen.frames()[0].dpi(), 120);
        assert!(std::sync::Arc::ptr_eq(
            &pixels,
            &frozen.frames()[0].shared_rgba()
        ));
    }
}
