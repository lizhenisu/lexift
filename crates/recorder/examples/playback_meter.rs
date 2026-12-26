//! User-authorized process playback measurement, outside the application.
//! No external video, process ID, input device or microphone is accepted.
//! The standard native-tests feature intentionally cannot open a speaker.

#[cfg(all(windows, not(feature = "native-tests")))]
#[path = "../src/windows/activation.rs"]
mod activation;
#[cfg(all(windows, not(feature = "native-tests")))]
#[path = "../src/windows/arrival.rs"]
mod arrival;
#[cfg(all(windows, not(feature = "native-tests")))]
#[path = "playback_meter/device.rs"]
mod device;
#[cfg(all(windows, not(feature = "native-tests")))]
#[path = "playback_meter/fixture.rs"]
mod fixture;
#[cfg(all(windows, not(feature = "native-tests")))]
#[path = "preview_clock/observe.rs"]
mod observe;
#[cfg(any(test, all(windows, not(feature = "native-tests"))))]
#[path = "playback_meter/pulses.rs"]
mod pulses;
#[cfg(all(windows, not(feature = "native-tests")))]
#[path = "playback_meter/reference.rs"]
mod reference;
#[cfg(all(windows, not(feature = "native-tests")))]
#[path = "playback_meter/runner.rs"]
mod runner;
#[cfg(all(windows, not(feature = "native-tests")))]
#[path = "../src/windows/runtime.rs"]
mod runtime;
#[cfg(any(test, all(windows, not(feature = "native-tests"))))]
#[path = "playback_meter/source.rs"]
mod source;

fn main() -> std::process::ExitCode {
    #[cfg(all(windows, not(feature = "native-tests")))]
    {
        std::panic::set_hook(Box::new(|_| eprintln!("failure panic")));
        match runner::run() {
            Ok(()) => return std::process::ExitCode::SUCCESS,
            Err(code) => eprintln!("failure {code}"),
        }
    }
    std::process::ExitCode::FAILURE
}
