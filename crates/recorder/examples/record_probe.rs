//! Native WGC recording of dedicated synthetic backing windows only.
#[cfg(all(windows, feature = "native-tests"))]
#[path = "record_probe/runner.rs"]
mod runner;
fn main() -> std::process::ExitCode {
    #[cfg(all(windows, feature = "native-tests"))]
    {
        std::panic::set_hook(Box::new(|_| eprintln!("failed panic")));
        if std::env::args().nth(1).as_deref() == Some("--recording-source-worker") {
            return if lexift_recorder::serve_worker().is_ok() {
                std::process::ExitCode::SUCCESS
            } else {
                std::process::ExitCode::FAILURE
            };
        }
        match runner::run() {
            Ok(()) => return std::process::ExitCode::SUCCESS,
            Err(e) => eprintln!("failed {e}"),
        }
    }
    std::process::ExitCode::FAILURE
}
