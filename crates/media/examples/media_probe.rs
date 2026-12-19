//! Synthetic NV12 + stereo only. Never opens a desktop, audio device, or
//! user-selected source. Requires a fresh, dedicated target/m15 directory.
#[cfg(all(windows, feature = "native-tests"))]
#[path = "media_probe/limits.rs"]
mod limits;
#[cfg(all(windows, feature = "native-tests"))]
#[path = "media_probe/minimum.rs"]
mod minimum;
#[cfg(all(windows, feature = "native-tests"))]
#[path = "media_probe/motion.rs"]
mod motion;
#[cfg(all(windows, feature = "native-tests"))]
#[path = "media_probe/palette.rs"]
mod palette;
#[cfg(all(windows, feature = "native-tests"))]
#[path = "media_probe/playback.rs"]
mod playback;
#[cfg(all(windows, feature = "native-tests"))]
#[path = "media_probe/publication.rs"]
mod publication;
#[cfg(all(windows, feature = "native-tests"))]
#[path = "media_probe/storage.rs"]
mod storage;
#[cfg(all(windows, feature = "native-tests"))]
#[path = "media_probe/timeline.rs"]
mod timeline;
#[cfg(all(windows, feature = "native-tests"))]
mod controlled {
    use lexift_media::{
        Artifact, AudioMode, Destination, Edit, Error, Export, ExportAudio, ExportStage, Format,
        FrameCrop, FrameRate, Quality, Range, Result, Speed, Video,
        clock::Clock,
        codec::{Runtime, Writer},
    };
    use std::{
        f64::consts::TAU,
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicBool, Ordering},
        time::Duration,
    };

    const WIDTH: u32 = 320;
    const HEIGHT: u32 = 192;
    const CROP: FrameCrop = FrameCrop {
        left: 64,
        top: 48,
        right: 256,
        bottom: 144,
    };

    fn pixels(index: u64) -> Vec<u8> {
        let (w, h) = (WIDTH as usize, HEIGHT as usize);
        let mut bytes = vec![0; w * h * 3 / 2];
        let (ys, uv) = bytes.split_at_mut(w * h);
        for y in (0..h).step_by(2) {
            for x in (0..w).step_by(2) {
                let (value, u, v) = if (64..256).contains(&x) && (48..144).contains(&y) {
                    if y < 80 && x < 224 {
                        (
                            if index & (1 << ((x - 64) / 16)) == 0 {
                                16
                            } else {
                                235
                            },
                            128,
                            128,
                        )
                    } else {
                        (32, 240, 118)
                    }
                } else {
                    (63, 102, 240)
                };
                for row in y..y + 2 {
                    ys[row * w + x..row * w + x + 2].fill(value)
                }
                let offset = y / 2 * w + x;
                uv[offset..offset + 2].copy_from_slice(&[u, v]);
            }
        }
        bytes
    }
    fn encode(root: &Path, rate: FrameRate, audio: bool) -> Result<Artifact> {
        let fps = rate.get();
        let video = Video {
            frame_rate: rate,
            quality: Quality::High,
        };
        let scratch = root.join("scratch");
        let runtime = Runtime::start()?;
        runtime.validate(WIDTH, HEIGHT, video)?;
        let mode = if audio {
            AudioMode::Mixed
        } else {
            AudioMode::Silent
        };
        let writer = Writer::new(&scratch, WIDTH, HEIGHT, mode, video)?;
        let clock = Clock::new(fps, Duration::ZERO).unwrap();
        let block = 48_000 / u64::from(fps);
        for index in 0..u64::from(fps) * 2 {
            let (pts, duration) = clock.sample(index).unwrap();
            if audio {
                let first = index * block;
                let samples = (first..first + block)
                    .map(|i| {
                        [440., 660.].map(|frequency| {
                            (TAU * frequency * i as f64 / 48_000.).sin() as f32 * 0.4
                        })
                    })
                    .collect::<Vec<_>>();
                writer.write_audio(&samples, first)?;
            }
            writer.write(&pixels(index), pts, duration)?;
        }
        let artifact = writer.finish(None)?;
        if artifact.info().frames != u64::from(fps) * 2
            || artifact.info().duration != Duration::from_secs(2)
        {
            return Err(Error::Finalize);
        }
        Ok(artifact)
    }
    pub(super) fn save(
        root: &Path,
        source: &Artifact,
        edit: Edit,
        name: &str,
        format: Format,
    ) -> Result<PathBuf> {
        let path = root.join(format!("{name}.{}", format.extension()));
        let destination = Destination::new(path.clone(), format, false)?;
        Export::new(source.clone(), edit, destination)?.run(&AtomicBool::new(false), |_| {})?;
        println!("passed {name} {}", format.extension());
        Ok(path)
    }
    fn failures(root: &Path, source: &Artifact, edit: Edit) -> Result<()> {
        let cancel = AtomicBool::new(false);
        for (format, stage) in [
            (Format::Mp4, ExportStage::Transcoding),
            (Format::Mp4, ExportStage::Finalizing),
            (Format::Mp4, ExportStage::Publishing),
            (Format::Gif, ExportStage::AnalyzingColors),
            (Format::Gif, ExportStage::EncodingGif),
            (Format::Gif, ExportStage::Finalizing),
            (Format::Gif, ExportStage::Publishing),
        ] {
            let path = root.join(format!("cancel.{}", format.extension()));
            fs::write(&path, b"existing")?;
            if !matches!(
                Destination::new(path.clone(), format, false),
                Err(Error::Exists)
            ) {
                return Err(Error::Exists);
            }
            let dest = Destination::new(path.clone(), format, true)?;
            cancel.store(false, Ordering::Release);
            let status = Export::new(source.clone(), edit, dest)?.run(&cancel, |p| {
                if p.stage == stage && p.completed == 0 {
                    cancel.store(true, Ordering::Release)
                }
            });
            if status != Err(Error::Cancelled) || fs::read(&path)? != b"existing" {
                return Err(Error::new("cancel publication"));
            }
            fs::remove_file(path)?;
        }
        let path = root.join("conflict.mp4");
        let dest = Destination::new(path.clone(), Format::Mp4, false)?;
        let outcome =
            Export::new(source.clone(), source.edit(), dest)?.run(&AtomicBool::new(false), |p| {
                if p.stage == ExportStage::Publishing && p.completed == 0 {
                    fs::write(&path, b"new writer").unwrap()
                }
            });
        if outcome != Err(Error::Stale) || fs::read(&path)? != b"new writer" {
            return Err(Error::Stale);
        }
        let replace = Destination::new(path.clone(), Format::Mp4, true)?;
        Export::new(source.clone(), source.edit(), replace)?
            .run(&AtomicBool::new(false), |_| {})?;
        if fs::metadata(&path)?.len() != source.len_bytes()? {
            return Err(Error::Finalize);
        }
        fs::remove_file(path)?;
        println!("passed cancellation=7 conflict=1 replace=1");
        Ok(())
    }
    fn extended(root: &Path, preview_clock: bool) -> Result<()> {
        let rate = FrameRate::Fps60;
        let video = Video {
            frame_rate: rate,
            quality: Quality::High,
        };
        let runtime = Runtime::start()?;
        runtime.validate(WIDTH, HEIGHT, video)?;
        let writer = Writer::new(
            &root.join("scratch"),
            WIDTH,
            HEIGHT,
            AudioMode::Mixed,
            video,
        )?;
        let clock = Clock::new(60, Duration::ZERO).ok_or(Error::Encode)?;
        const FRAMES: u64 = 60 * 600;
        let mut sound = [[0_f32; 2]; 800];
        for index in 0..FRAMES {
            let (pts, duration) = clock.sample(index).ok_or(Error::Encode)?;
            let pulse = (60..72).contains(&(index % 120));
            let mut raw = pixels(index);
            let gain = if pulse {
                for y in 96..120 {
                    raw[y * WIDTH as usize + 88..y * WIDTH as usize + 112].fill(235);
                }
                for y in 48..60 {
                    let at = (HEIGHT as usize + y) * WIDTH as usize;
                    raw[at + 88..at + 112].fill(128);
                }
                0.44
            } else {
                0.05
            };
            let first = index * 800;
            for (offset, sample) in sound.iter_mut().enumerate() {
                let t = (first + offset as u64) as f64 / 48_000.;
                *sample = [440., 660.].map(|hz| (TAU * hz * t).sin() as f32 * gain);
            }
            writer.write_audio(&sound, first)?;
            writer.write(&raw, pts, duration)?;
        }
        let source = writer.finish(None)?;
        if source.info().frames != FRAMES {
            return Err(Error::Encode);
        }
        save(root, &source, source.edit(), "long-source", Format::Mp4)?;
        if preview_clock {
            super::playback::clock(&source, root)?;
            drop(source);
            if fs::read_dir(root.join("scratch"))?.next().is_some()
                || fs::read_dir(root)?.count() != 2
            {
                return Err(Error::new("preview clock retained files"));
            }
            println!("passed release");
            return Ok(());
        }
        super::timeline::compare(&source)?;
        let edit = Edit {
            range: Range {
                start: 30,
                end: FRAMES - 30,
            },
            crop: Some(CROP),
            speed: Speed::Double,
            audio: ExportAudio::HalfVolume,
        };
        save(root, &source, edit, "long-edited", Format::Mp4)?;
        drop(source);
        if fs::read_dir(root.join("scratch"))?.next().is_some() || fs::read_dir(root)?.count() != 3
        {
            return Err(Error::new("long temporary files retained"));
        }
        println!("passed long=2");
        println!("passed release");
        Ok(())
    }
    pub fn execute() -> Result<()> {
        let stamp = std::env::args().nth(1).ok_or(Error::PermissionDenied)?;
        if stamp.len() != 24
            || !stamp.bytes().enumerate().all(|(i, b)| match i {
                8 => b == b'T',
                15 => b == b'.',
                23 => b == b'Z',
                _ => b.is_ascii_digit(),
            })
        {
            return Err(Error::PermissionDenied);
        }
        let folder = std::env::current_dir()?.join("target/m15").join(stamp);
        let mode = std::env::args().nth(2);
        if matches!(mode.as_deref(), Some("--hold-writing" | "--hold-sealed")) {
            if std::env::var("LEXIFT_MEDIA_EXIT_FIXTURE").as_deref() != Ok("controlled") {
                return Err(Error::PermissionDenied);
            }
            let sealed = mode.as_deref() == Some("--hold-sealed");
            let stage = if sealed { "sealed" } else { "writing" };
            let root = folder.join(format!("hold-{stage}"));
            fs::create_dir(&root)?;
            if !sealed {
                return super::storage::hold_writer(&root);
            }
            let video = Video {
                frame_rate: FrameRate::Fps30,
                quality: Quality::High,
            };
            let writer = Writer::new(&root, WIDTH, HEIGHT, AudioMode::Silent, video)?;
            let clock = Clock::new(30, Duration::ZERO).ok_or(Error::Encode)?;
            for index in 0..30 {
                let (pts, duration) = clock.sample(index).ok_or(Error::Encode)?;
                writer.write(&pixels(index), pts, duration)?;
            }
            return super::storage::hold(writer.finish(None)?, stage);
        }
        let root = folder.join("media");
        fs::create_dir(&root)?;
        match mode.as_deref() {
            Some("--long") => return extended(&root, false),
            Some("--preview-clock") => return extended(&root, true),
            Some("--palette") => return super::palette::run(&root),
            Some("--motion") => return super::motion::run(&root, false),
            Some("--motion-matrix") => return super::motion::run(&root, true),
            Some("--limits") => return super::limits::run(&root),
            Some("--minimum-input") => return super::minimum::input(&root),
            Some("--details") => return super::minimum::details(&root),
            Some("--minimum") => {
                for rate in [FrameRate::Fps30, FrameRate::Fps60] {
                    let source = encode(&root, rate, true)?;
                    super::minimum::inspect(&root, &source)?;
                }
                if fs::read_dir(root.join("scratch"))?.next().is_some()
                    || fs::read_dir(&root)?.count() != 27
                {
                    return Err(Error::new("unexpected minimum files"));
                }
                println!("passed release");
                return Ok(());
            }
            Some("--storage") => {
                let source = encode(&root, FrameRate::Fps30, true)?;
                save(&root, &source, source.edit(), "source", Format::Mp4)?;
                return super::storage::run(&root, source, CROP);
            }
            Some(_) => return Err(Error::PermissionDenied),
            None => {}
        }
        let cancel = AtomicBool::new(false);
        for rate in [FrameRate::Fps30, FrameRate::Fps60] {
            let fps = rate.get();
            let source = encode(&root, rate, true)?;
            let info = source.info();
            let full = source.edit();
            save(&root, &source, full, &format!("source-{fps}"), Format::Mp4)?;
            save(&root, &source, full, &format!("copy-{fps}"), Format::Mp4)?;
            for i in [0, 7, info.frames - 1] {
                let decoded = source.frame(i, Some(CROP), &cancel)?;
                if decoded.index != i
                    || (decoded.pts_100ns - Range::ticks(i, fps).unwrap()).abs() > 10_000
                    || decoded.image.width() != 192
                    || decoded.image.height() != 96
                {
                    return Err(Error::new("frame timing or size"));
                }
                let edge = (48 * 192 + 191) * 4;
                let rgb = &decoded.image.pixels[edge..edge + 4];
                if rgb[0] > 20 || rgb[2] < 228 || rgb[3] != 255 {
                    return Err(Error::new("frame edge bleed"));
                }
            }
            println!("passed thumbnails={fps}");
            super::timeline::compare(&source)?;
            super::playback::inspect(&source, CROP)?;
            println!("passed preview={fps}");
            let factor = u64::from(fps / 30);
            let crop = Edit {
                range: Range {
                    start: 7 * factor,
                    end: 55 * factor,
                },
                crop: Some(CROP),
                ..full
            };
            let speed = Edit {
                speed: Speed::OneAndHalf,
                audio: ExportAudio::HalfVolume,
                ..crop
            };
            let silent = Edit {
                speed: Speed::Double,
                audio: ExportAudio::RemoveTrack,
                ..crop
            };
            let one = Edit {
                range: Range {
                    start: info.frames - 1,
                    end: info.frames,
                },
                ..crop
            };
            for (tag, edit) in [
                ("crop", crop),
                ("speed", speed),
                ("silent", silent),
                ("one", one),
            ] {
                for format in [Format::Mp4, Format::Gif] {
                    save(&root, &source, edit, &format!("{tag}-{fps}"), format)?;
                }
            }
            if fps == 30 {
                failures(&root, &source, crop)?;
                super::publication::inspect(&root, &source, crop)?;
            }
        }
        let silent = encode(&root, FrameRate::Fps30, false)?;
        save(&root, &silent, silent.edit(), "no-audio", Format::Mp4)?;
        drop(silent);
        if fs::read_dir(root.join("scratch"))?.next().is_some()
            || fs::read_dir(&root)?.count() != 22
        {
            return Err(Error::new("temporary files retained"));
        }
        println!("passed release");
        Ok(())
    }
}
fn main() -> std::process::ExitCode {
    #[cfg(all(windows, feature = "native-tests"))]
    {
        std::panic::set_hook(Box::new(|_| eprintln!("failed panic")));
        match controlled::execute() {
            Ok(()) => return std::process::ExitCode::SUCCESS,
            Err(e) => eprintln!("failed {e}"),
        }
    }
    std::process::ExitCode::FAILURE
}
