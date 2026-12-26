use crate::{
    device::Watch,
    fixture::{Dpi, Guard, Window},
    observe,
    source::{self, H, RATE, W},
};
use lexift_media::{
    Artifact, AudioMode, Destination, Export, ExportAudio, Format, FrameRate, Preview,
    PreviewNotice, Quality, Video, View, clock::Clock, codec::Writer,
};
use std::{
    env,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};
type Check<T> = Result<T, &'static str>;

struct Plan {
    kind: String,
    rate: FrameRate,
    x: i32,
    y: i32,
    dpi: u32,
    seconds: u32,
}
impl Plan {
    fn parse() -> Check<Self> {
        let args = env::args().skip(1).take(7).collect::<Vec<_>>();
        let [tag, kind, fps, dpi, x, y] = args.as_slice() else {
            return Err("parameters");
        };
        let folder = env::current_dir().map_err(|_| "folder")?;
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .ok_or("workspace")?;
        if tag.len() != 32
            || !tag.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
            || folder != root.join("target/m14/playback").join(tag)
            || folder.is_symlink()
            || std::fs::read_dir(&folder)
                .map_err(|_| "inventory")?
                .next()
                .is_some()
            || env::var("LEXIFT_PLAYBACK_SELF_ONLY").as_ref() != Ok(tag)
        {
            return Err("scope");
        }
        let rate = match fps.as_str() {
            "30" => FrameRate::Fps30,
            "60" => FrameRate::Fps60,
            _ => return Err("rate"),
        };
        let seconds = match kind.as_str() {
            "silent" | "mute" | "remove" | "original" | "half" => 2,
            "clock" => 4,
            "long" if fps == "60" => 600,
            _ => return Err("profile"),
        };
        let consent = env::var("LEXIFT_PLAYBACK_PULSE_CONSENT").ok();
        if kind == "silent" {
            if consent.is_some() {
                return Err("silent-consent");
            }
        } else if consent != Some(format!("{tag}/{kind}")) {
            return Err("consent");
        }
        let dpi = dpi.parse().map_err(|_| "dpi")?;
        if !matches!(dpi, 96 | 120) {
            return Err("dpi");
        }
        Ok(Self {
            kind: kind.clone(),
            rate,
            seconds,
            dpi,
            x: x.parse().map_err(|_| "position")?,
            y: y.parse().map_err(|_| "position")?,
        })
    }
}

fn source_file(plan: &Plan, guard: Guard) -> Check<Artifact> {
    let scratch = env::current_dir().map_err(|_| "scratch")?.join("scratch");
    let video = Video {
        frame_rate: plan.rate,
        quality: Quality::High,
    };
    let mode = if plan.kind == "silent" {
        AudioMode::Silent
    } else {
        AudioMode::Mixed
    };
    let writer = Writer::new(&scratch, W as u32, H as u32, mode, video).map_err(|_| "writer")?;
    let fps = video.frame_rate.get();
    let clock = Clock::new(fps, Duration::ZERO).ok_or("clock")?;
    let mut nv12 = vec![128; W * H * 3 / 2];
    let count = RATE / fps as usize;
    let mut samples = vec![[0.; 2]; count];
    for i in 0..(plan.seconds * fps) as usize {
        if i.is_multiple_of(30) {
            guard.check().map_err(|_| "interrupted")?;
        }
        source::image(i, fps as usize, &mut nv12);
        let (at, length) = clock.sample(i as u64).ok_or("timestamp")?;
        writer.write(&nv12, at, length).map_err(|_| "video")?;
        if mode != AudioMode::Silent {
            for (offset, sample) in samples.iter_mut().enumerate() {
                *sample = source::signal(i * count + offset, 2 * RATE);
            }
            writer
                .write_audio(&samples, (i * count) as u64)
                .map_err(|_| "track")?;
        }
    }
    let artifact = writer.finish(None).map_err(|_| "seal")?;
    let output = Destination::new(scratch.with_file_name("source.mp4"), Format::Mp4, false)
        .map_err(|_| "destination")?;
    Export::new(artifact.clone(), artifact.edit(), output)
        .and_then(|task| task.run(&AtomicBool::new(false), |_| {}))
        .map_err(|_| "export")?;
    println!("source {} {}", plan.seconds, plan.rate.get());
    Ok(artifact)
}

fn await_notice(
    rx: &Receiver<PreviewNotice>,
    window: &Window,
    watch: &Watch,
    overrun: &AtomicBool,
) -> Check<PreviewNotice> {
    let deadline = Instant::now() + Duration::from_secs(9);
    loop {
        window.pump().map_err(|_| "interrupted")?;
        if overrun.load(Ordering::Acquire) || !watch.running() {
            return Err("retired-or-full");
        }
        match rx.recv_timeout(Duration::from_millis(12)) {
            Ok(PreviewNotice::Failed { .. }) => return Err("playback"),
            Ok(event) => return Ok(event),
            Err(RecvTimeoutError::Timeout) if Instant::now() < deadline => (),
            _ => return Err("frame-timeout"),
        }
    }
}

struct Observation<'a> {
    worker: Option<thread::JoinHandle<Check<()>>>,
    wake: Option<Arc<crate::arrival::Notice>>,
    player: &'a Preview,
}
impl Observation<'_> {
    fn finished(&self) -> bool {
        self.worker.as_ref().is_none_or(|w| w.is_finished())
    }
    fn finish(&mut self) -> Check<()> {
        self.worker
            .take()
            .ok_or("already-retired")?
            .join()
            .map_err(|_| "observer-panicked")?
    }
}
impl Drop for Observation<'_> {
    fn drop(&mut self) {
        if self.worker.is_some() {
            self.player.close();
            crate::fixture::cancel();
            if let Some(notice) = self.wake.take() {
                notice.signal();
            }
            let _ = self.finish();
        }
    }
}

fn play(plan: &Plan, artifact: Artifact, guard: Guard) -> Check<()> {
    let mut view = View::initial(&artifact);
    let total = artifact.info().frames;
    let mut meter = Watch::start()?;
    let window =
        Window::create(plan.x, plan.y, plan.dpi, plan.seconds, guard).map_err(|_| "surface")?;
    let (tx, rx) = sync_channel(8);
    let overrun = Arc::new(AtomicBool::new(false));
    let fail = overrun.clone();
    let listener = Arc::new(move |event| {
        if tx.try_send(event).is_err() {
            fail.store(true, Ordering::Release);
        }
    });
    let player = Preview::new(artifact, listener).map_err(|_| "preview")?;
    player.request(view).map_err(|_| "poster")?;
    let next = |meter: &Watch| await_notice(&rx, &window, meter, &overrun);
    let PreviewNotice::Frame {
        request: 1,
        serial,
        frame,
    } = next(&meter)?
    else {
        return Err("first");
    };
    if frame.index != 0 {
        return Err("poster-index");
    }
    window.draw(frame.image).map_err(|_| "first-draw")?;
    player.presented(serial).map_err(|_| "poster-ack")?;
    if !matches!(
        next(&meter)?,
        PreviewNotice::Presented {
            index: 0,
            request: 1,
            playing: false
        }
    ) {
        return Err("poster-status");
    }
    let (ready, started) = sync_channel(1);
    let worker = thread::Builder::new()
        .name("window-clock".into())
        .spawn(move || {
            observe::run(
                |signal| {
                    let _ = ready.send(signal);
                },
                crate::fixture::cancelled,
            )
            .map_err(|e| {
                eprintln!("observer-error {:08X}", e.code().0);
                "observer"
            })
        })
        .map_err(|_| "observer-thread")?;
    let mut observer = Observation {
        worker: Some(worker),
        wake: None,
        player: &player,
    };
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        window.pump().map_err(|_| "interrupted")?;
        match started.recv_timeout(Duration::from_millis(10)) {
            Ok(notice) => {
                observer.wake = Some(notice);
                break;
            }
            Err(RecvTimeoutError::Timeout) => continue,
            _ => return Err("observer-init"),
        }
    }
    if Instant::now() >= deadline || !meter.running() {
        return Err("observation-unavailable");
    }
    view.playing = true;
    view.request = 2;
    view.muted = plan.kind == "mute";
    view.edit.audio = match plan.kind.as_str() {
        "remove" => ExportAudio::RemoveTrack,
        "half" => ExportAudio::HalfVolume,
        _ => ExportAudio::Original,
    };
    player.request(view).map_err(|_| "start")?;
    let mut count = 0;
    let mut last = None;
    let mut ack = true;
    loop {
        if observer.finished() {
            return Err("observation-short");
        }
        match next(&meter)? {
            PreviewNotice::Frame {
                request: 2,
                serial,
                frame,
            } if ack => {
                if frame.index >= total || last.map_or(frame.index != 0, |n| frame.index <= n) {
                    return Err("frame-index");
                }
                last = Some(frame.index);
                window.draw(frame.image).map_err(|_| "draw")?;
                player.presented(serial).map_err(|_| "present")?;
                ack = false;
            }
            PreviewNotice::Presented {
                request: 2,
                index,
                playing: true,
            } if !ack && Some(index) == last => {
                count += 1;
                ack = true;
            }
            PreviewNotice::Ended { request: 2, index }
                if ack && Some(index) == last && index + 1 == total =>
            {
                break;
            }
            _ => return Err("out-of-order"),
        }
    }
    player.close();
    if !matches!(next(&meter)?, PreviewNotice::Retired) {
        return Err("retirement");
    }
    println!("presented {count} {total}");
    while !observer.finished() {
        window.pump().map_err(|_| "interrupted")?;
        thread::sleep(Duration::from_millis(12));
    }
    observer.finish()?;
    drop(observer);
    drop(player);
    let result = meter.join()?;
    println!(
        "meter {} {} {} {} {} {}",
        result.packets, result.frames, result.gaps, result.amplitude, result.first, result.last
    );
    for p in &result.pulses {
        println!(
            "pulse {} {} {} {} {} {}",
            p.at, p.frames, p.energy[0], p.energy[1], p.crossings[0], p.crossings[1]
        );
    }
    if result.packets == 0 || result.frames == 0 {
        return Err("no-loopback-packets");
    }
    if matches!(plan.kind.as_str(), "silent" | "mute" | "remove") {
        if result.amplitude > 4 || !result.pulses.is_empty() {
            return Err("unexpected-audio");
        }
    } else if result.pulses.len() != plan.seconds as usize / 2 {
        return Err("pulse-count");
    }
    Ok(())
}

pub fn run() -> Check<()> {
    let plan = Plan::parse()?;
    let _dpi = Dpi::enter().map_err(|_| "dpi-change")?;
    let guard = Guard::now().map_err(|_| "desktop")?;
    let artifact = source_file(&plan, guard)?;
    let reference = if matches!(plan.kind.as_str(), "clock" | "long") {
        let r = crate::reference::Reference::start()?;
        r.measure(guard, "before")?;
        Some(r)
    } else {
        None
    };
    play(&plan, artifact, guard)?;
    if let Some(r) = reference {
        r.measure(guard, "after")?;
    }
    println!("retired");
    Ok(())
}
