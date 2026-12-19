//! A fresh STA and one shell dialog, tied to the measured parent epoch.
use super::{Approval, Format, Owner, Selection};
use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use windows::{
    Win32::{
        Foundation::*,
        System::Com::*,
        UI::Shell::{Common::COMDLG_FILTERSPEC, *},
    },
    core::*,
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
struct Advice<'a>(&'a IFileSaveDialog, u32);
impl Drop for Advice<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Unadvise(self.1);
        }
    }
}

const NOTE: u32 = 701;
fn path(item: &IShellItem) -> Result<PathBuf> {
    // SAFETY: GetDisplayName transfers this allocation. Preserve exact
    // Windows UTF-16, including names not representable as Rust strings.
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(OsString::from_wide(name.as_wide()));
        CoTaskMemFree(Some(name.0.cast()));
        Ok(path)
    }
}
fn format(dialog: &IFileDialog) -> Result<Format> {
    match unsafe { dialog.GetFileTypeIndex()? } {
        1 => Ok(Format::Mp4),
        2 => Ok(Format::Gif),
        _ => Err(Error::from_hresult(E_INVALIDARG)),
    }
}

fn entered_name(dialog: &IFileDialog) -> Result<PathBuf> {
    // SAFETY: GetFileName returns a fresh, NUL-terminated COM allocation.
    unsafe {
        let name = dialog.GetFileName()?;
        let text = name.as_wide();
        let text = text
            .strip_prefix(&[u16::from(b'"')])
            .and_then(|s| s.strip_suffix(&[u16::from(b'"')]))
            .unwrap_or(text);
        let path = PathBuf::from(OsString::from_wide(text));
        CoTaskMemFree(Some(name.0.cast()));
        Ok(path)
    }
}

fn matches_extension(selected: Format, entered: &Path, chosen: &Path) -> bool {
    // The Shell can append the default suffix to a mismatched one before
    // returning the item. Check the user's edit as well as the resolved path.
    let matches = |s: &std::ffi::OsStr| {
        s.to_str()
            .is_some_and(|ext| selected.accepts_extension(ext))
    };
    chosen.extension().is_some_and(matches) && entered.extension().is_none_or(matches)
}

type PendingReplacement = Arc<Mutex<Option<(PathBuf, Approval)>>>;

#[implement(IFileDialogEvents)]
struct Events {
    chinese: bool,
    gif: bool,
    scope: Option<PathBuf>,
    overwrite: PendingReplacement,
}
impl Events_Impl {
    fn accepts(&self, dialog: &IFileDialog, chosen: &Path) -> Result<bool> {
        let selected = format(dialog)?;
        let note = if !self.gif && selected == Format::Gif {
            if self.chinese {
                w!("GIF 时长不能超过 60 秒，请缩短片段或选择 MP4。")
            } else {
                w!("Trim the clip to 60 seconds or less, or choose MP4.")
            }
        } else if self
            .scope
            .as_deref()
            .is_some_and(|dir| chosen.parent() != Some(dir))
        {
            if self.chinese {
                w!("请选择本次测试目录。")
            } else {
                w!("Choose the current test directory.")
            }
        } else if !matches_extension(selected, &entered_name(dialog)?, chosen) {
            if self.chinese {
                w!("文件扩展名与格式不一致。")
            } else {
                w!("Use the selected file format’s extension.")
            }
        } else {
            return Ok(true);
        };
        unsafe {
            let controls: IFileDialogCustomize = dialog.cast()?;
            controls.SetControlLabel(NOTE, note)?;
            controls.SetControlState(NOTE, CDCS_ENABLEDVISIBLE)?;
        }
        Ok(false)
    }
}
impl IFileDialogEvents_Impl for Events_Impl {
    fn OnFileOk(&self, d: Ref<IFileDialog>) -> Result<()> {
        let d = d.ok()?;
        if self.accepts(d, &path(&unsafe { d.GetResult()? })?)? {
            Ok(())
        } else {
            Err(Error::from_hresult(S_FALSE))
        }
    }
    fn OnOverwrite(
        &self,
        d: Ref<IFileDialog>,
        item: Ref<IShellItem>,
    ) -> Result<FDE_OVERWRITE_RESPONSE> {
        let file = path(item.ok()?)?;
        let dialog = d.ok()?;
        if !self.accepts(dialog, &file)? {
            return Ok(FDEOR_REFUSE);
        }
        // The Shell asks for permission after this callback. Do not admit a
        // different file that arrives while its confirmation is on screen.
        let Ok(Some(identity)) = crate::export::approval(&file) else {
            let controls: IFileDialogCustomize = dialog.cast()?;
            let note = if self.chinese {
                w!("文件已改变或无法访问，请另选保存位置。")
            } else {
                w!("File changed or inaccessible. Choose another destination.")
            };
            unsafe {
                controls.SetControlLabel(NOTE, note)?;
                controls.SetControlState(NOTE, CDCS_ENABLEDVISIBLE)?;
            }
            return Ok(FDEOR_REFUSE);
        };
        *self.overwrite.lock().unwrap() = Some((file, identity));
        Ok(FDEOR_DEFAULT)
    }
    fn OnFolderChanging(&self, _: Ref<IFileDialog>, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn OnFolderChange(&self, _: Ref<IFileDialog>) -> Result<()> {
        Ok(())
    }
    fn OnSelectionChange(&self, _: Ref<IFileDialog>) -> Result<()> {
        Ok(())
    }
    fn OnShareViolation(
        &self,
        _: Ref<IFileDialog>,
        _: Ref<IShellItem>,
    ) -> Result<FDE_SHAREVIOLATION_RESPONSE> {
        Ok(FDESVR_REFUSE)
    }
    fn OnTypeChange(&self, d: Ref<IFileDialog>) -> Result<()> {
        let d = d.ok()?;
        // SAFETY: The Shell synchronously copies each name and label.
        unsafe {
            let controls: IFileDialogCustomize = d.cast()?;
            controls.SetControlState(NOTE, CDCS_INACTIVE)?;
            let selected = format(d)?;
            d.SetDefaultExtension(match selected {
                Format::Mp4 => w!("mp4"),
                Format::Gif => w!("gif"),
            })?;
            if let Ok(current) = entered_name(d)
                && current
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("gif") || s.eq_ignore_ascii_case("mp4"))
            {
                let next = current.with_extension(selected.extension());
                if current != next {
                    let wide: Vec<_> = next.as_os_str().encode_wide().chain([0]).collect();
                    d.SetFileName(PCWSTR(wide.as_ptr()))?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn show(
    owner: Owner,
    chinese: bool,
    gif: bool,
    scope: Option<PathBuf>,
) -> Result<Option<Selection>> {
    // SAFETY: The STA exclusively owns every Shell object through cleanup.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        let key = if scope.is_some() {
            0x7f117f18_beb6_412f_a3b6_6c5e99d76db1
        } else {
            0xcc414706_81b6_4148_bbf1_c3177bfcd2d8
        };
        dialog.SetClientGuid(&GUID::from_u128(key))?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_FORCEFILESYSTEM
                | FOS_OVERWRITEPROMPT
                | FOS_PATHMUSTEXIST
                | FOS_STRICTFILETYPES
                | FOS_DONTADDTORECENT
                | FOS_NOTESTFILECREATE
                | FOS_NODEREFERENCELINKS
                | FOS_NOCHANGEDIR,
        )?;
        dialog.SetTitle(if chinese {
            w!("保存录制")
        } else {
            w!("Save recording")
        })?;
        dialog.SetFileTypes(&[
            COMDLG_FILTERSPEC {
                pszName: if chinese {
                    w!("MP4 视频 (*.mp4)")
                } else {
                    w!("MP4 video (*.mp4)")
                },
                pszSpec: w!("*.mp4"),
            },
            COMDLG_FILTERSPEC {
                pszName: if chinese {
                    w!("GIF 动图 (*.gif)")
                } else {
                    w!("Animated GIF (*.gif)")
                },
                pszSpec: w!("*.gif"),
            },
        ])?;
        dialog.SetFileTypeIndex(1)?;
        dialog.SetDefaultExtension(w!("mp4"))?;
        dialog.SetFileName(w!("Lexift Next.mp4"))?;
        if let Some(dir) = &scope {
            let wide: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
            let target: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)?;
            dialog.SetFolder(&target)?;
        }
        let controls: IFileDialogCustomize = dialog.cast()?;
        controls.AddText(NOTE, w!(""))?;
        controls.SetControlState(NOTE, CDCS_INACTIVE)?;
        let overwrite = Arc::new(Mutex::new(None));
        let events: IFileDialogEvents = Events {
            chinese,
            gif,
            scope: scope.clone(),
            overwrite: overwrite.clone(),
        }
        .into();
        let _advice = Advice(&dialog, dialog.Advise(&events)?);
        if !owner.valid() {
            return Err(Error::from_hresult(E_ACCESSDENIED));
        }
        let outcome = dialog.Show(Some(owner.hwnd()));
        if scope.is_some() {
            let _ = dialog.ClearClientData();
        }
        if matches!(&outcome,Err(e) if e.code()==HRESULT::from_win32(ERROR_CANCELLED.0)) {
            return Ok(None);
        }
        outcome?;
        let selected = format(&dialog.cast()?)?;
        let chosen = path(&dialog.GetResult()?)?;
        let approved = overwrite
            .lock()
            .unwrap()
            .take()
            .and_then(|(path, id)| (path == chosen).then_some(id));
        Ok(Some((chosen, selected, approved)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_both_the_edit_and_the_item_before_accepting_a_save() {
        for (format, typed, resolved, ok) in [
            (Format::Mp4, "示例", "示例.mp4", true),
            (Format::Mp4, "示例.Mp4", "示例.Mp4", true),
            (Format::Gif, "示例.片段.GiF", "示例.片段.GiF", true),
            (Format::Mp4, "示例.GiF", "示例.GiF.mp4", false),
            (Format::Gif, "示例.mP4", "示例.mP4.GIF", false),
            (Format::Mp4, "示例.mp4", "示例.gif", false),
            (Format::Gif, "示例.txt", "示例.txt.gif", false),
            (Format::Gif, "示例", "示例", false),
        ] {
            assert_eq!(
                matches_extension(format, Path::new(typed), Path::new(resolved)),
                ok
            );
        }
    }
}
