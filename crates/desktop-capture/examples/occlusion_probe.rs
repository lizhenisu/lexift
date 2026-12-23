//! Win32 occlusion checks. Pixels always come from two registered, opaque,
//! process-owned clients. No desktop DC, user window or clipboard is read.
#[cfg(all(windows, feature = "native-tests"))]
#[path = "occlusion_probe/run.rs"]
mod run;

fn main() -> std::process::ExitCode {
    #[cfg(all(windows, feature = "native-tests"))]
    {
        std::panic::set_hook(Box::new(|_| eprintln!("failed panic")));
        match run::run() {
            Ok(()) => return std::process::ExitCode::SUCCESS,
            Err(stage) => eprintln!("failed {stage}"),
        }
    }
    std::process::ExitCode::FAILURE
}
