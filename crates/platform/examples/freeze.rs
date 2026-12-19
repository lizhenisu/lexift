//! Full-screen synthetic color cards for explicit native acceptance only.
//! Never acquires a desktop DC or reads any pre-existing window.
#[cfg(all(windows, feature = "native-tests"))]
#[path = "freeze/fixture.rs"]
mod fixture;

fn main() -> std::process::ExitCode {
    #[cfg(all(windows, feature = "native-tests"))]
    {
        std::panic::set_hook(Box::new(|_| eprintln!("failed panic")));
        let result = match std::env::args().nth(1).as_deref() {
            Some("--opaque-test-windows") => fixture::run(),
            Some("--ocr-source") => fixture::source::serve(false),
            Some("--ocr-window-source") => fixture::source::serve(true),
            Some("--verify-ocr-source") => fixture::source::verify(),
            _ => Err("arguments"),
        };
        match result {
            Ok(()) => return std::process::ExitCode::SUCCESS,
            Err(stage) => eprintln!("failed {stage}"),
        }
    }
    std::process::ExitCode::FAILURE
}
