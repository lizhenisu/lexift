//! Compare independent per-frame opens and a single decoder on identical
//! small synthetic artifacts. Only the probe retains full frames for equality.
use lexift_media::{Artifact, DecodedFrame, Error, Result};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

fn measure(source: &Artifact, shared: bool) -> Result<(u128, Vec<DecodedFrame>)> {
    let cancel = AtomicBool::new(false);
    let mut frames = Vec::with_capacity(12);
    let clock = Instant::now();
    if shared {
        source.visit_timeline(&cancel, |frame| {
            frames.push(frame);
            Ok(())
        })?;
    } else {
        for slot in 0..12 {
            frames.push(source.frame(slot * (source.info().frames - 1) / 11, None, &cancel)?);
        }
    }
    Ok((clock.elapsed().as_micros(), frames))
}

fn check_markers(frames: &[DecodedFrame], length: u64) -> Result<()> {
    if frames.len() != 12 {
        return Err(Error::new("timeline count"));
    }
    for (slot, frame) in frames.iter().enumerate() {
        let expected = slot as u64 * (length - 1) / 11;
        let mut marker = 0;
        for bit in 0..10 {
            let at = (64 * frame.image.width() as usize + 72 + 16 * bit) * 4;
            if frame.image.pixels[at] > 128 {
                marker |= 1 << bit
            }
        }
        if frame.index != expected || marker != expected % 1024 {
            return Err(Error::new("timeline source marker"));
        }
    }
    Ok(())
}

pub fn compare(source: &Artifact) -> Result<()> {
    super::playback::with_paused_preview(source, || compare_active(source))?;
    println!(
        "passed timeline paused fps={}",
        source.info().video.frame_rate.get()
    );
    Ok(())
}

fn compare_active(source: &Artifact) -> Result<()> {
    let info = source.info();
    let fps = info.video.frame_rate.get();
    if info.width != 320
        || info.height != 192
        || ![u64::from(fps) * 2, 36_000].contains(&info.frames)
    {
        return Err(Error::new("timeline fixture dimensions"));
    }
    for round in 1..=10 {
        let shared_first = round % 2 == 0;
        let (a, left) = measure(source, shared_first)?;
        let (b, right) = measure(source, !shared_first)?;
        if left != right {
            return Err(Error::new("timeline timestamp or pixels"));
        }
        check_markers(&left, info.frames)?;
        let (reopened, reused) = if shared_first { (b, a) } else { (a, b) };
        println!(
            "passed timeline fps={fps} round={round} reopened_us={reopened} reused_us={reused}"
        );
    }

    let cancel = AtomicBool::new(false);
    let mut calls = 0;
    let stopped = source.visit_timeline(&cancel, |_| {
        calls += 1;
        cancel.store(true, Ordering::Release);
        Ok(())
    });
    if stopped != Err(Error::Cancelled) || calls != 1 {
        return Err(Error::new("timeline cancellation"));
    }
    let gated = source.visit_timeline(&cancel, |_| Err(Error::Stale));
    if gated != Err(Error::Cancelled) {
        return Err(Error::new("cancel before opening"));
    }
    cancel.store(false, Ordering::Release);
    if source.visit_timeline(&cancel, |_| Err(Error::Stale)) != Err(Error::Stale) {
        return Err(Error::new("timeline visitor failure"));
    }
    println!("passed timeline cancellation fps={fps}");
    Ok(())
}
