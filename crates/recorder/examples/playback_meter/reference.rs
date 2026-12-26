//! Reference clock from a separate, shared, nonpersistent render stream.
//! Neither the player nor the observed image timing participates in the
//! reference. Output is possible only for the explicitly authorized cases.
use crate::{
    device::{Event, Started, Watch, native, pcm},
    fixture::Guard,
    source,
};
use std::{
    ptr,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
        Media::Audio::*,
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
            Threading::{CreateEventW, WaitForSingleObject},
        },
    },
    core::{HRESULT, Interface},
};

type Check<T> = Result<T, &'static str>;
const PERIOD: usize = 96_000;
const SAMPLES: usize = PERIOD * 2;

fn route() -> Check<IMMDevice> {
    // SAFETY: The caller holds a live MTA. Render only, no configuration.
    unsafe {
        let list: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(native("devices"))?;
        list.GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(native("route"))
    }
}

fn same_route(a: &IMMDevice, b: &IMMDevice) -> Check<bool> {
    // Only compare in memory. Never serialize or print either endpoint ID.
    struct Id(windows::core::PWSTR);
    impl Drop for Id {
        fn drop(&mut self) {
            // SAFETY: This allocation was returned by IMMDevice::GetId.
            unsafe {
                CoTaskMemFree(Some(self.0.0.cast()));
            }
        }
    }
    // SAFETY: GetId returns a null-terminated endpoint identifier. Both
    // allocations remain owned here throughout the comparison.
    unsafe {
        let x = Id(a.GetId().map_err(native("first-id"))?);
        let y = Id(b.GetId().map_err(native("second-id"))?);
        Ok(!x.0.is_null() && !y.0.is_null() && x.0.as_wide() == y.0.as_wide())
    }
}

fn enqueue(render: &IAudioRenderClient, first: usize, n: usize) -> Check<()> {
    if n == 0 || n > 48_000 || first > SAMPLES || n > SAMPLES - first {
        return Err("reference-bounds");
    }
    // SAFETY: Initialization fixes signed interleaved 16-bit stereo.
    // Release the entire reservation before returning to the event loop.
    unsafe {
        let bytes = render.GetBuffer(n as u32).map_err(native("reserve"))?;
        if bytes.is_null() {
            let _ = render.ReleaseBuffer(0, 0);
            return Err("empty-reference");
        }
        for i in 0..n {
            let pair = source::signal(first + i, PERIOD).map(|v| (v * 32767.).round() as i16);
            ptr::write_unaligned(bytes.add(4 * i).cast::<[i16; 2]>(), pair);
        }
        render.ReleaseBuffer(n as u32, 0).map_err(native("enqueue"))
    }
}

#[derive(Clone, Copy)]
struct Tick {
    pos: u64,
    qpc: u64,
}
fn position(clock: &IAudioClock) -> Check<Option<Tick>> {
    let (mut pos, mut qpc) = (0, 0);
    // SAFETY: Inspect the original HRESULT. The generated projection merges
    // S_FALSE (inaccurate) with S_OK, which would distort the reference.
    let result = unsafe { (clock.vtable().GetPosition)(clock.as_raw(), &mut pos, &mut qpc) };
    result.ok().map_err(native("get-position"))?;
    Ok((result == HRESULT(0) && pos != 0 && qpc != 0).then_some(Tick { pos, qpc }))
}

pub struct Reference {
    endpoint: IMMDevice,
    _runtime: lexift_media::codec::Runtime,
}
impl Reference {
    pub fn start() -> Check<Self> {
        let runtime = lexift_media::codec::Runtime::start().map_err(|_| "reference-startup")?;
        Ok(Self {
            endpoint: route()?,
            _runtime: runtime,
        })
    }
    fn check(&self, guard: Guard) -> Check<()> {
        guard.check().map_err(|_| "interrupted")?;
        if !same_route(&self.endpoint, &route()?)? {
            return Err("route-changed");
        }
        Ok(())
    }
    pub fn measure(&self, guard: Guard, side: &'static str) -> Check<()> {
        self.check(guard)?;
        let mut watch = Watch::start()?;
        let (frequency, ticks) = self.render(guard)?;
        self.check(guard)?;
        let measured = watch.join()?;
        if !measured.complete()
            || measured.pulses.len() != 2
            || !(24..=512).contains(&measured.amplitude)
        {
            return Err("reference-signals");
        }
        println!(
            "ref {side} {frequency} {} {} {} {} {} {} {}",
            ticks.len(),
            measured.packets,
            measured.frames,
            measured.gaps,
            measured.amplitude,
            measured.first,
            measured.last
        );
        for t in ticks {
            println!("position {} {}", t.pos, t.qpc);
        }
        for p in measured.pulses {
            println!(
                "tone {} {} {} {} {} {}",
                p.at, p.frames, p.energy[0], p.energy[1], p.crossings[0], p.crossings[1]
            );
        }
        Ok(())
    }
    fn render(&self, guard: Guard) -> Check<(u64, Vec<Tick>)> {
        let mut ticks = Vec::with_capacity(2048);
        // SAFETY: This is an unnamed event owned by this rendering thread.
        let event = Event(
            unsafe { CreateEventW(None, false, false, None) }.map_err(native("render-event"))?,
        );
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
            | AUDCLNT_STREAMFLAGS_NOPERSIST;
        // SAFETY: Private shared stream, auto conversion only for render.
        let (client, render, clock, size, frequency) = unsafe {
            let client: IAudioClient = self
                .endpoint
                .Activate(CLSCTX_ALL, None)
                .map_err(native("render-client"))?;
            client
                .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 800_000, 0, &pcm(), None)
                .map_err(native("format"))?;
            client
                .SetEventHandle(event.0)
                .map_err(native("render-notify"))?;
            let render: IAudioRenderClient = client.GetService().map_err(native("render"))?;
            let clock: IAudioClock = client.GetService().map_err(native("clock"))?;
            let size = client.GetBufferSize().map_err(native("capacity"))? as usize;
            let freq = clock.GetFrequency().map_err(native("frequency"))?;
            (client, render, clock, size, freq)
        };
        if !(48..=48_000).contains(&size) || frequency == 0 {
            return Err("render-parameters");
        }
        enqueue(&render, 0, size)?;
        let mut sent = size;
        self.check(guard)?;
        // SAFETY: Event, format, stream and initial buffer are ready.
        unsafe { client.Start() }.map_err(native("render-start"))?;
        let _stream = Started(client.clone());
        let deadline = Instant::now() + Duration::from_secs(7);
        loop {
            if Instant::now() >= deadline {
                return Err("reference-timeout");
            }
            guard.check().map_err(|_| "interrupted")?;
            // SAFETY: The event remains alive until all stream objects retire.
            match unsafe { WaitForSingleObject(event.0, 60) } {
                WAIT_TIMEOUT => continue,
                WAIT_OBJECT_0 => (),
                _ => return Err("render-wait"),
            }
            if let Some(tick) = position(&clock)? {
                if ticks.len() == 2048 {
                    return Err("too-many-clock-samples");
                }
                ticks.push(tick);
            }
            // SAFETY: Query padding on this client's owning thread.
            let used = unsafe { client.GetCurrentPadding() }.map_err(native("padding"))? as usize;
            if used > size || used == 0 && sent < SAMPLES {
                return Err("render-starved");
            }
            if sent == SAMPLES && used == 0 {
                break;
            }
            let available = (size - used).min(SAMPLES - sent);
            if available > 0 {
                enqueue(&render, sent, available)?;
                sent += available;
            }
        }
        Ok((frequency, ticks))
    }
}
