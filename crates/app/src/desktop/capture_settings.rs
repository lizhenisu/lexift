//! One bounded directory picker independent of capture UI and file I/O.
use super::*;
use lexift_capture_settings::{CaptureChange, CaptureStatus};
use std::path::PathBuf;

type Choice = Result<Option<PathBuf>, ()>;
#[derive(Default)]
pub(super) struct Dialogs {
    epoch: u64,
    current: Option<Picker>,
}

struct Picker {
    _job: Task<()>,
    owner: AnyWindowHandle,
    value: async_channel::Receiver<Choice>,
}

impl Dialogs {
    pub(super) fn new(profile: &Profile, cx: &mut App) -> Self {
        cx.set_global(CaptureStatus {
            saved: profile.capture.clone(),
            ..Default::default()
        });
        Self::default()
    }
    pub(super) fn busy(&self, cx: &AsyncApp) -> bool {
        self.current.is_some() || cx.update(|cx| cx.global::<CaptureStatus>().busy.is_some())
    }
    pub(super) fn closed(&mut self, cx: &mut App) {
        self.current = None;
        let status = cx.global_mut::<CaptureStatus>();
        status.busy = None;
        status.error = None;
    }
}

#[cfg(feature = "native-tests")]
fn test_selection(root: PathBuf) -> Choice {
    let file = root.join("capture-picker");
    if !file
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 8)
    {
        return Err(());
    }
    let choice = std::fs::read_to_string(file).map_err(|_| ())?;
    match choice.trim() {
        "cancel" => Ok(None),
        "choose" => {
            let path = root.join("exports");
            let info = path.symlink_metadata().map_err(|_| ())?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if info.file_attributes() & 0x400 != 0 {
                    return Err(());
                }
            }
            if !info.is_dir() || info.is_symlink() {
                return Err(());
            }
            Ok(Some(path))
        }
        _ => Err(()),
    }
}

impl Desktop {
    pub(super) async fn initialize_capture_presets(&mut self, cx: &mut AsyncApp) {
        use lexift_capture::presets::CustomPresets;
        use lexift_capture_settings::presets::Current;
        let Some(store) = self.profile.preference_store() else {
            cx.update(|cx| cx.set_global(Current::default()));
            return;
        };
        let presets = cx
            .background_spawn(async move {
                store
                    .preferences::<CustomPresets>(lexift_storage::PreferenceFile::CustomPresets)
                    .and_then(|p| {
                        p.valid()
                            .then_some(p)
                            .ok_or(lexift_storage::Error::InvalidConfig)
                    })
            })
            .await;
        if let Err(reason) = presets {
            self.profile.read_error.get_or_insert(reason);
        }
        cx.update(|cx| cx.set_global(Current(presets.unwrap_or_default())));
    }
    pub(super) fn capture_saved(&self, error: Option<CaptureChange>, cx: &AsyncApp) {
        let saved = self.profile.capture.clone();
        cx.update(|cx| {
            cx.set_global(CaptureStatus {
                saved,
                error,
                busy: None,
            })
        });
    }

    fn settings_open(&self, owner: AnyWindowHandle, cx: &AsyncApp) -> bool {
        self.settings.map(Into::into) == Some(owner)
            && cx.update(|cx| cx.windows().contains(&owner))
    }

    pub(super) async fn capture_setting(&mut self, owner: AnyWindowHandle, cx: &mut AsyncApp) {
        if !self.settings_open(owner, cx) || self.folders.current.is_some() {
            return;
        }
        let Some(change) = cx.update(|cx| cx.global::<CaptureStatus>().busy.clone()) else {
            return;
        };
        let mut next = self.profile.capture.clone();
        match &change {
            CaptureChange::PinCopy(value) => next.pin_copy = *value,
            CaptureChange::AutoSave(value) => next.auto_save = *value,
            CaptureChange::Prefix(value) => next.prefix = value.clone(),
            CaptureChange::PolygonRadius(value) => next.polygon_radius = *value,
            CaptureChange::Entry(value) => next.entry = *value,
            CaptureChange::AutoTrim(value) => next.auto_trim = *value,
            CaptureChange::Shortcuts(value) => next.shortcuts = *value,
            CaptureChange::DefaultMode(value) => next.mode = *value,
            CaptureChange::AskMode(value) => next.ask_mode = *value,
            CaptureChange::ConfirmSmallPin(value) => next.confirm_small_pin = *value,
            CaptureChange::ConfirmClearLong(value) => next.confirm_clear_long = *value,
            CaptureChange::ChooseDirectory { .. } => {
                self.pick_directory(owner, cx);
                return;
            }
        }
        let error = self
            .profile
            .save_capture(next, cx)
            .await
            .err()
            .map(|_| change);
        self.capture_saved(error, cx);
    }

    fn pick_directory(&mut self, owner: AnyWindowHandle, cx: &mut AsyncApp) {
        #[cfg(feature = "native-tests")]
        let source = self.profile.evidence.clone();
        #[cfg(not(feature = "native-tests"))]
        let receiver = cx.update(|cx| {
            cx.prompt_for_paths(PathPromptOptions {
                directories: true,
                files: false,
                multiple: false,
                prompt: Some(
                    cx.global::<Appearance>()
                        .language()
                        .text("选择快速保存目录", "Choose quick save folder")
                        .into(),
                ),
            })
        });
        let (tx, value) = async_channel::bounded(1);
        self.folders.epoch = self.folders.epoch.wrapping_add(1);
        let id = self.folders.epoch;
        let dispatch = self.dispatch.clone();
        let job = cx.spawn(async move |cx| {
            #[cfg(not(feature = "native-tests"))]
            let result = match receiver.await {
                Ok(Ok(None)) => Ok(None),
                Ok(Ok(Some(mut paths))) if paths.len() == 1 => {
                    let path = paths.remove(0);
                    cx.background_spawn(async move {
                        if path.is_absolute() && path.is_dir() {
                            Ok(Some(path))
                        } else {
                            Err(())
                        }
                    })
                    .await
                }
                _ => Err(()),
            };
            #[cfg(feature = "native-tests")]
            let result = cx
                .background_spawn(async move { source.ok_or(()).and_then(test_selection) })
                .await;
            if tx.try_send(result).is_ok() {
                let _ = dispatch.send(ActionRequest::CaptureDirectory(id)).await;
            }
        });
        self.folders.current = Some(Picker {
            _job: job,
            owner,
            value,
        });
    }

    pub(super) async fn capture_directory(&mut self, id: u64, cx: &mut AsyncApp) {
        if self.folders.epoch != id {
            return;
        }
        let Some(picker) = self.folders.current.take() else {
            return;
        };
        if !self.settings_open(picker.owner, cx) {
            return;
        }
        let Some(change @ CaptureChange::ChooseDirectory { enable_auto_save }) =
            cx.update(|cx| cx.global::<CaptureStatus>().busy.clone())
        else {
            return;
        };
        let failed = match picker.value.try_recv() {
            Ok(Ok(Some(path))) => {
                let mut next = self.profile.capture.clone();
                next.directory = Some(path);
                next.auto_save |= enable_auto_save;
                self.profile.save_capture(next, cx).await.is_err()
            }
            Ok(Ok(None)) => false,
            _ => true,
        };
        self.capture_saved(failed.then_some(change), cx);
    }
}
