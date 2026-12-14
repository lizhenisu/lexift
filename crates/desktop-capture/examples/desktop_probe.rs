//! Controlled windows, synthetic mouse wheel and a private UIA worker.
#[cfg(all(windows, feature = "native-tests"))]
#[path = "desktop_probe/runner.rs"]
mod runner;

fn main() -> std::process::ExitCode {
    #[cfg(all(windows, feature = "native-tests"))]
    {
        std::panic::set_hook(Box::new(|_| eprintln!("failed panic")));
        if std::env::args().nth(1).as_deref() == Some("--capture-elements-worker") {
            return match lexift_desktop_capture::serve_worker() {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(_) => std::process::ExitCode::FAILURE,
            };
        }
        match runner::run() {
            Ok(()) => return std::process::ExitCode::SUCCESS,
            Err(stage) => eprintln!("failed {stage}"),
        }
    }
    std::process::ExitCode::FAILURE
}
