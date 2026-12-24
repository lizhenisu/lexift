//! Only used by the isolated heap-stats host. Record byte totals, never
//! memory contents, addresses, process identifiers, or allocator pointers.
use std::mem::size_of;
use windows_sys::Win32::System::Memory::{
    GetProcessHeap, HEAP_SUMMARY, HeapSummary, MEM_COMMIT, MEM_IMAGE, MEM_MAPPED, MEM_PRIVATE,
    MEMORY_BASIC_INFORMATION, VirtualQuery,
};

/// The process default heap has process lifetime. Never enumerate and keep
/// handles to third-party heaps that their owners can concurrently destroy.
pub fn diagnostic_memory() -> (Option<[usize; 3]>, Option<[usize; 3]>) {
    let mut heap = HEAP_SUMMARY {
        cb: size_of::<HEAP_SUMMARY>() as u32,
        ..Default::default()
    };
    // SAFETY: The process owns its default heap. The summary is caller-owned
    // with the exact Win32 ABI size and the flags are reserved.
    let summary = unsafe {
        let handle = GetProcessHeap();
        !handle.is_null() && HeapSummary(handle, 0, &mut heap) != 0
    };
    let values = (summary && heap.cbAllocated > 0 && heap.cbCommitted >= heap.cbAllocated)
        .then_some([heap.cbAllocated, heap.cbCommitted, heap.cbReserved]);
    (values, committed())
}

fn committed() -> Option<[usize; 3]> {
    let mut bytes = [0usize; 3];
    let mut cursor = 0usize;
    // Limit diagnostic overhead and reject truncated or inconsistent walks.
    for _ in 0..65_536 {
        let mut page = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: VirtualQuery operates on the calling process only. It
        // accepts an address to classify and an output buffer of this size.
        let n = unsafe {
            VirtualQuery(
                cursor as *const _,
                &mut page,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if n == 0 {
            // SAFETY: The error slot belongs to this thread.
            let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
            return (code == windows_sys::Win32::Foundation::ERROR_INVALID_PARAMETER && cursor > 0)
                .then_some(bytes);
        }
        if n != size_of::<MEMORY_BASIC_INFORMATION>()
            || page.RegionSize == 0
            || page.BaseAddress as usize != cursor
        {
            return None;
        }
        if page.State == MEM_COMMIT {
            let slot = match page.Type {
                MEM_PRIVATE => 0,
                MEM_MAPPED => 1,
                MEM_IMAGE => 2,
                _ => return None,
            };
            bytes[slot] = bytes[slot].checked_add(page.RegionSize)?;
        }
        cursor = cursor.checked_add(page.RegionSize)?;
    }
    None
}

/// Ask only the isolated probe's default heap to release unused resources.
/// The OS decides how much can be decommitted. Do not touch other heaps.
pub fn optimize_diagnostic_heap() -> std::io::Result<()> {
    use windows_sys::Win32::System::{
        Memory::{HeapOptimizeResources, HeapSetInformation},
        SystemServices::{
            HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
        },
    };
    let options = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
        Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
        Flags: 0,
    };
    // SAFETY: A non-null default heap belongs to this process for its
    // lifetime. The stack record has the matching SDK version, flags and size.
    unsafe {
        let heap = GetProcessHeap();
        if heap.is_null()
            || HeapSetInformation(
                heap,
                HeapOptimizeResources,
                (&raw const options).cast(),
                size_of::<HEAP_OPTIMIZE_RESOURCES_INFORMATION>(),
            ) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn heap_and_region_samples_are_bounded_totals() {
        let (heap, committed) = super::diagnostic_memory();
        if let Some([allocated, used, _]) = heap {
            assert!(allocated > 0 && allocated <= used);
        }
        let [private, _, image] = committed.expect("complete self address space");
        assert!(private > 0 && image > 0);
    }
}
