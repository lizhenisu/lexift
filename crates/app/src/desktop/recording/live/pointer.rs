//! Test-only runner. The native recording service owns the same WGC reader,
//! compositor, timestamped tail slot and encoder as the application.
use super::{Paint, Plan, Worker};
use lexift_annotation::{Bounds, Extra, Kind, Object, Session, Style};
use lexift_capture::Rect;
#[cfg(not(feature = "window-pointer-proof"))]
use lexift_desktop_capture::PointerFixture;
use lexift_desktop_capture::PointerPose;
#[cfg(feature = "window-pointer-proof")]
use lexift_desktop_capture::WindowPointerFixture as PointerFixture;
use lexift_media::{Destination, Export, Format};
use lexift_platform::Monitor;
use lexift_recorder::{
    AudioMode, Control, Error, FrameLayer, Identity, LayerOutput, LayerSample, Notice, Prepare,
    Recorder, Result, Video, recording_fixture_for_test, restrict_recording_for_test,
};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::Write,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, sync_channel},
    },
    time::{Duration, Instant},
};

const HOLD: usize = 10;
const WINDOW: bool = cfg!(feature = "window-pointer-proof");
const PROOF_COMMAND: &str = if WINDOW {
    "--recording-window-pointer-proof"
} else {
    "--recording-pointer-proof"
};
const ARM: &str = if WINDOW {
    "pointer-proof-arm-window-"
} else {
    "pointer-proof-arm-"
};
const ROUTE: [PointerPose; 9] = [
    PointerPose::Hidden,
    PointerPose::Near,
    PointerPose::Far,
    PointerPose::Invert,
    PointerPose::Left,
    PointerPose::Right,
    PointerPose::Top,
    PointerPose::Bottom,
    PointerPose::Hidden,
];

struct Request {
    token: String,
    dpi: u32,
    process: u32,
    window: isize,
}

fn parse(args: &[String], token: &str) -> Option<Request> {
    let [command, id, scale, pid, hwnd] = args else {
        return None;
    };
    if command != PROOF_COMMAND
        || id != token
        || id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    let dpi = match scale.as_str() {
        "96" => 96,
        "120" => 120,
        _ => return None,
    };
    let process = pid.parse::<u32>().ok()?;
    let window = hwnd.parse::<isize>().ok()?;
    if process == 0
        || process == std::process::id()
        || process.to_string() != *pid
        || window <= 0
        || window.to_string() != *hwnd
    {
        return None;
    }
    Some(Request {
        token: id.clone(),
        dpi,
        process,
        window,
    })
}

struct Grant {
    root: PathBuf,
    dpi: u32,
    process: u32,
    display: Rect,
    area: Rect,
    _arm: File,
}
fn authorize() -> Option<Grant> {
    if env::var("LEXIFT_RECORDING_FIXTURE").as_deref() != Ok("controlled") {
        return None;
    }
    let raw = env::args_os()
        .skip(1)
        .take(6)
        .map(|s| s.into_string().ok())
        .collect::<Option<Vec<_>>>()?;
    let request = parse(&raw, &env::var("LEXIFT_POINTER_PROOF_ID").ok()?)?;
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2)?;
    let root = repo.join("target/m3/profiles").join(&request.token);
    let exe = root.join("lexift-next-pointer-proof.exe");
    if env::current_dir().ok()? != repo
        || env::current_exe().ok()? != exe
        || !root.ancestors().take(4).all(|p| {
            p.symlink_metadata()
                .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
        })
        || !exe
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.file_attributes() & 0x400 == 0)
        || fs::read_dir(&root).ok()?.take(3).count() != 2
    {
        return None;
    }
    let arm = root.join(format!("{ARM}{}", request.dpi));
    if !arm
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() == 0 && m.file_attributes() & 0x400 == 0)
    {
        return None;
    }
    // A one-use test directory, with a shared-read lease through retirement.
    let arm = OpenOptions::new().read(true).share_mode(1).open(arm).ok()?;
    if arm.metadata().ok()?.len() != 0 {
        return None;
    }
    lexift_platform::enable_per_monitor_dpi().ok()?;
    let displays = Monitor::all().ok()?;
    if displays.len() != 2
        || ![96, 120]
            .iter()
            .all(|&dpi| displays.iter().any(|s| s.dpi() == dpi))
    {
        return None;
    }
    let screen = displays.iter().find(|s| s.dpi() == request.dpi)?.bounds();
    let (x, y) = (screen.x(), screen.y());
    let display = Rect::new(
        x,
        y,
        x.checked_add(screen.width())?,
        y.checked_add(screen.height())?,
    );
    let area = Rect::new(x, y, x.checked_add(640)?, y.checked_add(360)?);
    if !display.contains_rect(area) {
        return None;
    }
    restrict_recording_for_test(request.process, &[request.window]).ok()?;
    lexift_desktop_capture::restrict_capture_for_test(request.process).ok()?;
    if !recording_fixture_for_test(display) {
        return None;
    }
    // A comparison-only literal can disappear during code generation. Use
    // the exact command as a versioned, verifiable launch acknowledgement.
    let mut ready = File::create_new(root.join("pointer-proof-ready")).ok()?;
    writeln!(ready, "Lexift Next v1 {PROOF_COMMAND}").ok()?;
    Some(Grant {
        root,
        dpi: request.dpi,
        process: request.process,
        display,
        area,
        _arm: arm,
    })
}

fn ink(area: Rect) -> Result<Arc<Session>> {
    let mut document = Session::new();
    document.displays = vec![area];
    let at = |x: i32, y: i32| ((area.left + x) as f32, (area.top + y) as f32);
    if !document.add(Object {
        bounds: Bounds::from_corners(at(64, 240), at(380, 326)),
        kind: Kind::Rectangle,
        style: Style {
            fill: true,
            color: [27, 187, 77],
            rounding: 0.,
            outline: false,
            ..Default::default()
        },
        id: Default::default(),
        image_basis: Default::default(),
        points: Vec::new(),
        extra: Extra::None,
        erased: Vec::new(),
    }) {
        return Err(Error::SourceLost);
    }
    Ok(Arc::new(document))
}

enum Slot {
    Empty,
    Pending(PointerPose),
    Sampled,
}

struct ProofLayer {
    inner: Worker,
    display: Rect,
    slot: Arc<Mutex<Slot>>,
    accepted: usize,
    ready: Arc<AtomicBool>,
    tail: Arc<AtomicBool>,
}
impl FrameLayer for ProofLayer {
    fn compose(
        &mut self,
        sample: LayerSample,
        source: &[u8],
        scratch: &mut [u8],
        cancel: &AtomicBool,
    ) -> Result<LayerOutput> {
        if sample.preview_only
            || !self.inner.checked(sample)
            || cancel.load(Ordering::Acquire)
            || self.tail.load(Ordering::Acquire)
            || !recording_fixture_for_test(self.display)
        {
            return Err(Error::Stale);
        }
        let pose = if sample.finishing {
            if !self.ready.load(Ordering::Acquire) {
                return Err(Error::Stale);
            }
            PointerPose::Tail
        } else {
            ROUTE[(self.accepted / HOLD).min(ROUTE.len() - 1)]
        };
        *self.slot.lock().unwrap() = Slot::Pending(pose);
        // No pixel writes here. The real Worker decides when to sample and
        // applies the real Scene first, then the decoded private cursor.
        let out = self.inner.compose(sample, source, scratch, cancel)?;
        if !matches!(*self.slot.lock().unwrap(), Slot::Sampled)
            || !matches!(out, LayerOutput::Composed | LayerOutput::Unchanged)
            || !recording_fixture_for_test(self.display)
        {
            return Err(Error::SourceLost);
        }
        if sample.finishing {
            self.tail.store(true, Ordering::Release);
        } else {
            self.accepted += 1;
            if self.accepted == ROUTE.len() * HOLD {
                self.ready.store(true, Ordering::Release);
            }
        }
        Ok(out)
    }
}

fn layer(
    grant: &Grant,
    owner: Identity,
    ready: Arc<AtomicBool>,
    tail: Arc<AtomicBool>,
) -> Result<(ProofLayer, async_channel::Receiver<Paint>)> {
    let area = grant.area;
    let probe = PointerFixture::new(grant.process, area)?;
    #[cfg(feature = "window-pointer-proof")]
    let mut probe = probe;
    let slot = Arc::new(Mutex::new(Slot::Empty));
    let requested = slot.clone();
    let (paints, receive) = async_channel::bounded(1);
    let inner = Worker {
        owner,
        plan: Arc::new(Mutex::new(Plan {
            revision: 1,
            document: Some(ink(area)?),
        })),
        desktop: None,
        area,
        scale: grant.dpi as f32 / 96.,
        paints,
        cursor: Box::new(move |current| {
            let mut request = requested.lock().ok()?;
            let Slot::Pending(pose) = std::mem::replace(&mut *request, Slot::Empty) else {
                return None;
            };
            let pointer = probe.sample(current, pose).ok()?;
            *request = Slot::Sampled;
            pointer
        }),
        preview_changed: false,
        previous: None,
        scene: None,
        last: None,
        last_grant: None,
    };
    Ok((
        ProofLayer {
            inner,
            display: grant.display,
            slot,
            accepted: 0,
            ready,
            tail,
        },
        receive,
    ))
}

fn next(inbox: &Receiver<Notice>, await_route: Option<&AtomicBool>) -> Result<Notice> {
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(Error::Unavailable);
        }
        let notice = inbox
            .recv_timeout(remaining)
            .map_err(|_| Error::Unavailable)?;
        if matches!(notice, Notice::Progress(_))
            && await_route.is_none_or(|flag| !flag.load(Ordering::Acquire))
        {
            continue;
        }
        return Ok(notice);
    }
}

fn capture(host: &Recorder, grant: &Grant) -> Result<serde_json::Value> {
    let mut owner = Identity {
        session: 1,
        operation: 1,
        request: 1,
    };
    let video = Video::default();
    let ready = Arc::new(AtomicBool::new(false));
    let tail = Arc::new(AtomicBool::new(false));
    let (painter, painted) = layer(grant, owner, ready.clone(), tail.clone())?;
    let (sender, inbox) = sync_channel(32);
    host.prepare_with_layer(
        Prepare {
            identity: owner,
            bounds: grant.area,
            monitor_bounds: grant.display,
            video,
            excluded_windows: Vec::new(),
        },
        Arc::new(move |notice| {
            let _ = sender.try_send(notice);
        }),
        Box::new(painter),
    )?;
    if !matches!(next(&inbox,None)?,Notice::Prepared(id) if id==owner) {
        return Err(Error::Stale);
    }
    owner.request += 1;
    host.control(owner, Control::Start)?;
    if !matches!(next(&inbox,None)?,Notice::Started(id) if id==owner)
        || !matches!(next(&inbox,Some(&ready))?,Notice::Progress(p)
           if p.session==owner.session && p.operation==owner.operation)
    {
        return Err(Error::SourceLost);
    }
    owner.request += 1;
    host.control(owner, Control::Finish)?;
    let Notice::Finished {
        identity,
        artifact,
        metrics,
    } = next(&inbox, None)?
    else {
        return Err(Error::Finalize);
    };
    let info = artifact.info();
    let checkpoints = metrics.stop_checkpoints_us.ok_or(Error::Finalize)?;
    if identity != owner
        || info.video != video
        || info.interrupted.is_some()
        || info.audio != AudioMode::Silent
        || metrics.audio_samples != 0
        || (info.width, info.height) != (640, 360)
        || !(90..=180).contains(&info.frames)
        || metrics.source_frames == 0
        || !tail.load(Ordering::Acquire)
        || !checkpoints.is_sorted()
        || checkpoints[4] == u32::MAX
        || !recording_fixture_for_test(grant.display)
    {
        return Err(Error::Finalize);
    }
    let ink = painted.try_recv().map_err(|_| Error::SourceLost)?;
    if ink.revision != 1 || ink.frame.tiles().is_empty() {
        return Err(Error::SourceLost);
    }
    let dest = Destination::new(
        grant.root.join("pointer-proof-clip.mp4"),
        Format::Mp4,
        false,
    )?;
    Export::new(artifact.clone(), artifact.edit(), dest)?.run(&AtomicBool::new(false), |_| {})?;
    drop(artifact);
    owner.request += 1;
    host.release(owner)?;
    if !matches!(next(&inbox,None)?,Notice::Retired(id) if id==owner) {
        return Err(Error::Stale);
    }
    Ok(serde_json::json!({
        "schema":if WINDOW { 2 } else { 1 },"dpi":grant.dpi,"width":info.width,"height":info.height,
        "fps":video.frame_rate.get(),"frames":info.frames,"audio_samples":metrics.audio_samples,
        "source_frames":metrics.source_frames,"updates":metrics.content_updates,
        "stop_us":checkpoints,
    }))
}

pub(crate) fn run_pointer_proof() -> i32 {
    // Distinct exit codes let the controller retain a failure stage without
    // printing pathnames, handles, process identities or frame data.
    std::panic::set_hook(Box::new(|_| {}));
    let Some(grant) = authorize() else { return 71 };
    let scratch = grant.root.join("Recording");
    let Ok(host) = Recorder::new(scratch.clone()) else {
        return 72;
    };
    let outcome = capture(&host, &grant);
    let (sent, received) = sync_channel(1);
    if host
        .shutdown(Box::new(move || {
            let _ = sent.try_send(());
        }))
        .is_err()
        || received.recv_timeout(Duration::from_secs(8)).is_err()
    {
        return 73;
    }
    let Ok(proof) = outcome else { return 74 };
    if !fs::read_dir(&scratch).is_ok_and(|mut files| files.next().is_none())
        || !recording_fixture_for_test(grant.display)
    {
        return 75;
    }
    if File::create_new(grant.root.join("pointer-proof-complete.json"))
        .and_then(|mut f| writeln!(f, "{proof}"))
        .is_err()
    {
        return 76;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unarmed_or_ambiguous_commands_are_rejected_before_os_access() {
        let nonce = "1234567890abcdef1234567890abcdef";
        let mut good = [PROOF_COMMAND, nonce, "96", "12345", "123456"].map(String::from);
        if std::process::id() == 12345 {
            good[3] = "12346".into();
        }
        assert!(parse(&good, nonce).is_some());
        assert!(parse(&good, "different").is_none());
        assert!(parse(&good[..4], nonce).is_none());
        let mut extra = good.to_vec();
        extra.push("--ordinary".into());
        assert!(parse(&extra, nonce).is_none());
        for (i, invalid) in [
            (0, "--other"),
            (
                0,
                if WINDOW {
                    "--recording-pointer-proof"
                } else {
                    "--recording-window-pointer-proof"
                },
            ),
            (1, "../"),
            (2, "97"),
            (3, "0"),
            (3, "+1"),
            (4, "0"),
            (4, "-1"),
            (4, "0123"),
        ] {
            let mut bad = good.clone();
            bad[i] = invalid.into();
            assert!(parse(&bad, &bad[1]).is_none());
        }
        good[3] = std::process::id().to_string();
        assert!(parse(&good, nonce).is_none());
    }
}
