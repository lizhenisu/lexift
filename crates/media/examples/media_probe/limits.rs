//! Exact GIF sharing limits and an odd output extent derived from an even
//! NV12 crop. The moving marker uses 12 bits to avoid index wrap.
use lexift_media::{
    Artifact, AudioMode, Destination, Edit, Error, Export, Format, FrameCrop, FrameRate,
    GifRejection, Quality, Range, Result, Speed, Video, clock::Clock, codec::Writer,
};
use std::{fs, path::Path, sync::atomic::AtomicBool, time::Duration};

fn source(root: &Path, width: usize, height: usize, frames: u64, edge: usize) -> Result<Artifact> {
    let video = Video {
        frame_rate: FrameRate::Fps30,
        quality: Quality::High,
    };
    let writer = Writer::new(
        &root.join("scratch"),
        width as u32,
        height as u32,
        AudioMode::Silent,
        video,
    )?;
    let mut image = vec![128; width * height * 3 / 2];
    let (luma, uv) = image.split_at_mut(width * height);
    for row in 32..height {
        let start = row * width;
        luma[start..start + edge].fill(32);
        luma[start + edge..start + width].fill(63);
        if row % 2 == 0 {
            let offset = row / 2 * width;
            uv[offset..offset + edge]
                .as_chunks_mut::<2>()
                .0
                .fill([240, 118]);
            uv[offset + edge..offset + width]
                .as_chunks_mut::<2>()
                .0
                .fill([102, 240]);
        }
    }
    let clock = Clock::new(30, Duration::ZERO).ok_or(Error::Encode)?;
    for index in 0..frames {
        for row in 0..32 {
            for bit in 0..12 {
                let offset = row * width + bit * 16;
                image[offset..offset + 16].fill(if index & (1 << bit) != 0 { 235 } else { 16 });
            }
        }
        let (pts, duration) = clock.sample(index).ok_or(Error::Encode)?;
        writer.write(&image, pts, duration)?;
    }
    writer.finish(None)
}

fn publish(root: &Path, original: &Artifact, name: &str, edit: Edit, format: Format) -> Result<()> {
    let destination = Destination::new(
        root.join(format!("{name}.{}", format.extension())),
        format,
        false,
    )?;
    Export::new(original.clone(), edit, destination)?.run(&AtomicBool::new(false), |_| {})
}

pub fn run(root: &Path) -> Result<()> {
    let original = source(root, 192, 96, 3601, 192)?;
    publish(root, &original, "source", original.edit(), Format::Mp4)?;
    for (label, speed, n) in [
        ("normal", Speed::Normal, 1800),
        ("faster", Speed::OneAndHalf, 2700),
        ("double", Speed::Double, 3600),
    ] {
        let mut edit = Edit {
            range: Range::full(n + 1),
            speed,
            ..original.edit()
        };
        let file = root.join(format!("rejected-{label}.gif"));
        let rejected = Destination::new(file.clone(), Format::Gif, false)?;
        if original.info().gif_plan(edit) != Err(GifRejection::TooLong)
            || Export::new(original.clone(), edit, rejected).is_ok()
            || file.exists()
        {
            return Err(Error::new("GIF overrun accepted"));
        }
        for (suffix, end) in [("exact", n + 1), ("short", n)] {
            edit.range = Range { start: 1, end };
            let plan = original
                .info()
                .gif_plan(edit)
                .map_err(|_| Error::Unsupported)?;
            if plan.frames != 900 || plan.palette_frames().len() != 60 {
                return Err(Error::new("GIF boundary changed"));
            }
            publish(
                root,
                &original,
                &format!("{label}-{suffix}"),
                edit,
                Format::Gif,
            )?;
        }
    }
    drop(original);
    let odd = source(root, 832, 1080, 11, 804)?;
    let crop = Edit {
        crop: Some(FrameCrop {
            left: 0,
            top: 0,
            right: 804,
            bottom: 1080,
        }),
        ..odd.edit()
    };
    publish(root, &odd, "portrait", odd.edit(), Format::Mp4)?;
    publish(root, &odd, "odd", crop, Format::Gif)?;
    drop(odd);
    if fs::read_dir(root.join("scratch"))?.next().is_some() || fs::read_dir(root)?.count() != 10 {
        return Err(Error::new("unexpected file at GIF boundary"));
    }
    println!("passed limits rejected=3 accepted=6 odd=1");
    println!("passed release");
    Ok(())
}
