//! Stress 1440p60 playback, repeated seeks and simultaneous spatial and
//! temporal edits with a deterministic source. No GUI, speakers or input.
use super::palette::{FRAMES, H, W, advance, background};
use lexift_media::{
    Artifact, AudioMode, Destination, Edit, Error, Export, Format, FrameCrop, FrameRate, Preview,
    PreviewNotice, Quality, Range, Result, Video, View, clock::Clock, codec::Writer,
};
use std::{
    fs,
    path::Path,
    sync::{Arc, atomic::AtomicBool, mpsc::sync_channel},
    time::{Duration, Instant},
};

fn source(root: &Path, video: Video) -> Result<Artifact> {
    let writer = Writer::new(
        &root.join("scratch"),
        W as u32,
        H as u32,
        AudioMode::Silent,
        video,
    )?;
    let clock = Clock::new(video.frame_rate.get(), Duration::ZERO).ok_or(Error::Encode)?;
    let mut pixels = background();
    for index in 0..FRAMES {
        advance(&mut pixels, index);
        for (y, row) in pixels[160 * W..1152 * W]
            .as_chunks_mut::<W>()
            .0
            .iter_mut()
            .enumerate()
        {
            let sy = (y + index as usize * 3) / 8;
            for (x, block) in row.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                let sx = (x + index as usize * (1 + sy % 3)) % 320;
                let key = sx * sy + (sx ^ (sy * 7)) * 19;
                block.fill(if (x + sy).is_multiple_of(7) {
                    226
                } else {
                    16 + (key % 187) as u8
                });
            }
        }
        let (pts, duration) = clock.sample(index).ok_or(Error::Encode)?;
        writer.write(&pixels, pts, duration)?;
    }
    writer.finish(None)
}

fn playback(source: &Artifact) -> Result<()> {
    let (tx, rx) = sync_channel(4);
    let player = Preview::new(
        source.clone(),
        Arc::new(move |notice| {
            let _ = tx.try_send(notice);
        }),
    )?;
    let receive = || {
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| Error::new("motion timeout"))
    };
    let mut view = View::initial(source);
    view.playing = true;
    let start = Instant::now();
    player.request(view)?;
    let mut first = None;
    let mut last = None;
    let mut count = 0u64;
    let mut gap = 0;
    let frame = |view: View| -> Result<u64> {
        let PreviewNotice::Frame {
            request,
            serial,
            frame,
        } = receive()?
        else {
            return Err(Error::Decode);
        };
        let index = frame.index;
        if request != view.request
            || index >= FRAMES
            || frame.image.width() != W as u32
            || frame.image.height() != H as u32
            || frame.pts_100ns.abs_diff((10_000_000 * index / 60) as i64) > 1
        {
            return Err(Error::Stale);
        }
        let mut id = 0;
        for bit in 0..8 {
            let v = frame.image.pixels[(96 * W + 112 + 128 * bit) * 4];
            if (55..=200).contains(&v) {
                return Err(Error::new("motion marker contrast"));
            }
            if v > 127 {
                id |= 1 << bit;
            }
        }
        if id != index {
            return Err(Error::new("motion marker"));
        }
        drop(frame);
        player.presented(serial)?;
        if !matches!(receive()?,PreviewNotice::Presented{request:r,index:i,playing:p}
            if (r,i,p)==(request,index,view.playing))
        {
            return Err(Error::Stale);
        }
        Ok(index)
    };
    loop {
        let index = frame(view)?;
        if let Some(previous) = last {
            if index <= previous {
                return Err(Error::new("motion sequence"));
            }
            gap = gap.max(index - previous);
        } else if index != 0 {
            return Err(Error::new("motion first frame"));
        }
        first.get_or_insert_with(Instant::now);
        count += 1;
        last = Some(index);
        if index == FRAMES - 1 {
            break;
        }
    }
    if !matches!(receive()?,PreviewNotice::Ended{request,index}
        if request==view.request && index==FRAMES-1)
    {
        return Err(Error::Stale);
    }
    let first = first.ok_or(Error::Decode)?;
    let elapsed = first.elapsed().as_micros();
    println!(
        "passed motion count={count} first={} elapsed={elapsed} gap={gap}",
        first.duration_since(start).as_micros()
    );
    view.playing = false;
    for index in [
        76, 39, 1, 95, 121, 105, 75, 2, 19, 17, 90, 38, 63, 79, 4, 25,
    ] {
        view.request += 1;
        view.index = index;
        let timer = Instant::now();
        player.request(view)?;
        if frame(view)? != index {
            return Err(Error::new("motion seek"));
        }
        println!(
            "passed seek index={index} us={}",
            timer.elapsed().as_micros()
        );
    }
    player.close();
    if !matches!(receive()?, PreviewNotice::Retired) {
        return Err(Error::new("motion retirement"));
    }
    Ok(())
}

fn exercise(root: &Path, video: Video, matrix: bool) -> Result<()> {
    let source = source(root, video)?;
    let save = |name: &str, edit: Edit| {
        let destination = Destination::new(root.join(name), Format::Mp4, false)?;
        Export::new(source.clone(), edit, destination)?.run(&AtomicBool::new(false), |_| {})
    };
    save("motion.mp4", source.edit())?;
    if !matrix {
        playback(&source)?;
    }
    let edit = Edit {
        range: Range { start: 7, end: 119 },
        crop: Some(FrameCrop {
            left: 32,
            top: 16,
            right: 1952,
            bottom: 1096,
        }),
        ..source.edit()
    };
    save("motion-cut.mp4", edit)?;
    if matrix {
        save(
            "motion-fast.mp4",
            Edit {
                speed: lexift_media::Speed::Double,
                ..edit
            },
        )?;
    }
    drop(source);
    if fs::read_dir(root.join("scratch"))?.next().is_some()
        || fs::read_dir(root)?.count() != 3 + usize::from(matrix)
    {
        return Err(Error::new("motion cleanup"));
    }
    Ok(())
}

pub fn run(root: &Path, matrix: bool) -> Result<()> {
    if matrix {
        for (name, quality) in [("high", Quality::High), ("standard", Quality::Standard)] {
            for frame_rate in [FrameRate::Fps30, FrameRate::Fps60] {
                let group = format!("{name}-{}", frame_rate.get());
                let folder = root.join(&group);
                fs::create_dir(&folder)?;
                exercise(
                    &folder,
                    Video {
                        frame_rate,
                        quality,
                    },
                    true,
                )?;
                println!("passed group {group}");
            }
        }
    } else {
        exercise(
            root,
            Video {
                frame_rate: FrameRate::Fps60,
                quality: Quality::High,
            },
            false,
        )?;
    }
    println!("passed release");
    Ok(())
}
