//! Remove one real reply, then follow the ordinary cancellation, rejection
//! and retry routes. Never accept Progress before the first successful Start.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    IdleCancel,
    IdleTimeout,
    StartCancel,
    StartTimeout,
    Shutdown,
    FenceCancel,
    FenceShutdown,
    FenceTimeout,
}

fn exact(rx: &Receiver<Notice>) -> Result<Notice> {
    rx.recv_timeout(Duration::from_secs(7))
        .map_err(|_| Error::Stale)
}

fn disconnected(rx: &Receiver<Notice>) -> Result<()> {
    if !matches!(
        rx.recv_timeout(Duration::from_millis(100)),
        Err(RecvTimeoutError::Disconnected)
    ) {
        return Err(Error::Stale);
    }
    Ok(())
}

impl Camera {
    pub(crate) fn readiness(&mut self) -> Result<()> {
        for index in 0..2 {
            for case in [
                Case::IdleCancel,
                Case::IdleTimeout,
                Case::StartCancel,
                Case::StartTimeout,
                Case::Shutdown,
            ] {
                self.readiness_case(index, case)?;
            }
        }
        Ok(())
    }

    pub(crate) fn presentation(&mut self) -> Result<()> {
        for index in 0..2 {
            for case in [Case::FenceCancel, Case::FenceShutdown, Case::FenceTimeout] {
                self.readiness_case(index, case)?;
            }
        }
        Ok(())
    }

    fn stop_waiting(
        &mut self,
        id: &mut Identity,
        rx: &Receiver<Notice>,
        shutdown: bool,
    ) -> Result<()> {
        if shutdown {
            let (tx, done) = sync_channel(1);
            self.host.shutdown(Box::new(move || {
                let _ = tx.try_send(());
            }))?;
            done.recv_timeout(Duration::from_secs(2))
                .map_err(|_| Error::Stale)?;
        } else {
            self.host.control(next(id), Control::Cancel)?;
        }
        if !matches!(exact(rx)?, Notice::Retired(i) if i == *id) {
            return Err(Error::Stale);
        }
        disconnected(rx)?;
        if shutdown {
            self.host = Recorder::new(self.out.join("scratch"))?;
        }
        Ok(())
    }

    fn readiness_case(&mut self, index: usize, case: Case) -> Result<()> {
        let request = self.request(index, fault_video(), false)?;
        let mut id = request.identity;
        let tag = format!("{}-{case:?}", [96, 120][index]);
        let (tx, rx) = sync_channel(16);
        let began = Instant::now();
        let mut ticket = self.host.prepare_wait_for_test(
            request,
            Arc::new(move |n| {
                let _ = tx.try_send(n);
            }),
        )?;
        if !matches!(exact(&rx)?, Notice::Prepared(i) if i == id) {
            return Err(Error::Stale);
        }
        ticket.held()?;
        self.empty_scratch()?;
        let started = !matches!(case, Case::IdleCancel | Case::IdleTimeout);
        let checking = matches!(
            case,
            Case::FenceCancel | Case::FenceShutdown | Case::FenceTimeout
        );
        let mut stale = None;
        if checking {
            let pending = self.host.start_pending_presentation(next(&mut id))?;
            ticket.pending_presentation()?;
            if case == Case::FenceTimeout {
                pending.presented()?;
                ticket.presented()?;
            } else {
                stale = Some(pending);
            }
        } else if started {
            self.host.control(next(&mut id), Control::Start)?;
            ticket.waiting()?;
        } else {
            let video = Video::default();
            self.host
                .control(next(&mut id), Control::ConfigureVideo(video))?;
            if !matches!(exact(&rx)?, Notice::VideoConfigured {identity, result: Ok(v)} if identity == id && v == video)
            {
                return Err(Error::Stale);
            }
        }
        let state = match case {
            Case::FenceCancel | Case::FenceShutdown => "pending",
            Case::FenceTimeout => "presented",
            _ if started => "bound",
            _ => "unbound",
        };
        println!("withheld {tag} {} {state}", id.operation);

        let expired = matches!(
            case,
            Case::IdleTimeout | Case::StartTimeout | Case::FenceTimeout
        );
        let waited = if expired {
            match (case, exact(&rx)?) {
                (
                    Case::IdleTimeout,
                    Notice::Failed {
                        identity,
                        error: Error::SourceLost,
                    },
                )
                | (
                    Case::StartTimeout | Case::FenceTimeout,
                    Notice::StartRejected {
                        identity,
                        error: Error::SourceLost,
                    },
                ) if identity == id => {}
                _ => return Err(Error::Stale),
            }
            let waited = began.elapsed();
            if !(Duration::from_secs(5)..Duration::from_secs(7)).contains(&waited) {
                return Err(Error::new("device deadline"));
            }
            waited
        } else {
            let cancel = Instant::now();
            self.stop_waiting(
                &mut id,
                &rx,
                matches!(case, Case::Shutdown | Case::FenceShutdown),
            )?;
            let waited = cancel.elapsed();
            if waited >= Duration::from_secs(2) {
                return Err(Error::new("device cancellation"));
            }
            waited
        };
        ticket.retired(expired)?;
        self.empty_scratch()?;
        let cause = if expired { "expired" } else { "cancelled" };
        println!("exited {tag} {cause} {}", waited.as_micros());

        // StartRejected permits retry on the same operation. All other
        // terminal paths must open another operation. No stale Start works.
        if self.host.control(id, Control::Start) != Err(Error::Stale) {
            return Err(Error::Stale);
        }
        let (mut id, rx) = if checking {
            let (mut current, notices) = if case == Case::FenceTimeout {
                self.command(index, 1)?;
                (id, rx)
            } else {
                self.prepare(index, fault_video(), false)?
            };
            let fresh = self.host.start_pending_presentation(next(&mut current))?;
            if let Some(previous) = stale
                && previous.presented() != Err(Error::Stale)
            {
                return Err(Error::Stale);
            }
            // The retry has a real, unrestricted READY reply. A stale
            // acknowledgement cannot substitute for this request's paint.
            if !matches!(
                notices.recv_timeout(Duration::from_millis(300)),
                Err(RecvTimeoutError::Timeout)
            ) {
                return Err(Error::Stale);
            }
            fresh.presented()?;
            if !matches!(exact(&notices)?, Notice::Started(i) if i == current) {
                return Err(Error::Stale);
            }
            (current, notices)
        } else if case == Case::StartTimeout {
            self.command(index, 1)?;
            self.host.control(next(&mut id), Control::Start)?;
            if !matches!(exact(&rx)?, Notice::Started(i) if i == id) {
                return Err(Error::Stale);
            }
            (id, rx)
        } else {
            if case == Case::IdleTimeout {
                self.stop_waiting(&mut id, &rx, false)?;
            }
            self.awake(index, AudioMode::Silent)?
        };
        wait_for(&rx, Duration::from_millis(1350))?;
        self.command(index, 3)?;
        self.finish(&mut id, &rx, None, &format!("retry-{tag}"))?;
        self.dispose(id, rx)?;
        self.command(index, 0)?;
        println!("recovered {tag} {}", id.operation);
        Ok(())
    }
}
