//! Single-use opt-in controller. Only this process holds the original backup.
//! Normal exit, stdin closure, timeout and unwinding share the same finalizer.
use super::{
    super::{
        Backup, Snapshot, backup, capture,
        restore::{self, Owner, Writer},
        snapshot, write_text_if_current,
    },
    samples::Sample,
    witness::Witness,
    *,
};
use std::{
    io::{self, BufRead, Read, Write},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Origin {
    stamp: u32,
    hwnd: isize,
    process: Option<u32>,
}

impl Origin {
    fn read(guard: &Open) -> Result<Self, Error> {
        let hwnd = owner();
        let process = guard.source();
        valid(hwnd.is_null() == process.is_none())?;
        Ok(Self {
            stamp: guard.stamp().ok_or(Error::Unavailable)?,
            hwnd: hwnd as isize,
            process,
        })
    }
}

struct Guardian {
    session: &'static Mapping,
    primary: Owner,
    alternate: Owner,
    origin: Origin,
    original: Backup,
    spare: Backup,
    witness: Witness,
    dirty: bool,
    mutated: bool,
    restored: Option<Origin>,
    finishing: bool,
    issued: u32,
    sample: Option<Sample>,
    armed: u32,
    receipt: Option<u32>,
    previous: Option<Witness>,
}

fn checked_media(lock: &Open, version: u32) -> Result<Witness, Error> {
    Witness::from(&capture(lock, version)?)
}

impl Guardian {
    fn begin() -> Result<Self, Error> {
        let primary = Owner::local()?;
        let alternate = Owner::local()?;
        let mapping = Mapping::attach(true)?;
        mapping.control().guardian.store(primary.0 as isize, SeqCst);
        mapping.control().guardian_pid.store(pid(), SeqCst);
        SESSION.set(mapping).map_err(|_| Error::Unavailable)?;
        let session = SESSION.get().ok_or(Error::Unavailable)?;
        let origin = {
            let guard = Open::acquire(null_mut())?;
            let origin = Origin::read(&guard)?;
            // Enumerate first. An unknown medium or explicit exclusion
            // prevents even the first payload from being materialized.
            let formats = guard.formats()?;
            if formats.iter().any(|(_, kind)| *kind == Kind::Excluded) {
                return Err(Error::Sensitive);
            }
            if formats.iter().any(|(_, kind)| *kind == Kind::Unknown) {
                return Err(Error::Unsupported);
            }
            guard.inspect()?;
            valid(Origin::read(&guard)? == origin)?;
            origin
        };
        // The public production backup must succeed. An independently staged
        // second copy must match byte-for-byte before we authorize a write.
        let original = backup(origin.stamp)?;
        let witness = Witness::from(&original)?;
        let spare = {
            let guard = Open::acquire(null_mut())?;
            valid(Origin::read(&guard)? == origin)?;
            let spare = capture(&guard, origin.stamp)?;
            valid(Origin::read(&guard)? == origin && Witness::from(&spare)? == witness)?;
            spare
        };
        Ok(Self {
            session,
            primary,
            alternate,
            origin,
            original,
            spare,
            witness,
            dirty: false,
            mutated: false,
            restored: None,
            finishing: false,
            issued: 0,
            sample: None,
            armed: 0,
            receipt: None,
            previous: None,
        })
    }

    fn stamp(&self) -> u32 {
        self.session.control().stamp.load(SeqCst)
    }

    fn authorize_current(&self, guard: &Open) -> Result<(), Error> {
        if !self.dirty {
            return valid(Origin::read(guard)? == self.origin);
        }
        if matches_lease(self.session) {
            marker_matches(guard, self.session)?;
            return valid(matches_lease(self.session));
        }
        // A genuine EDIT performs WM_COPY itself, so its first replacement
        // has no test marker. Accept only the armed control's exact payload.
        if self.armed == COPY && matches_edit(self.session) {
            let observed = self.session.control().copied.load(SeqCst);
            valid(observed == 0 || raw_stamp() == Some(observed))?;
            return temporary_matches(guard, self.session);
        }
        Err(Error::Changed)
    }

    fn publish(&mut self, sample: Sample, alternate: bool) -> Result<(), Error> {
        let round = self.issued.checked_add(1).ok_or(Error::Unavailable)?;
        let mut prepared = samples::prepare(self.session, sample, round)?;
        let hwnd = if alternate {
            self.alternate.0
        } else {
            self.primary.0
        };
        let mut guard = Open::acquire(hwnd)?;
        self.authorize_current(&guard)?;
        guard.clear()?;
        self.dirty = true;
        self.mutated = true;
        self.issued = round;
        self.session.control().round.store(round, SeqCst);
        let result = (|| {
            for item in &mut prepared {
                guard.put(item)?;
            }
            valid(owner() == hwnd && owns(hwnd, pid()))?;
            marker_matches(&guard, self.session)?;
            let stamp = guard.stamp().ok_or(Error::Unavailable)?;
            self.session.record_owner(hwnd, pid(), stamp, READY);
            self.sample = Some(sample);
            self.armed = 0;
            self.previous = None;
            Ok(())
        })();
        if result.is_err() && owner() == hwnd && owns(hwnd, pid()) {
            // No release or second writer can intervene during this operation.
            self.recover_locked(&mut guard, hwnd)?;
        }
        result?;
        close_sample(guard, hwnd, self.stamp())?;
        Ok(())
    }

    fn recover_locked(&mut self, guard: &mut Open, hwnd: HWND) -> Result<(), Error> {
        self.session.control().phase.store(CLOSED, SeqCst);
        let restored = match restore::publish_saved(guard, &self.original) {
            Ok(stamp) => stamp,
            Err(_) if owner() == hwnd && owns(hwnd, pid()) => {
                restore::publish_saved(guard, &self.spare)?
            }
            Err(_) => return Err(Error::RestoreFailed),
        };
        // Never overwrite a successfully restored original a second time,
        // including when verification itself fails.
        self.dirty = false;
        valid(owner() == hwnd && owns(hwnd, pid()))?;
        if checked_media(guard, restored)? != self.witness {
            return Err(Error::RestoreFailed);
        }
        self.restored = Some(Origin::read(guard)?);
        Ok(())
    }

    fn recovery_lock(&self, hwnd: HWND) -> Result<Open, Error> {
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            match Open::acquire(hwnd) {
                Err(Error::Busy) if Instant::now() < until => continue,
                result => return result,
            }
        }
    }

    fn finish(&mut self) -> Result<(), Error> {
        // A failed identity check must be terminal. Do not try a second
        // replacement during Drop, even if an external writer changes again.
        self.finishing = true;
        if !self.mutated {
            return Ok(());
        }
        if self.armed == COPY && self.session.phase() == COPY {
            // Stop dispatches while the old stamp is still current. A
            // request that crossed the final pre-dispatch check may already
            // be in SendMessageTimeoutW (120 ms). Keep pumping our owner
            // until that handoff drains, before returning the original.
            let lock = self.recovery_lock(self.primary.0)?;
            if matches_lease(self.session) && self.session.phase() == COPY {
                self.authorize_current(&lock)?;
                self.session.control().phase.store(DRAIN_COPY, SeqCst);
                drop(lock);
                let until = Instant::now() + Duration::from_millis(250);
                while Instant::now() < until && matches_lease(self.session) {
                    pump();
                    thread::sleep(Duration::from_millis(4));
                }
            }
        }
        if self.dirty {
            let mut lock = self.recovery_lock(self.primary.0)?;
            self.authorize_current(&lock)?;
            self.recover_locked(&mut lock, self.primary.0)?;
        }
        let restored = self.restored.ok_or(Error::RestoreFailed)?;
        // Reopen to check what the next consumer will actually see.
        let lock = self.recovery_lock(null_mut())?;
        valid(Origin::read(&lock)? == restored)?;
        if checked_media(&lock, restored.stamp)? != self.witness {
            return Err(Error::RestoreFailed);
        }
        Ok(())
    }

    fn expect(&self, sample: Sample) -> Result<(), Error> {
        valid(self.sample == Some(sample))?;
        let guard = Open::acquire(null_mut())?;
        self.authorize_current(&guard)?;
        valid(matches_lease(self.session))?;
        let stamp = self.stamp();
        drop(guard);
        match sample {
            Sample::Image => {
                let Some(Snapshot::Image(image)) = snapshot(stamp)? else {
                    return Err(Error::Invalid);
                };
                valid(
                    (image.width, image.height) == (300, 180) && image.rgba()? == samples::pixels(),
                )?;
            }
            Sample::Rich | Sample::Plain => {
                let expected = if sample == Sample::Rich {
                    RICH
                } else {
                    SELECTION
                };
                valid(matches!(snapshot(stamp)?,Some(Snapshot::Text(value)) if value==expected))?;
            }
            Sample::Private => valid(matches!(backup(stamp), Err(Error::Unsupported)))?,
        }
        valid(matches_lease(self.session))
    }

    fn restore_sample(
        &mut self,
        saved: &Backup,
        round: u32,
        sample: Sample,
        witness: &Witness,
    ) -> Result<(), Error> {
        let mut lock = Open::acquire(self.primary.0)?;
        self.authorize_current(&lock)?;
        let restored = match restore::replace(&mut lock, saved, self.stamp(), pid()) {
            Ok(stamp) => stamp,
            Err(error) => {
                if owner() == self.primary.0 && owns(self.primary.0, pid()) {
                    // No one else can have written inside this same lock.
                    self.recover_locked(&mut lock, self.primary.0)?;
                }
                return Err(error);
            }
        };
        self.session.control().round.store(round, SeqCst);
        self.session
            .record_owner(self.primary.0, pid(), restored, READY);
        self.sample = Some(sample);
        marker_matches(&lock, self.session)?;
        valid(checked_media(&lock, restored)? == *witness)?;
        close_sample(lock, self.primary.0, restored)?;
        self.expect(sample)
    }

    fn self_test(&mut self) -> Result<(), Error> {
        self.publish(Sample::Rich, false)?;
        self.expect(Sample::Rich)?;
        let initial = self.stamp();
        let saved_round = self.session.round();
        let saved = backup(initial)?;
        let witness = Witness::from(&saved)?;
        let held = Open::acquire(self.primary.0)?;
        let busy = thread::spawn(move || matches!(snapshot(initial), Err(Error::Busy)))
            .join()
            .map_err(|_| Error::Unavailable)?;
        drop(held);
        valid(busy && saved.verify(initial))?;
        self.publish(Sample::Plain, false)?;
        self.expect(Sample::Plain)?;
        self.restore_sample(&saved, saved_round, Sample::Rich, &witness)?;
        report("tested", "rich-restore", 1)?;

        self.publish(Sample::Private, false)?;
        self.expect(Sample::Private)?;
        report("tested", "opaque-rejected", 1)?;
        self.publish(Sample::Image, false)?;
        self.expect(Sample::Image)?;
        let saved = backup(self.stamp())?;
        self.publish(Sample::Plain, false)?;
        let temporary = self.stamp();
        self.publish(Sample::Rich, true)?;
        valid(saved.restore_if_current(temporary, pid()) == Err(Error::Changed))?;
        self.expect(Sample::Rich)?;
        report("tested", "competing-owner", 1)?;

        self.publish(Sample::Image, false)?;
        let image = backup(self.stamp())?;
        let image_round = self.session.round();
        let witness = Witness::from(&image)?;
        self.publish(Sample::Plain, false)?;
        self.restore_sample(&image, image_round, Sample::Image, &witness)?;
        report("tested", "image-restored", 1)?;

        for mode in [WRITE_TEXT, WRITE_TRIM, WRITE_SELECTION] {
            self.publish(Sample::Rich, false)?;
            self.session.control().phase.store(mode, SeqCst);
            write_text_if_current(self.stamp(), expected_text(mode)?)?;
            let lock = Open::acquire(null_mut())?;
            samples::plain(&lock, self.session, mode)?;
            drop(lock);
        }
        report("tested", "conditional-unicode", 3)?;
        self.publish(Sample::Rich, false)?;
        Ok(())
    }

    fn arm(&mut self, actor: u32, mode: u32, edit: Option<(u32, isize)>) -> Result<(), Error> {
        valid(
            self.armed == 0
                && actor != 0
                && actor != pid()
                && self.session.phase() == READY
                && self.receipt.is_none()
                && self.sample == Some(Sample::Rich),
        )?;
        let control = self.session.control();
        valid(control.app.load(SeqCst) == actor)?;
        let lock = Open::acquire(null_mut())?;
        self.authorize_current(&lock)?;
        if let Some((source, window)) = edit {
            valid(owns(window as HWND, source) && source != actor && source != pid())?;
            // SAFETY: The controller supplied this exact EDIT. Only its
            // live root in the very same fixture process is also eligible.
            let root = unsafe { GetAncestor(window as HWND, GA_ROOT) };
            valid(owns(root, source))?;
            let mut class = [0u16; 64];
            // SAFETY: Only the supplied fixture's class is inspected.
            let n =
                unsafe { GetClassNameW(window as HWND, class.as_mut_ptr(), class.len() as i32) };
            valid(
                n > 0
                    && String::from_utf16_lossy(&class[..n as usize]).eq_ignore_ascii_case("EDIT"),
            )?;
            control.source.store(source, SeqCst);
            control.edit.store(window, SeqCst);
            control.edit_root.store(root as isize, SeqCst);
            control.copied.store(0, SeqCst);
            self.previous = Some(checked_media(&lock, self.stamp())?);
        }
        self.armed = mode;
        control.phase.store(mode, SeqCst);
        Ok(())
    }

    fn accept_handoff(&mut self) -> Result<(), Error> {
        if !matches!(self.session.phase(), SEALED_RESTORE | SEALED_WRITE) {
            return Ok(());
        }
        let mode = self.armed;
        valid(self.receipt.is_none() && mode != 0)?;
        let lock = Open::acquire(null_mut())?;
        self.authorize_current(&lock)?;
        valid(
            matches_lease(self.session)
                && self.session.control().owner_pid.load(SeqCst)
                    == self.session.control().app.load(SeqCst),
        )?;
        if mode == COPY {
            valid(
                self.session.phase() == SEALED_RESTORE
                    && self.previous.as_ref() == Some(&checked_media(&lock, self.stamp())?),
            )?;
        } else {
            valid(self.session.phase() == SEALED_WRITE)?;
            samples::plain(&lock, self.session, mode)?;
        }
        drop(lock);
        // The application worker is waiting without a clipboard lock.
        // Reclaim before signalling it, independently of UI or script timing.
        self.publish(Sample::Rich, false)?;
        self.receipt = Some(mode);
        self.session.acknowledge()
    }

    fn verify_action(&mut self, mode: u32) -> Result<(), Error> {
        valid(self.receipt == Some(mode))?;
        self.expect(Sample::Rich)?;
        self.receipt = None;
        Ok(())
    }

    fn step(&mut self, line: &str) -> Result<(), Error> {
        let parts: Vec<_> = line.split_ascii_whitespace().collect();
        let number = |s: &str| s.parse::<u32>().map_err(|_| Error::Invalid);
        let command = |s: &str| match s {
            "text" => Ok(WRITE_TEXT),
            "trim" => Ok(WRITE_TRIM),
            "selection" => Ok(WRITE_SELECTION),
            _ => Err(Error::Invalid),
        };
        let sample = |s: &str| match s {
            "text" => Ok(Sample::Rich),
            "image" => Ok(Sample::Image),
            _ => Err(Error::Invalid),
        };
        match parts.as_slice() {
            ["seed", kind] if self.armed == 0 && self.receipt.is_none() => {
                self.publish(sample(kind)?, false)
            }
            ["verify", kind] if self.armed == 0 && self.receipt.is_none() => {
                self.expect(sample(kind)?)
            }
            ["arm-copy", source, hwnd, actor] => self.arm(
                number(actor)?,
                COPY,
                Some((number(source)?, hwnd.parse().map_err(|_| Error::Invalid)?)),
            ),
            ["arm-write", actor, kind] => self.arm(number(actor)?, command(kind)?, None),
            ["verify-restored"] => self.verify_action(COPY),
            ["verify-write", kind] => self.verify_action(command(kind)?),
            ["release-app", actor] if self.armed == 0 && self.receipt.is_none() => {
                let guard = Open::acquire(null_mut())?;
                self.authorize_current(&guard)?;
                valid(owner() == self.primary.0)?;
                self.session
                    .control()
                    .app
                    .compare_exchange(number(actor)?, 0, SeqCst, SeqCst)
                    .map_err(|_| Error::Changed)?;
                Ok(())
            }
            _ => Err(Error::Invalid),
        }
    }
}

impl Drop for Guardian {
    fn drop(&mut self) {
        if self.dirty && !self.finishing {
            let _ = self.finish();
        }
        self.session.control().phase.store(CLOSED, SeqCst);
    }
}

fn report(state: &str, tag: &str, count: usize) -> Result<(), Error> {
    let mut output = io::stdout().lock();
    writeln!(output, "LEXIFT-GUARD {state} {tag} {count}")
        .and_then(|()| output.flush())
        .map_err(|_| Error::Unavailable)
}

fn pump() {
    // The EDIT and the app may issue synchronous WM_DESTROYCLIPBOARD
    // to the old test owner. Keep the two message-only windows pumping.
    let mut msg = MSG::default();
    // SAFETY: Messages from this test thread only. No injected input.
    unsafe {
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&msg);
        }
    }
}

fn next(
    rx: &mpsc::Receiver<String>,
    mut tick: impl FnMut() -> Result<(), Error>,
) -> Result<String, Error> {
    let timeout = Instant::now() + Duration::from_secs(120);
    loop {
        pump();
        tick()?;
        match rx.recv_timeout(Duration::from_millis(15)) {
            Ok(line) => return Ok(line),
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < timeout => continue,
            _ => return Err(Error::Unavailable),
        }
    }
}

fn run() -> Result<(), Error> {
    let args: Vec<_> = std::env::args().collect();
    valid(
        args.iter().any(|a| a == "--exact")
            && args.iter().any(|a| a == "--test-threads=1")
            && args.iter().filter(|a| !a.starts_with('-')).count() == 2
            && args
                .iter()
                .any(|a| a == "clipboard::windows::live::guardian::authorized_live")
            && std::env::var("LEXIFT_CLIPBOARD_GUARD").as_deref() == Ok("single-live-session"),
    )?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        loop {
            let mut line = String::new();
            if !matches!(input.by_ref().take(161).read_line(&mut line), Ok(1..=160))
                || !line.is_ascii()
            {
                break;
            }
            if tx.send(line.trim().to_owned()).is_err() {
                break;
            }
        }
    });
    valid(next(&rx, || Ok(()))? == "begin")?;
    let mut guard = match Guardian::begin() {
        Ok(guard) => guard,
        Err(error) => {
            report("blocked", &format!("{error:?}"), 0)?;
            return Err(error);
        }
    };
    report("backed-up", "formats", guard.witness.count())?;
    let result = (|| {
        guard.self_test()?;
        report("ready", "verified", guard.stamp() as usize)?;
        loop {
            let request = next(&rx, || guard.accept_handoff())?;
            if request == "finish" {
                valid(guard.armed == 0 && guard.receipt.is_none())?;
                break;
            }
            guard.step(&request)?;
            report("ok", "verified", guard.stamp() as usize)?;
        }
        Ok::<(), Error>(())
    })();
    let final_result = guard.finish();
    if let Err(error) = final_result {
        let status = if guard.mutated && !guard.dirty {
            "verification-failed"
        } else if error == Error::Changed {
            "preserved-newer"
        } else {
            "restore-failed"
        };
        report("failed", status, 0)?;
        return Err(error);
    }
    if let Err(error) = result {
        report("scenario", &format!("{error:?}"), 0)?;
    }
    let status = if guard.mutated {
        "restored"
    } else {
        "untouched"
    };
    report("final", status, guard.witness.count())?;
    result
}

#[test]
#[ignore = "requires explicit single-session authorization and an exclusive desktop"]
fn authorized_live() -> Result<(), Error> {
    run()
}
