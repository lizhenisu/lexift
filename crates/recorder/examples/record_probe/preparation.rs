//! Static synthetic HWND only. No source activation, input or media output.
use super::*;
use std::{os::windows::fs::MetadataExt, path::Path};

pub(super) fn verify_root(out: &Path, stamp: &str) -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .ok_or(Error::Stale)?;
    let permit = root.join("target/m14").join(stamp);
    let exe = env::current_exe()?;
    let expected = root.join("target/prepare-profile/release/examples/record_probe.exe");
    let valid = |path: &Path| {
        path.symlink_metadata()
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
    };
    if !stamp.bytes().enumerate().all(|(i, b)| match i {
        8 => b == b'T',
        15 => b == b'.',
        23 => b == b'Z',
        _ => b.is_ascii_digit(),
    }) || stamp.len() != 24
        || out != permit.join("clips")
        || !permit.ancestors().take(3).all(valid)
        || !exe.ancestors().skip(1).take(4).all(valid)
        || !exe.symlink_metadata()?.is_file()
        || exe.symlink_metadata()?.file_attributes() & 0x400 != 0
        || fs::read_dir(&permit)?.take(4).count() != 3
    {
        return Err(Error::PermissionDenied);
    }
    for name in ["native.log", "source.sha256", "probe.sha256"] {
        let meta = permit.join(name).symlink_metadata()?;
        if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > 64 {
            return Err(Error::PermissionDenied);
        }
    }
    let sha = fs::read_to_string(permit.join("probe.sha256"))?;
    let mode = if cfg!(feature = "adapter-output") {
        "mode Prepare output"
    } else if cfg!(feature = "adapter-low-power") {
        "mode Prepare low-power"
    } else if cfg!(feature = "adapter-profile") {
        "mode Prepare baseline"
    } else {
        "mode Prepare"
    };
    if fs::read_to_string(permit.join("native.log"))?.trim() != mode
        || sha.len() != 64
        || !sha.bytes().all(|b| b.is_ascii_hexdigit())
        || (exe != expected
            && exe
                != root
                    .join("target/m14/bin")
                    .join(format!("probe-{}.exe", &sha[..12])))
    {
        return Err(Error::PermissionDenied);
    }
    Ok(())
}

fn points(name: &str, seq: u64, marks: &[i64]) {
    let mut row = format!("{name} {seq}");
    for value in marks {
        use std::fmt::Write;
        write!(row, " {value}").unwrap();
    }
    println!("{row}");
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Trial {
    Sample,
    Withhold,
    Recovery,
}

impl Camera {
    fn prepare_only(&mut self, index: usize, video: Video, trial: Trial) -> Result<()> {
        let hwnd = HWND(self.sources[index] as _);
        let dpi = [96u32, 120][index];
        let mut rect = RECT::default();
        let mut pid = 0;
        // SAFETY: Only the live synthetic PID and its authenticated HWND.
        unsafe {
            if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0
                || pid != self.pid
                || GetDpiForWindow(hwnd) != dpi
            {
                return Err(Error::PermissionDenied);
            }
            GetWindowRect(hwnd, &mut rect).map_err(|_| Error::SourceLost)?;
        }
        let screen = Rect::new(rect.left, rect.top, rect.right, rect.bottom);
        if !recording_fixture_for_test(screen) {
            return Err(Error::PermissionDenied);
        }
        self.seq += 1;
        let mut id = Identity {
            session: self.seq,
            operation: self.seq,
            request: 1,
        };
        let request = Prepare {
            identity: id,
            video,
            bounds: Rect::new(
                rect.left,
                rect.top,
                rect.left.checked_add(640).ok_or(Error::Stale)?,
                rect.top.checked_add(360).ok_or(Error::Stale)?,
            ),
            monitor_bounds: screen,
            excluded_windows: Vec::new(),
        };
        let (send, inbox) = sync_channel(4);
        let listener: Listener = Arc::new(move |event| {
            let _ = send.try_send(event);
        });
        let start = Instant::now();
        let wait = || {
            inbox
                .recv_timeout(Duration::from_secs(8))
                .map_err(|_| Error::Unavailable)
        };
        let timing = if trial == Trial::Withhold {
            self.host
                .profile_wait_for_test(request, listener)?
                .blocked()?;
            // The real reader has the validated READY, but the controller
            // cannot complete. Only release may wake it before its timeout.
            if !matches!(inbox.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)) {
                return Err(Error::Stale);
            }
            None
        } else {
            let ticket = self.host.profile_prepare_for_test(request, listener)?;
            if !matches!(wait()?,Notice::Prepared(owner) if owner==id) {
                return Err(Error::SourceLost);
            }
            Some(ticket.observed(id)?)
        };
        let preparation = start.elapsed().as_micros();
        let stop = Instant::now();
        self.host.release(next(&mut id))?;
        if !matches!(wait()?,Notice::Retired(owner) if owner==id) || inbox.try_recv().is_ok() {
            return Err(Error::Stale);
        }
        let retirement = stop.elapsed().as_micros();
        if !recording_fixture_for_test(screen)
            || fs::read_dir(self.out.join("scratch"))?.next().is_some()
        {
            return Err(Error::SourceLost);
        }
        if trial != Trial::Sample {
            // Stay well inside the normal five-second READY deadline. A
            // natural timeout followed by cancellation must never count.
            if preparation > 3_000_000 || retirement > 1_500_000 {
                return Err(Error::Unavailable);
            }
            let action = if trial == Trial::Withhold {
                "held"
            } else {
                "retried"
            };
            println!(
                "probe {action} {} {dpi} {preparation} {retirement}",
                self.seq
            );
            return Ok(());
        }
        let timing = timing.ok_or(Error::Stale)?;
        println!(
            "prepare {} {} {} {:?} {} {}",
            self.seq,
            dpi,
            video.frame_rate.get(),
            video.quality,
            preparation,
            retirement
        );
        points("controller-v2", self.seq, &timing.host);
        points("producer", self.seq, &timing.worker);
        #[cfg(feature = "adapter-profile")]
        {
            let path = if cfg!(feature = "adapter-output") {
                "r10-gpu-output"
            } else if cfg!(feature = "adapter-low-power") {
                "r10-gpu-low-power"
            } else {
                "r10-gpu-baseline"
            };
            let [rank, low, owner] = timing.adapter;
            println!("{path} {} {rank} {low} {owner}", self.seq);
        }
        Ok(())
    }

    pub(super) fn measure_preparation(&mut self) -> Result<()> {
        if cfg!(debug_assertions) {
            return Err(Error::PermissionDenied);
        }
        // The runner, not the recorder, creates this empty sentinel folder.
        fs::create_dir(self.out.join("scratch"))?;
        for pass in 0..3 {
            for frame_rate in [FrameRate::Fps30, FrameRate::Fps60] {
                for quality in [Quality::Standard, Quality::High] {
                    for display in 0..2 {
                        self.prepare_only(
                            (display + pass) % 2,
                            Video {
                                frame_rate,
                                quality,
                            },
                            Trial::Sample,
                        )?;
                    }
                }
            }
        }
        for index in 0..2 {
            self.prepare_only(index, Video::default(), Trial::Withhold)?;
            self.prepare_only(index, Video::default(), Trial::Recovery)?;
        }
        if fs::read_dir(&self.out)?.take(2).count() != 1 {
            return Err(Error::Stale);
        }
        println!("prepared 24 released 24");
        Ok(())
    }
}
