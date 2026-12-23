//! Replay a bounded synthetic scene through the production NV12 converter
//! and Windows encoder without opening any screen, window or audio device.
#[cfg(all(windows, feature = "native-tests"))]
#[path = "wgc_probe/data.rs"]
mod data;
#[cfg(all(windows, feature = "native-tests"))]
#[path = "../src/pixels.rs"]
mod pixels;
#[cfg(all(windows, feature = "native-tests"))]
fn fail() -> windows::core::Error {
    windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL)
}

#[cfg(all(windows, feature = "native-tests"))]
mod replay {
    use super::{
        data::{Chart, measure},
        pixels::nv12,
    };
    use lexift_media::{
        AudioMode, Destination, Error, Export, Format, FrameRate, Quality, Result, Video,
        clock::Clock, codec::Writer,
    };
    use std::{
        env, fs,
        io::{self, Read},
        os::windows::fs::MetadataExt,
        path::{Path, PathBuf},
        sync::atomic::AtomicBool,
        time::Duration,
    };
    const WIDTH: usize = 1920;
    const HEIGHT: usize = 1080;
    const ORIGIN: u64 = 182_638 + 19 * 262_144;
    const TICKS: u64 = 50_000;
    const TARGET: usize = 163;

    fn root() -> Result<PathBuf> {
        let args: Vec<_> = env::args().skip(1).collect();
        let [stamp] = args.as_slice() else {
            return Err(Error::PermissionDenied);
        };
        if env::var("LEXIFT_RECORDING_FIXTURE").as_deref() != Ok("controlled")
            || stamp.len() != 24
            || !stamp.bytes().enumerate().all(|(i, b)| match i {
                8 => b == b'T',
                15 => b == b'.',
                23 => b == b'Z',
                _ => b.is_ascii_digit(),
            })
        {
            return Err(Error::PermissionDenied);
        }
        let here = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .ok_or(Error::PermissionDenied)?;
        let run = here.join("target/m14").join(stamp);
        for path in run.ancestors().take(3) {
            let meta = path.symlink_metadata()?;
            if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
                return Err(Error::PermissionDenied);
            }
        }
        if fs::read_dir(&run)?.next().is_some() {
            return Err(Error::Exists);
        }
        Ok(run)
    }

    fn positions() -> Result<[u64; 300]> {
        let mut steps = [0u8; 299];
        io::stdin().lock().read_exact(&mut steps)?;
        let mut positions = [ORIGIN; 300];
        for (i, step) in steps.into_iter().enumerate() {
            if step > 7 {
                return Err(Error::Unsupported);
            }
            positions[i + 1] = positions[i] + u64::from(step);
        }
        if positions[TARGET] % 262144 != 183181 || positions[299] % 262144 != 183636 {
            return Err(Error::Unsupported);
        }
        Ok(positions)
    }

    fn samples(index: u64) -> [[f32; 2]; 800] {
        std::array::from_fn(|offset| {
            let frame = index * 800 + offset as u64;
            let tick = ORIGIN * TICKS + frame * 10_000_000 / 48000;
            let phase = std::f64::consts::TAU * frame as f64 / 48000.;
            let level = if tick % 20_000_000 < 1_800_000 {
                0.46
            } else {
                0.08
            };
            let mixed = ((phase * 440.).sin() + (phase * 660.).sin()) * 0.5 * level;
            [mixed as f32; 2]
        })
    }

    fn encode(root: &Path, positions: &[u64; 300], split: bool) -> Result<()> {
        let video = Video {
            quality: Quality::High,
            frame_rate: FrameRate::Fps60,
        };
        let writer = Writer::new(
            &root.join("scratch"),
            WIDTH as u32,
            HEIGHT as u32,
            AudioMode::Mixed,
            video,
        )?;
        let mut chart = Chart::new(WIDTH, HEIGHT).map_err(|_| Error::Unsupported)?;
        let mut bgra = vec![0u8; WIDTH * HEIGHT * 4];
        let mut image = vec![0u8; WIDTH * HEIGHT * 3 / 2];
        let timeline = Clock::new(60, Duration::ZERO).ok_or(Error::Unsupported)?;
        for (index, &position) in positions.iter().enumerate() {
            chart.draw(position * TICKS, 1);
            if split && index == TARGET {
                // A controlled negative: the last three rows carry a valid
                // card from 5 ms earlier, not a previous encoded frame.
                let begin = (224 + 7 * 80) * WIDTH;
                let end = (224 + 10 * 80) * WIDTH;
                let mut past = Chart::new(WIDTH, HEIGHT).map_err(|_| Error::Unsupported)?;
                past.draw((position - 1) * TICKS, 1);
                chart.pixels[begin..end].copy_from_slice(&past.pixels[begin..end]);
            }
            for (out, point) in bgra.as_chunks_mut::<4>().0.iter_mut().zip(&chart.pixels) {
                *out = point.to_le_bytes()
            }
            let (mark, _) = measure(&bgra).map_err(|_| Error::Encode)?;
            if u64::from(mark) != position % 262144 {
                return Err(Error::Encode);
            }
            nv12(&bgra, WIDTH, HEIGHT, &mut image);
            let index = index as u64;
            let (pts, length) = timeline.sample(index).ok_or(Error::Encode)?;
            writer.write_audio(&samples(index), index * 800)?;
            writer.write(&image, pts, length)?;
        }
        let artifact = writer.finish(None)?;
        if artifact.info().frames != 300 || artifact.info().duration != Duration::from_secs(5) {
            return Err(Error::Finalize);
        }
        let file = if split { "stale.mp4" } else { "whole.mp4" };
        let output = Destination::new(root.join(file), Format::Mp4, false)?;
        Export::new(artifact.clone(), artifact.edit(), output)?
            .run(&AtomicBool::new(false), |_| {})?;
        drop(artifact);
        if fs::read_dir(root.join("scratch"))?.next().is_some() {
            return Err(Error::Finalize);
        }
        println!("ready {file}");
        Ok(())
    }
    pub(super) fn run() -> Result<()> {
        let folder = root()?;
        let timeline = positions()?;
        encode(&folder, &timeline, false)?;
        encode(&folder, &timeline, true)
    }
}
fn main() -> std::process::ExitCode {
    #[cfg(all(windows, feature = "native-tests"))]
    {
        std::panic::set_hook(Box::new(|_| eprintln!("failed panic")));
        match replay::run() {
            Ok(()) => return std::process::ExitCode::SUCCESS,
            Err(error) => eprintln!("failed {error}"),
        }
    }
    std::process::ExitCode::FAILURE
}
