//! One worker, one hardware device. No fallback and no persistent GPU identity.
use super::capture::AdapterExperiment;
use windows::{
    Win32::{
        Foundation::{E_FAIL, LUID},
        Graphics::{Dxgi::*, Gdi::HMONITOR},
    },
    core::{Error, Interface, Result},
};

const LIMIT: u8 = 32;
// Cargo features are additive. An all-features build is the output-owner
// experiment. The drivers request just one variant per build.
const MODE: u8 = if cfg!(feature = "adapter-output") {
    3
} else if cfg!(feature = "adapter-low-power") {
    2
} else {
    1
};

fn fail() -> Error {
    Error::from_hresult(E_FAIL)
}
fn hardware(desc: &DXGI_ADAPTER_DESC1) -> bool {
    desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 | DXGI_ADAPTER_FLAG_REMOTE.0) as u32 == 0
}
fn factory() -> Result<IDXGIFactory6> {
    // SAFETY: the worker owns each COM reference for this request only.
    unsafe { CreateDXGIFactory2(Default::default()) }
}
fn drives(adapter: &IDXGIAdapter1, monitor: HMONITOR) -> Result<bool> {
    for i in 0..u32::from(LIMIT) {
        // SAFETY: read topology only. No duplication, output or frame is acquired.
        let output = match unsafe { adapter.EnumOutputs(i) } {
            Ok(output) => output,
            Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => return Ok(false),
            Err(error) => return Err(error),
        };
        let desc = unsafe { output.GetDesc()? };
        if desc.AttachedToDesktop.as_bool() && desc.Monitor == monitor {
            return Ok(true);
        }
    }
    Err(fail())
}
fn preferred(f: &IDXGIFactory6, output: Option<HMONITOR>) -> Result<IDXGIAdapter1> {
    for index in 0..u32::from(LIMIT) {
        // SAFETY: bounded enumeration. A missing preferred hardware adapter
        // fails this arm. Never silently use the implicit device or WARP.
        let adapter: IDXGIAdapter1 = unsafe {
            if output.is_some() {
                f.EnumAdapters1(index)?
            } else {
                f.EnumAdapterByGpuPreference(index, DXGI_GPU_PREFERENCE_MINIMUM_POWER)?
            }
        };
        if !hardware(&unsafe { adapter.GetDesc1()? }) {
            continue;
        }
        if let Some(monitor) = output
            && !drives(&adapter, monitor)?
        {
            continue;
        }
        return Ok(adapter);
    }
    Err(fail())
}

#[derive(Default)]
pub(super) struct Selection {
    requested: Option<LUID>,
    #[cfg(feature = "prepare-profile")]
    proof: Option<[u8; 8]>,
}
impl AdapterExperiment for Selection {
    fn choose(&mut self, monitor: HMONITOR) -> Result<Option<IDXGIAdapter1>> {
        if MODE == 1 {
            // Do not warm DXGI before the normal implicit D3D call.
            return Ok(None);
        }
        let selected = preferred(&factory()?, (MODE == 3).then_some(monitor))?;
        self.requested = Some(unsafe { selected.GetDesc1()? }.AdapterLuid);
        Ok(Some(selected))
    }
    fn confirm(&mut self, monitor: HMONITOR, dxgi: &IDXGIDevice) -> Result<()> {
        // SAFETY: inspect the *created* D3D11 device while its owning
        // reference is live. Its LUID is compared in memory and never sent.
        let actual: IDXGIAdapter1 = unsafe { dxgi.GetAdapter()? }.cast()?;
        let desc = unsafe { actual.GetDesc1()? };
        if !hardware(&desc)
            || (MODE != 1 && self.requested != Some(desc.AdapterLuid))
            || (MODE == 3 && !drives(&actual, monitor)?)
        {
            return Err(fail());
        }
        #[cfg(feature = "prepare-profile")]
        {
            let f = factory()?;
            let minimum = unsafe { preferred(&f, None)?.GetDesc1()? }.AdapterLuid;
            for index in 0..LIMIT {
                let current = unsafe { f.EnumAdapters1(u32::from(index))?.GetDesc1()? };
                if current.AdapterLuid == desc.AdapterLuid {
                    let attached = drives(&actual, monitor)?;
                    let lowest = desc.AdapterLuid == minimum;
                    let header = [
                        b'L',
                        b'X',
                        b'G',
                        b'1',
                        MODE,
                        index,
                        lowest.into(),
                        attached.into(),
                    ];
                    if !valid(&header) || !unsafe { f.IsCurrent() }.as_bool() {
                        return Err(fail());
                    }
                    self.proof = Some(header);
                    break;
                }
            }
            if self.proof.is_none() {
                return Err(fail());
            }
        }
        Ok(())
    }
}

#[cfg(feature = "prepare-profile")]
impl Selection {
    pub(super) fn header(&self) -> std::io::Result<[u8; 8]> {
        self.proof.ok_or(std::io::ErrorKind::InvalidData.into())
    }
}

#[cfg(feature = "prepare-profile")]
pub(super) fn valid(header: &[u8]) -> bool {
    matches!(header, [b'L', b'X', b'G', b'1', mode, rank, low, output]
        if *mode == MODE && *rank < LIMIT && *low <= 1 && *output <= 1
        && (MODE != 2 || *low == 1) && (MODE != 3 || *output == 1))
}

#[cfg(all(feature = "prepare-profile", test))]
pub(super) const FIXTURE: [u8; 8] = [b'L', b'X', b'G', b'1', MODE, 0, 1, 1];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn software_and_remote_devices_never_qualify() {
        assert!(hardware(&DXGI_ADAPTER_DESC1::default()));
        for flag in [DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ADAPTER_FLAG_REMOTE] {
            assert!(!hardware(&DXGI_ADAPTER_DESC1 {
                Flags: flag.0 as u32,
                ..Default::default()
            }));
        }
    }
    #[cfg(feature = "prepare-profile")]
    #[test]
    fn proof_requires_this_binary_and_bounded_metadata() {
        assert!(valid(&FIXTURE));
        for index in 0..8 {
            let mut altered = FIXTURE;
            altered[index] = 255;
            assert!(!valid(&altered));
        }
    }
}
