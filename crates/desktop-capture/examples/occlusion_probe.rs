//! Win32 occlusion checks. Pixels always come from two registered, opaque,
//! process-owned clients. No desktop DC, user window or clipboard is read.
#[cfg(all(windows, feature = "native-tests"))]
#[path = "occlusion_probe/run.rs"]
mod run;

// The linker input is external to this crate. Track it so a change to
// the required Common Controls version forces relinking the fixture.
const _: &str = include_str!("../../../scripts/capture-style/occlusion.manifest");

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
