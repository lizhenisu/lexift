//! A generated 1440p chart stresses both GIF passes. Only the current
//! NV12 image is live while writing the source.
use lexift_media::{
    AudioMode, Destination, Error, Export, ExportStage, Format, FrameRate, Quality, Result, Video,
    clock::Clock, codec::Writer,
};
use std::{cell::Cell, fs, path::Path, sync::atomic::AtomicBool, time::Duration};

pub(super) const W: usize = 2560;
pub(super) const H: usize = 1440;
pub(super) const FRAMES: u64 = 126;
const BARS: [(u8, u8, u8); 4] = [
    (63, 102, 240),
    (173, 42, 26),
    (32, 240, 118),
    (106, 128, 128),
];

pub(super) fn background() -> Vec<u8> {
    let mut frame = vec![128; W * H * 3 / 2];
    let (luma, uv) = frame.split_at_mut(W * H);
    luma.fill(32);
    for row in luma.as_chunks_mut::<W>().0.iter_mut().take(552).skip(180) {
        for (x, l) in row.iter_mut().enumerate() {
            *l = 16 + (219 * x / (W - 1)) as u8;
        }
    }
    luma[552 * W..888 * W].fill(118);
    for y in (552..888).step_by(2) {
        for x in (0..W).step_by(2) {
            let at = y / 2 * W + x;
            uv[at] = 64 + (128 * x / W) as u8;
            uv[at + 1] = 64 + (128 * (y - 552) / 336) as u8;
        }
    }
    for y in (888..1152).step_by(2) {
        for (index, (l, u, v)) in BARS.into_iter().enumerate() {
            let x = index * (W / 4);
            let p = y * W + x;
            luma[p..p + W / 4].fill(l);
            luma[p + W..p + W + W / 4].fill(l);
            let c = y / 2 * W + x;
            for pair in uv[c..c + W / 4].as_chunks_mut::<2>().0.iter_mut() {
                pair.copy_from_slice(&[u, v]);
            }
        }
    }
    frame
}
pub(super) fn advance(frame: &mut [u8], index: u64) {
    for y in 40..144 {
        for bit in 0..8 {
            let at = y * W + 64 + bit * 128;
            frame[at..at + 96].fill(if index & (1 << bit) == 0 { 16 } else { 235 });
        }
    }
    let left = 16 + (index as usize * 58) % (W - 112);
    for row in frame[1152 * W..H * W].as_chunks_mut::<W>().0.iter_mut() {
        row.fill(32);
        row[left..left + 80].fill(235);
    }
}
pub fn run(root: &Path) -> Result<()> {
    let video = Video {
        frame_rate: FrameRate::Fps30,
        quality: Quality::High,
    };
    let writer = Writer::new(
        &root.join("scratch"),
        W as u32,
        H as u32,
        AudioMode::Silent,
        video,
    )?;
    let clock = Clock::new(30, Duration::ZERO).ok_or(Error::Encode)?;
    let mut image = background();
    for index in 0..FRAMES {
        advance(&mut image, index);
        let (pts, duration) = clock.sample(index).ok_or(Error::Encode)?;
        writer.write(&image, pts, duration)?;
    }
    drop(image);
    let source = writer.finish(None)?;
    let plan = source
        .info()
        .gif_plan(source.edit())
        .map_err(|_| Error::Unsupported)?;
    if (plan.width, plan.height, plan.frames) != (960, 540, 63) || plan.palette_frames().len() != 60
    {
        return Err(Error::new("large GIF sampling plan"));
    }
    let before = Destination::new(root.join("chart.mp4"), Format::Mp4, false)?;
    let cancel = AtomicBool::new(false);
    Export::new(source.clone(), source.edit(), before)?.run(&cancel, |_| {})?;
    let after = Destination::new(root.join("chart.gif"), Format::Gif, false)?;
    let analyzed = Cell::new(0);
    let written = Cell::new(0);
    Export::new(source.clone(), source.edit(), after)?.run(&cancel, |p| match p.stage {
        ExportStage::AnalyzingColors => analyzed.set(p.completed),
        ExportStage::EncodingGif => written.set(p.completed),
        _ => {}
    })?;
    drop(source);
    if analyzed.get() != 61
        || written.get() != 63
        || fs::read_dir(root.join("scratch"))?.next().is_some()
        || fs::read_dir(root)?.count() != 3
    {
        return Err(Error::new("large GIF export or retirement"));
    }
    println!("passed palette source=126 samples=60 frames=63");
    println!("passed release");
    Ok(())
}
