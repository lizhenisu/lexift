//! A test-only view of the exact application WGC readback, before any
//! interprocess transfer, NV12 conversion or Media Foundation compression.
#[cfg(all(windows, feature = "native-tests"))]
#[path = "wgc_probe/root.rs"]
mod runner;
fn main() -> std::process::ExitCode {
    #[cfg(all(windows, feature = "native-tests"))]
    {
        std::panic::set_hook(Box::new(|_| eprintln!("failed panic")));
        match runner::run() {
            Ok(()) => return std::process::ExitCode::SUCCESS,
            Err(error) => eprintln!("failed {:08X}", error.code().0),
        }
    }
    std::process::ExitCode::FAILURE
}
