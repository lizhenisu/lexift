//! Test-only readback of the two GPUI surfaces WDA removes from capture.
//! A full synthetic viewport validation must succeed before either readback.
use super::*;
use std::{
    collections::BTreeMap, fs::OpenOptions, io::BufWriter, os::windows::fs::MetadataExt, path::Path,
};

#[derive(Default)]
pub(super) struct Scenes {
    jobs: BTreeMap<&'static str, Task<()>>,
}
fn authorized(path: &Path) -> bool {
    let Some(id) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    id.len() == 32
        && id.bytes().all(|b| b.is_ascii_hexdigit())
        && Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .is_some_and(|repo| repo.join("target/m3/profiles").join(id) == path)
        && path.ancestors().take(4).all(|p| {
            p.symlink_metadata()
                .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
        })
}
impl Session {
    pub fn prove(&mut self, profile: &Profile, cx: &mut AsyncApp) {
        let Some(root) = profile.evidence.as_deref() else {
            return;
        };
        let name = match (
            self.controls.phase,
            self.controls.automatic,
            self.controls.locked,
        ) {
            (Phase::Waiting, _, _) => "waiting",
            (Phase::Running, Mode::Running, _) => "auto",
            (Phase::Running, _, true) => "extended",
            (Phase::Running, _, false) => "ready",
            (Phase::Paused, _, _) if !self.busy() && self.controls.notice == Notice::Lost => {
                "protected"
            }
            (Phase::Paused, _, _) => "paused",
            _ => return,
        };
        if self.proof.jobs.contains_key(name)
            || !profile.test_selection
            || !authorized(root)
            || lexift_desktop_capture::scroll::Viewport::new(self.bounds, &self.windows.excluded)
                .is_err()
        {
            return;
        }
        for (handle, key) in [
            (self.windows.toolbar, name),
            (self.windows.preview, "preview"),
        ] {
            if key == "preview" && (!self.controls.locked || self.proof.jobs.contains_key(key)) {
                continue;
            }
            let Ok(Ok(image)) = AnyWindowHandle::from(handle).update(cx, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.render_to_image()
            }) else {
                continue;
            };
            if image.width() == 0
                || image.height() == 0
                || image.width() > 2048
                || image.height() > 2048
            {
                continue;
            }
            let path = root.join(format!("scroll-{}-{key}.png", self.id));
            let task = cx.background_spawn(async move {
                if path.parent().is_some_and(authorized)
                    && let Ok(file) = OpenOptions::new().write(true).create_new(true).open(path)
                {
                    let mut out = BufWriter::new(file);
                    let _ = image.write_to(&mut out, image::ImageFormat::Png);
                }
            });
            self.proof.jobs.insert(key, task);
        }
    }
}
