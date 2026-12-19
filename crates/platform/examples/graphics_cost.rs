//! D3D11 startup control for Windows acceptance. No windows, desktop reads,
//! rendering, user data, loaded driver names or device identifiers.

#[cfg(all(windows, feature = "native-tests"))]
mod probe {
    use std::{
        io::{self, BufRead},
        time::Instant,
    };
    use windows::{
        Win32::{
            Foundation::HMODULE,
            Graphics::{
                Direct3D::{
                    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0,
                    D3D_FEATURE_LEVEL_11_1,
                },
                Direct3D11::{
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
                    ID3D11Device, ID3D11DeviceContext,
                },
                Dxgi::{
                    CreateDXGIFactory2, DXGI_ADAPTER_FLAG_SOFTWARE,
                    DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, DXGI_GPU_PREFERENCE_MINIMUM_POWER,
                    IDXGIAdapter1, IDXGIFactory6,
                },
            },
        },
        core::Interface,
    };

    struct Stage {
        factory: IDXGIFactory6,
        adapter: IDXGIAdapter1,
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        factory_us: u128,
        adapter_us: u128,
        device_us: u128,
        index: u32,
    }

    #[derive(Clone, Copy)]
    enum Preference {
        Default,
        LowPower,
        HighPerformance,
        Warp,
    }

    fn prepare(preference: Preference) -> Result<Stage, ()> {
        let start = Instant::now();
        // SAFETY: use the process's default factory and owned COM references.
        let factory: IDXGIFactory6 =
            unsafe { CreateDXGIFactory2(Default::default()) }.map_err(|_| ())?;
        let factory_us = start.elapsed().as_micros();
        for index in 0..32 {
            // SAFETY: index is bounded and all returned references stay live
            // until the corresponding scenario explicitly releases them.
            let adapter: IDXGIAdapter1 = unsafe {
                match preference {
                    Preference::Default => factory.EnumAdapters(index).and_then(|a| a.cast()),
                    Preference::LowPower => {
                        factory.EnumAdapterByGpuPreference(index, DXGI_GPU_PREFERENCE_MINIMUM_POWER)
                    }
                    Preference::HighPerformance => factory
                        .EnumAdapterByGpuPreference(index, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE),
                    Preference::Warp if index == 0 => factory.EnumWarpAdapter(),
                    Preference::Warp => return Err(()),
                }
            }
            .map_err(|_| ())?;
            let _ = unsafe { adapter.GetDesc1() }.map_err(|_| ())?;
            let adapter_us = start.elapsed().as_micros() - factory_us;
            let (mut device, mut context) = (None, None);
            let mut level = Default::default();
            // SAFETY: adapter, feature level array and typed output slots are live.
            let created = unsafe {
                D3D11CreateDevice(
                    &adapter,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&[
                        D3D_FEATURE_LEVEL_11_1,
                        D3D_FEATURE_LEVEL_11_0,
                        D3D_FEATURE_LEVEL_10_1,
                    ]),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    Some(&mut level),
                    Some(&mut context),
                )
            };
            if created.is_ok() {
                let device_us = start.elapsed().as_micros() - factory_us - adapter_us;
                return Ok(Stage {
                    factory,
                    adapter,
                    device: device.ok_or(())?,
                    context: context.ok_or(())?,
                    factory_us,
                    adapter_us,
                    device_us,
                    index,
                });
            }
        }
        Err(())
    }

    pub fn run() -> Result<(), ()> {
        if std::env::args().nth(1).as_deref() != Some("--probe") {
            return Err(());
        }
        println!("{{\"ready\":true}}");
        let mut held = (None, None, None);
        for command in io::stdin().lock().lines() {
            let command = command.map_err(|_| ())?;
            match command.as_str() {
                "quit" => return Ok(()),
                "drop" => {
                    held = (None, None, None);
                    println!("{{\"ok\":true}}");
                }
                "system" | "low-power" | "performance" | "warp" => {
                    held = (None, None, None);
                    let preference = match command.as_str() {
                        "system" => Preference::Default,
                        "low-power" => Preference::LowPower,
                        "performance" => Preference::HighPerformance,
                        _ => Preference::Warp,
                    };
                    let Ok(stage) = prepare(preference) else {
                        println!("{{\"ok\":true,\"available\":false}}");
                        continue;
                    };
                    // SAFETY: Owned factory and adapter live until the
                    // comparison finishes. Never return a name or device ID.
                    let (matching, software) = unsafe {
                        let original = stage
                            .factory
                            .EnumAdapters1(0)
                            .and_then(|a| a.GetDesc1())
                            .map_err(|_| ())?;
                        let selected = stage.adapter.GetDesc1().map_err(|_| ())?;
                        (
                            original.AdapterLuid == selected.AdapterLuid,
                            selected.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
                        )
                    };
                    let total = stage.factory_us + stage.adapter_us + stage.device_us;
                    let device = stage.device_us;
                    let index = stage.index;
                    let releasing = Instant::now();
                    drop(stage);
                    println!(
                        concat!(
                            "{{\"ok\":true,\"available\":true,\"matches_default\":{},",
                            "\"software\":{},\"index\":{},\"total_us\":{},\"device_us\":{},\"release_us\":{}}}"
                        ),
                        matching,
                        software,
                        index,
                        total,
                        device,
                        releasing.elapsed().as_micros()
                    );
                }
                "none" | "factory" | "adapter" | "device" | "trim" => {
                    let Stage {
                        factory,
                        adapter,
                        device,
                        context,
                        factory_us,
                        adapter_us,
                        device_us,
                        index,
                    } = prepare(Preference::Default)?;
                    let start = Instant::now();
                    if command == "trim" {
                        let dxgi: windows::Win32::Graphics::Dxgi::IDXGIDevice3 =
                            device.cast().map_err(|_| ())?;
                        // SAFETY: a single thread owns the context and the
                        // associated device, with no outstanding draw work.
                        unsafe {
                            context.ClearState();
                            context.Flush();
                            dxgi.Trim();
                        }
                    }
                    drop(context);
                    // Replace only after an independent creation attempt so
                    // every sample uses the same API and feature flags.
                    let old = std::mem::replace(
                        &mut held,
                        (
                            (command == "factory").then_some(factory),
                            (command == "adapter").then_some(adapter),
                            matches!(command.as_str(), "device" | "trim").then_some(device),
                        ),
                    );
                    drop(old);
                    let release_us = start.elapsed().as_micros();
                    println!(
                        concat!(
                            "{{\"ok\":true,\"factory_us\":{},\"adapter_us\":{},",
                            "\"device_us\":{},\"release_us\":{},\"index\":{}}}"
                        ),
                        factory_us, adapter_us, device_us, release_us, index
                    );
                }
                _ => return Err(()),
            }
            std::hint::black_box(&held);
        }
        Err(())
    }
}

fn main() -> std::process::ExitCode {
    #[cfg(all(windows, feature = "native-tests"))]
    if probe::run().is_ok() {
        return std::process::ExitCode::SUCCESS;
    }
    std::process::ExitCode::FAILURE
}
