//! Default locations for explicit file exports. Do not create folders or
//! resolve shortcuts. Call from a worker because validation touches disk.
use std::path::PathBuf;

#[cfg(any(test, all(windows, not(feature = "native-tests"))))]
fn first_available<T>(
    folders: [T; 2],
    resolve: impl FnMut(T) -> Option<PathBuf>,
    mut usable: impl FnMut(&std::path::Path) -> bool,
) -> Option<PathBuf> {
    folders.into_iter().filter_map(resolve).find(|p| usable(p))
}

/// Resolve the user's current Pictures folder, then Desktop. Shell lookup
/// itself does not check existence, so a redirected network location can
/// be declined before an I/O operation. The publisher revalidates on save.
#[cfg(all(windows, not(feature = "native-tests")))]
pub fn default_image_directory() -> Option<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr::null_mut};
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{
            FOLDERID_Desktop, FOLDERID_Pictures, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
        },
    };
    first_available(
        [&FOLDERID_Pictures, &FOLDERID_Desktop],
        |folder| {
            let mut raw = null_mut();
            // SAFETY: The current user's token is requested by a null handle.
            // The shell owns the allocation until it returns a terminated
            // wide string. Copy the result before freeing it on either status.
            unsafe {
                let status =
                    SHGetKnownFolderPath(folder, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut raw);
                let path = (status >= 0 && !raw.is_null()).then(|| {
                    let mut len = 0;
                    while *raw.add(len) != 0 {
                        len += 1;
                    }
                    PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(raw, len)))
                });
                CoTaskMemFree(raw.cast());
                path
            }
        },
        crate::clipboard::local_output_directory,
    )
}

/// Proof builds accept only their explicitly supplied synthetic profile.
#[cfg(any(not(windows), feature = "native-tests"))]
pub fn default_image_directory() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn fallback_is_lazy_and_unavailable_directories_never_become_defaults() {
        let pictures = PathBuf::from("pictures");
        let desktop = PathBuf::from("desktop");
        let mut seen = vec![];
        let result = first_available(
            [&pictures, &desktop],
            |p| {
                seen.push(p.clone());
                Some(p.clone())
            },
            |_| true,
        );
        assert_eq!(result.as_ref(), Some(&pictures));
        assert_eq!(seen.as_slice(), std::slice::from_ref(&pictures));
        for absent in [true, false] {
            let result = first_available(
                [&pictures, &desktop],
                |p| (!absent || *p == desktop).then(|| p.clone()),
                |p| p == Path::new("desktop"),
            );
            assert_eq!(result.as_ref(), Some(&desktop));
        }
        assert_eq!(first_available([pictures, desktop], Some, |_| false), None);
    }

    #[cfg(feature = "native-tests")]
    #[test]
    fn proof_never_discovers_a_real_location() {
        assert_eq!(default_image_directory(), None);
    }
}
