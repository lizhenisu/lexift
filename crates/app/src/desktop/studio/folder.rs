//! A single directory request belongs to this frozen board. Restore the same
//! selection on cancellation and never publish through a stale picker reply.
use super::super::pictures::save::destination::Scope;
use super::*;
use std::path::PathBuf;

type Answer = Result<Option<String>, lexift_picture::Error>;
pub(super) struct Picker {
    serial: u64,
    owner: Option<Foreground>,
    previous: Option<PathBuf>,
    quick: bool,
    result: async_channel::Receiver<Answer>,
    _task: Task<()>,
}

impl Desktop {
    pub(super) fn studio_folder(&mut self, quick: bool, cx: &mut AsyncApp) {
        if self.studio.folder.is_some() || self.folders.busy(cx) {
            self.studio_busy(cx);
            return;
        }
        let serial = self.studio.next();
        let Some(group) = self.studio.live.as_mut() else {
            return;
        };
        let id = group.id;
        if !cx.update(|cx| group.board.read(cx).selection().confirmed().is_some()) {
            return;
        }
        if !group.hide(cx) {
            if group.suspended {
                self.end_studio(cx)
            }
            return;
        }
        group.board.update(cx, |b, cx| b.pause(cx));
        let owner = Foreground::capture();
        let scope = Scope::new(&self.profile);
        let previous = self.profile.capture.directory.clone();
        let dispatch = self.dispatch.clone();
        let (answer, result) = async_channel::bounded(1);
        let task = cx.spawn(async move |cx| {
            let path = scope.select(cx).await;
            if answer.try_send(path).is_ok() {
                let _ = dispatch
                    .send(ActionRequest::Studio(Input::Folder(id, serial)))
                    .await;
            }
        });
        self.studio.folder = Some(Picker {
            serial,
            owner,
            previous,
            quick,
            result,
            _task: task,
        });
    }

    pub(super) async fn folder_chosen(
        &mut self,
        id: u64,
        serial: u64,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self
            .studio
            .folder
            .as_ref()
            .is_none_or(|f| f.serial != serial)
            || self
                .studio
                .live
                .as_ref()
                .is_none_or(|g| g.id != id || !g.suspended)
        {
            return Ok(());
        }
        let Some(picker) = self.studio.folder.take() else {
            return Ok(());
        };
        if picker.owner != Foreground::capture() {
            self.end_studio(cx);
            return Ok(());
        }
        let identity_ok =
            picker.previous == self.profile.capture.directory && !self.folders.busy(cx);
        let accepted = match picker.result.try_recv() {
            Ok(Ok(Some(path))) if identity_ok => {
                let mut prefs = self.profile.capture.clone();
                prefs.directory = Some(PathBuf::from(path));
                let saved = self.profile.save_capture(prefs, cx).await.is_ok();
                self.capture_saved(None, cx);
                Some(saved)
            }
            Ok(Ok(None)) | Ok(Err(lexift_picture::Error::Cancelled)) => None,
            _ => Some(false),
        };
        let Some(group) = self.studio.live.as_mut() else {
            return Ok(());
        };
        if picker.owner != Foreground::capture() || !group.resume(cx) {
            self.end_studio(cx);
            return Ok(());
        }
        group.board.update(cx, |b, cx| {
            b.arm(cx);
            match accepted {
                Some(false) => b.note(
                    "无法使用此文件夹，请选择其他位置",
                    "Could not use this folder. Choose another location.",
                    cx,
                ),
                Some(true) if !picker.quick => {
                    b.note("已更新快速保存位置", "Quick save folder updated", cx)
                }
                _ => {}
            }
        });
        if accepted == Some(true) && picker.quick {
            self.studio_action(Action::QuickSave, None, cx).await?;
        }
        Ok(())
    }
}
