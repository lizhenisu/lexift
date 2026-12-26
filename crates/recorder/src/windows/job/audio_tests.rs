//! In-memory state transitions, no window, hardware, capture or encoder.
use super::*;
use crate::windows::audio_source::Source;
use lexift_capture::Rect;
use std::sync::mpsc::sync_channel;

fn job(phase: Phase, running: bool, packet: bool) -> (Job, Receiver<Notice>) {
    let (tx, rx) = sync_channel(4);
    let request = Prepare {
        identity: Identity {
            session: 1,
            operation: 2,
            request: 3,
        },
        bounds: Rect::new(0, 0, 640, 360),
        monitor_bounds: Rect::new(0, 0, 640, 360),
        video: Default::default(),
        excluded_windows: vec![],
    };
    let mut job = Job::prepare(
        request,
        Arc::new(move |n| tx.try_send(n).unwrap()),
        PathBuf::new(),
    );
    job.phase = phase;
    job.audio.mode = AudioMode::Microphone;
    job.audio.microphone = Some(Source::inert_microphone(running, packet));
    (job, rx)
}

#[test]
fn start_and_resume_require_a_running_device_and_fresh_pcm_by_the_deadline() {
    for phase in [Phase::Starting, Phase::Resuming] {
        for (running, kind) in [
            (false, AudioFault::InitializationFailed),
            (true, AudioFault::NoSamples),
        ] {
            let (mut task, rx) = job(phase, running, false);
            let deadline = task.start_deadline;
            assert_eq!(
                task.audio_started(deadline - Duration::from_nanos(1)),
                Ok(false)
            );
            let cause = AudioFailure {
                source: AudioMode::Microphone,
                kind,
            };
            assert_eq!(
                task.audio_started(deadline),
                Err(Error::AudioCapture(cause))
            );
            assert_eq!(task.audio_interrupted(cause), None);
            if phase == Phase::Starting {
                assert!(
                    matches!(rx.try_recv(), Ok(Notice::StartRejected { error: Error::AudioCapture(e), .. }) if e == cause)
                );
                assert!(task.phase == Phase::Ready);
            } else {
                assert!(
                    matches!(rx.try_recv(), Ok(Notice::Interrupted { reason: Interruption::Audio(e), .. }) if e == cause)
                );
                assert!(task.phase == Phase::Paused);
            }
            assert_eq!(task.audio.devices(), Default::default());
            assert!(rx.try_recv().is_err());
        }
    }
}

#[test]
fn start_rejection_does_not_reuse_a_previous_microphone_sample() {
    let (mut task, _rx) = job(Phase::Starting, true, true);
    task.audio.collect().unwrap();
    assert_eq!(task.audio_started(task.start_deadline), Ok(true));
    task.audio_interrupted(AudioFailure {
        source: AudioMode::Microphone,
        kind: AudioFault::Timing,
    });
    task.phase = Phase::Starting;
    task.audio.microphone = Some(Source::inert_microphone(true, false));
    assert_eq!(
        task.audio_started(task.start_deadline),
        Err(failure(AudioMode::Microphone, AudioFault::NoSamples))
    );
}

#[test]
fn tail_failures_preserve_the_accepted_slot_and_seal_only_on_finish() {
    let fault = AudioFailure {
        source: AudioMode::Microphone,
        kind: AudioFault::DeviceDisconnected,
    };
    let reason = Interruption::Audio(fault);
    for phase in [
        Phase::Recording,
        Phase::Pausing,
        Phase::Paused,
        Phase::Resuming,
        Phase::Finishing,
    ] {
        let (mut task, rx) = job(phase, false, false);
        task.frames = 36;
        task.audio.written = 28_000;
        task.pending = vec![7; 12];
        let seal = task.audio_interrupted(fault);
        assert_eq!(seal, (phase == Phase::Finishing).then_some(reason));
        assert_eq!(task.interrupted, Some(reason));
        if phase != Phase::Finishing {
            assert!(
                matches!(rx.try_recv(), Ok(Notice::Interrupted { identity, reason: r }) if identity == task.request.identity && r == reason)
            );
            let next = Identity {
                request: 4,
                ..task.request.identity
            };
            task.control(next, Control::Finish, 0, None, &Mutex::new(Gate::default()))
                .unwrap();
            assert_eq!(task.request.identity, next);
        }
        assert!(task.phase == Phase::Finishing);
        assert_eq!(task.pending, [7; 12]);
        assert_eq!((task.frames, task.audio.written), (36, 28_000));
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn stalled_stop_times_out_for_pause_and_finish_and_is_not_carried_into_retry() {
    for phase in [Phase::Pausing, Phase::Finishing] {
        let (mut task, rx) = job(phase, true, false);
        let start = Instant::now();
        let deadline = start + AUDIO_RESPONSE_LIMIT;
        assert_eq!(task.audio_stopped(start), Ok(false));
        assert_eq!(
            task.audio_stopped(deadline - Duration::from_nanos(1)),
            Ok(false)
        );
        let cause = AudioFailure {
            source: AudioMode::Microphone,
            kind: AudioFault::Unresponsive,
        };
        assert_eq!(
            task.audio_stopped(deadline),
            Err(Error::AudioCapture(cause))
        );
        let reason = Interruption::Audio(cause);
        assert_eq!(
            task.audio_interrupted(cause),
            (phase == Phase::Finishing).then_some(reason)
        );
        if phase == Phase::Pausing {
            assert!(
                matches!(rx.try_recv(), Ok(Notice::Interrupted { reason: seen, .. }) if seen == reason)
            );
        }
        assert!(rx.try_recv().is_err());
        assert!(task.stop_wait.is_none());
        assert_eq!(task.audio_stopped(deadline), Ok(true));
        assert_eq!(task.audio.devices(), Default::default());
    }
}

#[test]
fn a_successful_pause_does_not_start_the_next_stop_budget_early() {
    let (mut task, _) = job(Phase::Pausing, true, false);
    let start = Instant::now();
    assert_eq!(task.audio_stopped(start), Ok(false));
    task.audio.microphone = Some(Source::inert_microphone(false, false));
    assert_eq!(
        task.audio_stopped(start + Duration::from_millis(50)),
        Ok(true)
    );
    task.audio.microphone = Some(Source::inert_microphone(true, false));
    assert_eq!(
        task.audio_stopped(start + 3 * AUDIO_RESPONSE_LIMIT),
        Ok(false)
    );
}
