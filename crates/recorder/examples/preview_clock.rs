//! Independent presentation clock for the generated recording preview.
//! No monitor capture, arbitrary image output, audio endpoint or input API.
#[cfg(all(windows, feature = "native-tests"))]
#[path = "../src/windows/activation.rs"]
mod activation;
#[cfg(all(windows, feature = "native-tests"))]
#[path = "../src/windows/arrival.rs"]
mod arrival;
#[cfg(all(windows, feature = "native-tests"))]
#[path = "preview_clock/fixture.rs"]
mod fixture;
#[cfg(all(windows, feature = "native-tests"))]
#[path = "preview_clock/observe.rs"]
mod observe;
#[cfg(all(windows, feature = "native-tests"))]
#[path = "../src/windows/runtime.rs"]
mod runtime;

fn main() -> std::process::ExitCode {
    #[cfg(all(windows, feature = "native-tests"))]
    {
        std::panic::set_hook(Box::new(|_| eprintln!("failed panic")));
        match observe::run(|_| {}, || false) {
            Ok(()) => return std::process::ExitCode::SUCCESS,
            Err(error) => eprintln!("failed {:08X}", error.code().0),
        }
    }
    std::process::ExitCode::FAILURE
}
