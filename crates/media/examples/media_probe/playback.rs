//! Frame ownership, exact non-keyframe positioning, stalls and end state.
use lexift_media::{Artifact, Error, FrameCrop, Preview, PreviewNotice, Result, Speed, View};
use std::{
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, sync_channel},
    },
    time::Duration,
};

fn event(rx: &Receiver<PreviewNotice>) -> Result<PreviewNotice> {
    rx.recv_timeout(Duration::from_secs(6))
        .map_err(|_| Error::new("preview timeout"))
}

fn frame(rx: &Receiver<PreviewNotice>, id: u64, expected: u64, cropped: bool) -> Result<u64> {
    let PreviewNotice::Frame {
        request,
        serial,
        frame,
    } = event(rx)?
    else {
        return Err(Error::new("missing frame"));
    };
    if request != id || frame.index != expected {
        return Err(Error::Stale);
    }
    let (x, y) = if cropped { (0, 0) } else { (64usize, 48usize) };
    let width = frame.image.width() as usize;
    let mut decoded = 0;
    for bit in 0..10 {
        let offset = ((y + 16) * width + x + 8 + bit * 16) * 4;
        if frame.image.pixels[offset] > 128 {
            decoded |= 1 << bit
        }
    }
    if decoded != expected {
        return Err(Error::new("preview marker"));
    }
    Ok(serial)
}

fn ack(
    p: &Preview,
    rx: &Receiver<PreviewNotice>,
    id: u64,
    expected: u64,
    serial: u64,
) -> Result<()> {
    if p.presented(serial.wrapping_add(3)) != Err(Error::Stale) {
        return Err(Error::Stale);
    }
    p.presented(serial)?;
    if !matches!(event(rx)?, PreviewNotice::Presented{request,index,..} if request==id&&index==expected)
    {
        return Err(Error::Stale);
    }
    if p.discard(serial) != Err(Error::Stale) {
        return Err(Error::Stale);
    }
    Ok(())
}

fn player(source: &Artifact) -> Result<(Preview, Receiver<PreviewNotice>)> {
    let (tx, rx) = sync_channel(8);
    let preview = Preview::new(
        source.clone(),
        Arc::new(move |notice| {
            let _ = tx.try_send(notice);
        }),
    )?;
    Ok((preview, rx))
}

/// Match the editor's actual lifetime: one paused preview reader already
/// holds the MF runtime before the separate thumbnail task opens its reader.
pub fn with_paused_preview(source: &Artifact, run: impl FnOnce() -> Result<()>) -> Result<()> {
    let (preview, events) = player(source)?;
    let view = View::initial(source);
    preview.request(view)?;
    let serial = frame(&events, view.request, 0, false)?;
    ack(&preview, &events, view.request, 0, serial)?;
    let result = run();
    preview.close();
    if !matches!(event(&events)?, PreviewNotice::Retired) {
        return Err(Error::new("timeline preview retirement"));
    }
    result
}

pub fn inspect(source: &Artifact, crop: FrameCrop) -> Result<()> {
    let (p, rx) = player(source)?;
    let mut view = View::initial(source);
    p.request(view)?;
    let stale = frame(&rx, 1, 0, false)?;
    for request in 2..=100 {
        view.request = request;
        view.index = request % 19;
        view.edit.crop = Some(crop);
        view.muted = true;
        p.request(view)?;
    }
    if p.request(view) != Err(Error::Stale)
        || !matches!(
            rx.recv_timeout(Duration::from_millis(45)),
            Err(RecvTimeoutError::Timeout)
        )
    {
        return Err(Error::new("more than one frame in flight"));
    }
    p.discard(stale)?;
    let serial = frame(&rx, 100, view.index, true)?;
    ack(&p, &rx, 100, view.index, serial)?;
    if !matches!(
        rx.recv_timeout(Duration::from_millis(40)),
        Err(RecvTimeoutError::Timeout)
    ) {
        return Err(Error::new("paused preview advanced"));
    }
    for index in [source.info().frames - 1, 0, 7, 7] {
        view.index = index;
        view.request += 1;
        p.request(view)?;
        let serial = frame(&rx, view.request, index, true)?;
        ack(&p, &rx, view.request, index, serial)?;
    }
    view.edit.range = lexift_media::Range { start: 9, end: 23 };
    view.edit.speed = Speed::OneAndHalf;
    view.index = 9;
    view.playing = true;
    view.request += 1;
    p.request(view)?;
    let mut last = None;
    let mut saw_first = false;
    loop {
        match event(&rx)? {
            PreviewNotice::Frame {
                request,
                serial,
                frame,
            } if request == view.request => {
                if !(9..23).contains(&frame.index)
                    || last.is_some_and(|previous| previous >= frame.index)
                {
                    return Err(Error::new("out of selection"));
                }
                saw_first |= frame.index == 9;
                last = Some(frame.index);
                ack(&p, &rx, view.request, frame.index, serial)?;
            }
            PreviewNotice::Ended { request, index }
                if request == view.request && index == 22 && last == Some(22) && saw_first =>
            {
                break;
            }
            _ => return Err(Error::new("unexpected preview reply")),
        }
    }
    p.close();
    if !matches!(event(&rx)?, PreviewNotice::Retired) {
        return Err(Error::Stale);
    }
    let (count, run) = (50, View::initial(source));
    for index in 0..count {
        let (p, rx) = player(source)?;
        p.request(View {
            request: index + 1,
            index,
            ..run
        })?;
        let serial = frame(&rx, index + 1, index, false)?;
        if index % 2 == 0 {
            ack(&p, &rx, index + 1, index, serial)?
        }
        p.close();
        if !matches!(event(&rx)?, PreviewNotice::Retired) {
            return Err(Error::new("preview retirement"));
        }
    }
    Ok(())
}

/// Real-time, muted playback through the normal decoder and presentation
/// acknowledgements. The observer is a bounded test sink, not a sound
/// device or GPUI compositor. Never open a physical input or output.
pub fn clock(source: &Artifact, root: &std::path::Path) -> Result<()> {
    use std::{
        fs::File,
        io::{BufWriter, Write},
        time::Instant,
    };
    let folder = root.parent().ok_or(Error::PermissionDenied)?;
    let mut rows = BufWriter::new(File::create_new(folder.join("preview-clock.csv"))?);
    let (preview, events) = player(source)?;
    let view = View {
        playing: true,
        muted: true,
        ..View::initial(source)
    };
    let origin = Instant::now();
    preview.request(view)?;
    let mut previous = None;
    let mut count = 0u64;
    loop {
        match event(&events)? {
            PreviewNotice::Frame {
                request,
                serial,
                frame,
            } if request == view.request => {
                let index = frame.index;
                if frame.image.width() != 320
                    || frame.image.height() != 192
                    || index >= 36_000
                    || previous.map_or(index != 0, |last| index <= last)
                {
                    return Err(Error::new("preview sequence"));
                }
                let mut identity = 0;
                for bit in 0..10 {
                    let sample = frame.image.pixels[(64 * 320 + 72 + 16 * bit) * 4];
                    if (40..=210).contains(&sample) {
                        return Err(Error::new("preview contrast"));
                    }
                    if sample > 127 {
                        identity |= 1u64 << bit;
                    }
                }
                let pulse = u8::from(frame.image.pixels[(108 * 320 + 100) * 4] > 125);
                let pts = frame.pts_100ns;
                drop(frame);
                let before = origin.elapsed().as_micros();
                preview.presented(serial)?;
                let after = origin.elapsed().as_micros();
                writeln!(rows, "{index},{identity},{pts},{before},{after},{pulse}")?;
                if identity != index % 1024 || pulse != u8::from((60..72).contains(&(index % 120)))
                {
                    return Err(Error::new("preview identity"));
                }
                if !matches!(event(&events)?,PreviewNotice::Presented{request:r,index:i,playing:true} if r==request&&i==index)
                {
                    return Err(Error::new("presentation receipt"));
                }
                count += 1;
                previous = Some(index);
                if count.is_multiple_of(600) {
                    rows.flush()?;
                }
            }
            PreviewNotice::Ended { request, index }
                if request == view.request && index == 35_999 && previous == Some(index) =>
            {
                let end = origin.elapsed().as_micros();
                rows.flush()?;
                println!("passed preview count={count} end={end}");
                break;
            }
            _ => return Err(Error::new("unexpected preview event")),
        }
    }
    preview.close();
    if !matches!(event(&events)?, PreviewNotice::Retired) {
        return Err(Error::new("preview clock retirement"));
    }
    Ok(())
}
