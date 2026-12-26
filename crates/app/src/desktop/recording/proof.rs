//! Dedicated recording-images build only. Images are limited to the chrome
//! excluded by WDA. A separately authorized synthetic ink test reports
//! only coverage counts. No desktop, video or arbitrary HWND readback.
pub(super) mod ink;
use super::*;
use std::{collections::BTreeMap, fs::OpenOptions, io::BufWriter, path::Path};

#[derive(Default)]
pub(super) struct Scenes {
    jobs: BTreeMap<&'static str, Task<()>>,
    section: usize,
    choosing: bool,
    pub(super) startup_alert: Option<&'static str>,
}
impl Session {
    pub(super) fn capture_controls(&mut self, profile: &Profile, cx: &mut AsyncApp) {
        let Some(dir) = profile.evidence.as_deref() else {
            return;
        };
        // Four menus, ready/countdown/active/pause, two startup alerts
        // and the interrupted preview title. At most one image per label.
        const MAX_SCENES: usize = 4 + 4 + 2 + 1;
        if !profile.test_selection || !approved(dir) || self.proof.jobs.len() >= MAX_SCENES {
            return;
        }
        let choosing = self.choosing(cx);
        if choosing && !self.proof.choosing {
            self.proof.section += 1;
        }
        self.proof.choosing = choosing;
        let name = match self.state.phase {
            Phase::Ready if choosing => match self.proof.section {
                1 => "menu-1",
                2 => "menu-2",
                3 => "menu-3",
                4 => "menu-4",
                _ => return,
            },
            Phase::Ready => self.proof.startup_alert.take().unwrap_or("ready"),
            Phase::PendingSave
                if self.artifact.as_ref().is_some_and(|a| {
                    matches!(
                        a.info().interrupted,
                        Some(lexift_media::Interruption::Audio(_))
                    )
                }) =>
            {
                "audio-preview"
            }
            Phase::CountingDown => "countdown",
            Phase::Recording => "active",
            Phase::Paused => "pause",
            _ => return,
        };
        if self.proof.jobs.contains_key(name)
            || !lexift_recorder::recording_fixture_for_test(placement::region(
                self.monitor.bounds(),
            ))
        {
            return;
        }
        let handle = if name == "audio-preview" {
            self.view
        } else if name == "countdown" {
            self.countdown
        } else {
            self.toolbar
        };
        let Some(handle) = handle else { return };
        if name == "countdown" {
            if controls::child::<bar::Countdown>(handle, cx).is_err() {
                return;
            }
        } else if name == "audio-preview" {
            if controls::child::<video::Editor>(handle, cx).is_err() {
                return;
            }
        } else if controls::child::<bar::Toolbar>(handle, cx).is_err() {
            return;
        }
        let target = dir.join(format!("record-{}-{name}.png", self.id()));
        let Ok(Ok(frame)) = AnyWindowHandle::from(handle).update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let mut image = w.render_to_image()?;
            if name == "audio-preview" {
                // Return only the title strip from this synthetic preview.
                let height = (f32::from(w.rem_size()) * 2.0 * w.scale_factor()).floor() as u32;
                image = image::imageops::crop_imm(
                    &image,
                    0,
                    0,
                    image.width(),
                    height.min(image.height()),
                )
                .to_image();
            }
            Ok::<_, anyhow::Error>(image)
        }) else {
            return;
        };
        if frame.width() > 4096
            || frame.height() > 1024
            || frame.width() == 0
            || frame.height() == 0
        {
            return;
        }
        let job = cx.background_spawn(async move {
            let Some(directory) = target.parent() else {
                return;
            };
            if !approved(directory) || !safe_ancestors(directory) {
                return;
            }
            if let Ok(file) = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&target)
            {
                let mut file = BufWriter::new(file);
                let _ = frame.write_to(&mut file, image::ImageFormat::Png);
            }
        });
        self.proof.jobs.insert(name, job);
    }
}
fn approved(path: &Path) -> bool {
    let Some(id) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    id.len() == 32
        && id.as_bytes().iter().all(u8::is_ascii_hexdigit)
        && Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .is_some_and(|base| base.join("target/m3/profiles").join(id) == path)
}
fn safe_ancestors(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    path.ancestors().take(4).all(|p| {
        p.symlink_metadata()
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
    })
}
