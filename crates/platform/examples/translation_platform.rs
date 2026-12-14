//! Native acceptance entry point. Only the explicit driver can launch tests.
#[cfg(all(windows, feature = "native-tests"))]
#[path = "translation_platform/probe.rs"]
mod probe;

fn main() -> std::process::ExitCode {
    #[cfg(all(windows, feature = "native-tests"))]
    {
        if std::env::args().nth(1).as_deref() == Some("--selection-worker") {
            return match lexift_platform::selection::serve_worker() {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(_) => std::process::ExitCode::FAILURE,
            };
        }
        // Diagnostics contain only fixed stage identifiers.
        std::panic::set_hook(Box::new(|_| eprintln!("failed panic")));
        match probe::run() {
            Ok(()) => return std::process::ExitCode::SUCCESS,
            Err(e) => eprintln!("failed {e}"),
        }
    }
    std::process::ExitCode::FAILURE
}
