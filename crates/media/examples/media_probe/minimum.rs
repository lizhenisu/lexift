//! Smallest visible region, one narrow dimension, the encoder threshold,
//! and a non-macroblock side. The right/bottom border touches the red
//! outside area in the original, exposing reads past the selected edge.
use lexift_media::{Artifact, Edit, Error, ExportAudio, Format, FrameCrop, Range, Result, Speed};
use std::{path::Path, sync::atomic::AtomicBool};

pub fn inspect(root: &Path, source: &Artifact) -> Result<()> {
    let fps = source.info().video.frame_rate.get();
    let start = u64::from(fps / 30) * 7;
    let end = start + u64::from(fps);
    for (width, height) in [
        (16, 16),
        (16, 64),
        (64, 16),
        (32, 32),
        (34, 34),
        (18, 30),
        (62, 20),
        (30, 58),
    ] {
        let crop = FrameCrop {
            left: 256 - width,
            top: 144 - height,
            right: 256,
            bottom: 144,
        };
        let edit = Edit {
            range: Range { start, end },
            crop: Some(crop),
            ..source.edit()
        };
        let frame = source.frame(start, Some(crop), &AtomicBool::new(false))?;
        if frame.index != start
            || frame.image.width() != width
            || frame.image.height() != height
            || frame
                .image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] > 24 || p[1] > 24 || p[2] < 228 || p[3] != 255)
        {
            return Err(Error::new("unexpected minimum crop preview"));
        }
        let name = format!("blue-{fps}-{width}-{height}");
        super::controlled::save(root, source, edit, &name, Format::Mp4)?;
        if (width, height) == (16, 16) {
            super::controlled::save(root, source, edit, &name, Format::Gif)?;
            for (tag, speed, audio) in [
                ("marker", Speed::Normal, ExportAudio::Original),
                ("speed", Speed::Double, ExportAudio::RemoveTrack),
            ] {
                let moving = Edit {
                    crop: Some(FrameCrop {
                        left: 64,
                        top: 48,
                        right: 80,
                        bottom: 64,
                    }),
                    speed,
                    audio,
                    ..edit
                };
                for format in [Format::Mp4, Format::Gif] {
                    super::controlled::save(root, source, moving, &format!("{tag}-{fps}"), format)?;
                }
            }
        }
    }
    Ok(())
}

/// Confirm the same small sizes work when the recording itself is tiny.
/// A direct save must still match the sealed original's byte length.
pub fn input(root: &Path) -> Result<()> {
    use lexift_media::{
        AudioMode, FrameRate, Quality, Video,
        clock::Clock,
        codec::{Runtime, Writer},
    };
    use std::{fs, time::Duration};
    let runtime = Runtime::start()?;
    let mut attempted = 0;
    let mut passed = 0;
    for rate in [FrameRate::Fps30, FrameRate::Fps60] {
        let fps = rate.get();
        let video = Video {
            frame_rate: rate,
            quality: Quality::High,
        };
        for (w, h) in [
            (2, 2),
            (16, 16),
            (16, 64),
            (64, 16),
            (32, 32),
            (34, 34),
            (18, 30),
            (62, 20),
            (30, 58),
        ] {
            attempted += 1;
            if runtime.validate(w, h, video).is_err() {
                println!("failed preflight {w}x{h} {fps}");
                continue;
            }
            let scratch = root.join("scratch");
            let writer = Writer::new(&scratch, w, h, AudioMode::Silent, video)?;
            let clock = Clock::new(fps, Duration::ZERO).ok_or(Error::Encode)?;
            let mut pixels = vec![128; (w * h * 3 / 2) as usize];
            for index in 0..u64::from(fps) {
                pixels[..(w * h) as usize].fill(if index.is_multiple_of(2) { 16 } else { 235 });
                let (pts, dt) = clock.sample(index).ok_or(Error::Encode)?;
                writer.write(&pixels, pts, dt)?;
            }
            let artifact = writer.finish(None)?;
            if artifact.info().width != w || artifact.info().height != h {
                return Err(Error::Finalize);
            }
            let before = artifact.len_bytes()?;
            let name = format!("source-{fps}-{w}-{h}");
            let out =
                super::controlled::save(root, &artifact, artifact.edit(), &name, Format::Mp4)?;
            if fs::metadata(out)?.len() != before {
                return Err(Error::Stale);
            }
            for index in [0, 1, u64::from(fps) - 1] {
                let frame = artifact.frame(index, None, &AtomicBool::new(false))?;
                if frame.index != index
                    || frame.image.width() != w
                    || frame.image.height() != h
                    || frame.image.pixels.as_chunks::<4>().0.iter().any(|p| {
                        p[3] != 255
                            || (if index.is_multiple_of(2) {
                                p[0] > 32
                            } else {
                                p[0] < 223
                            })
                    })
                {
                    return Err(Error::new("unexpected narrow source preview"));
                }
            }
            let trim = Edit {
                range: Range {
                    start: 1,
                    end: u64::from(fps) - 1,
                },
                ..artifact.edit()
            };
            super::controlled::save(
                root,
                &artifact,
                trim,
                &format!("trim-{fps}-{w}-{h}"),
                Format::Mp4,
            )?;
            super::controlled::save(
                root,
                &artifact,
                trim,
                &format!("trim-{fps}-{w}-{h}"),
                Format::Gif,
            )?;
            drop(artifact);
            if fs::read_dir(scratch)?.next().is_some() {
                return Err(Error::new("narrow recording leaked"));
            }
            passed += 1;
        }
    }
    println!("passed narrow={passed} total={attempted}");
    if passed != attempted {
        return Err(Error::Unsupported);
    }
    println!("passed release");
    Ok(())
}

/// Reproduce small moving cells rather than the uniform whole-frame marker
/// used to exercise aperture geometry. No external inputs or device access.
pub fn details(root: &Path) -> Result<()> {
    use lexift_media::{AudioMode, FrameRate, Quality, Video, clock::Clock, codec::Writer};
    use std::{fs, time::Duration};
    for frame_rate in [FrameRate::Fps30, FrameRate::Fps60] {
        let fps = frame_rate.get();
        for (suffix, quality) in [("standard", Quality::Standard), ("high", Quality::High)] {
            let video = Video {
                frame_rate,
                quality,
            };
            for size in [16usize, 34] {
                let writer = Writer::new(
                    &root.join("scratch"),
                    size as u32,
                    size as u32,
                    AudioMode::Silent,
                    video,
                )?;
                let clock = Clock::new(fps, Duration::ZERO).ok_or(Error::Encode)?;
                let mut pixels = vec![128u8; size * size * 3 / 2];
                pixels[..size * size].fill(126);
                let frames = u64::from(fps) * 3;
                for index in 0..frames {
                    let time = index * 200 / u64::from(fps);
                    let value = 73_808 + time + if time >= 230 { 316 } else { 0 };
                    for bit in 0..18 {
                        let x = 2 + (bit % 6) * 2;
                        let y = 2 + (bit / 6) * 4;
                        let level = if value & (1 << bit) == 0 { 16 } else { 235 };
                        for row in y..y + 4 {
                            pixels[row * size + x..row * size + x + 2].fill(level);
                        }
                    }
                    let (pts, dt) = clock.sample(index).ok_or(Error::Encode)?;
                    writer.write(&pixels, pts, dt)?;
                }
                let artifact = writer.finish(None)?;
                for (mode, range) in [
                    ("source", Range::full(frames)),
                    (
                        "trim",
                        Range {
                            start: 1,
                            end: frames - 1,
                        },
                    ),
                ] {
                    let edit = Edit {
                        range,
                        ..artifact.edit()
                    };
                    super::controlled::save(
                        root,
                        &artifact,
                        edit,
                        &format!("{mode}-{size}-{fps}-{suffix}"),
                        Format::Mp4,
                    )?;
                }
            }
        }
    }
    if fs::read_dir(root.join("scratch"))?.next().is_some() || fs::read_dir(root)?.count() != 17 {
        return Err(Error::new("detail encoding leaked files"));
    }
    println!("passed release");
    Ok(())
}
