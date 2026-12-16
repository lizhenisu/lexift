//! Native-only test. All capture targets are created in a dedicated copy of
//! this binary. There is no option for an external HWND, source PID or file.
#[cfg(all(windows, feature = "native-tests"))]
#[path = "probe/windows.rs"]
mod windows_probe;

fn main() {
    if let Some(code) = lexift_live_pin::run_worker() {
        std::process::exit(code);
    }
    #[cfg(all(windows, feature = "native-tests"))]
    if let Err(where_) = windows_probe::run() {
        eprintln!("probe failed: {where_}");
        std::process::exit(1);
    }
    #[cfg(not(all(windows, feature = "native-tests")))]
    std::process::exit(2);
}
