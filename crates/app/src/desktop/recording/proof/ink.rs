//! A synthetic role checked independently from the chrome snapshots.
//! Read back the retained scene only. Never request a draw for the test.
//! Only integer coverage totals leave this process.
use super::*;
use std::fs::File;

fn folder(profile: &Profile) -> Option<PathBuf> {
    let base = profile.evidence.as_deref()?;
    if !profile.test_selection || !approved(base) || !safe_ancestors(base) {
        return None;
    }
    let folder = base.join("record-ink");
    safe_ancestors(&folder).then_some(folder)
}

pub(in crate::desktop::recording) struct Rejection {
    folder: PathBuf,
    request: u64,
}
impl Rejection {
    pub(in crate::desktop::recording) async fn confirm(
        self,
        switches: [u64; 3],
        cx: &mut AsyncApp,
    ) {
        cx.background_spawn(async move {
            let dir = self.folder;
            if dir
                .parent()
                .is_some_and(|base| approved(base) && safe_ancestors(base))
                && safe_ancestors(&dir)
                && let Ok(file) = File::create_new(dir.join("ink-denied.json"))
            {
                let receipt = serde_json::json!({"pid":std::process::id(),"request":self.request,
                    "switches":switches});
                let _ = serde_json::to_writer(file, &receipt);
            }
        })
        .await;
    }
}

#[derive(Default)]
struct Coverage {
    bins: [u32; 4],
    text: u32,
    outside: u32,
    span: u32,
}

fn measure(frame: &image::RgbaImage) -> Coverage {
    let mut counts = Coverage::default();
    let (mut left, mut right) = (640, 0);
    for (x, y, pixel) in frame.enumerate_pixels() {
        if pixel[3] < 64 {
            continue;
        }
        // The physical stroke runs from (120, 110) to (380, 228).
        // Keep the click used to acquire focus in its own small area.
        let error = (y as i32 - 110) * 260 - (x as i32 - 120) * 118;
        if (108..=392).contains(&x) && error.abs() <= 260 * 12 {
            let part = (x.saturating_sub(120) / 65).min(3);
            counts.bins[part as usize] += 1;
        } else if (152..560).contains(&x) && (241..350).contains(&y) {
            counts.text += 1;
            left = left.min(x);
            right = right.max(x);
        } else if !(90..115).contains(&x) || !(192..217).contains(&y) {
            counts.outside += 1;
        }
    }
    counts.span = right.saturating_sub(left);
    counts
}

impl Session {
    pub(in crate::desktop::recording) fn arm_ink_rejection(
        &mut self,
        profile: &Profile,
        cx: &AsyncApp,
    ) {
        use std::os::windows::fs::MetadataExt;
        if self.id() != 1 || !self.proof.jobs.contains_key("resume.json") {
            return;
        }
        let (Some(dir), Some(layer)) = (folder(profile), &mut self.overlay) else {
            return;
        };
        if layer.drawing
            && layer.switches[0] == 3
            && layer.fixture_text(cx) == Some(true)
            && lexift_recorder::recording_fixture_for_test(placement::region(self.monitor.bounds()))
            && dir
                .join("reject-ink-confirmation")
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() == 0 && m.file_attributes() & 0x400 == 0)
        {
            layer.rejection = Some(Rejection {
                folder: dir,
                request: self.state.identity.request,
            });
        }
    }
    pub(in crate::desktop::recording) fn measure_ink(
        &mut self,
        profile: &Profile,
        action: Action,
        cx: &mut AsyncApp,
    ) {
        let name = match action {
            Action::Resume => "resume.json",
            Action::PresentFinalContent => "tail.json",
            _ => return,
        };
        let source = self.state.source;
        let screen = placement::region(self.monitor.bounds());
        if self.id() != 1
            || source.width() != 640
            || source.height() != 360
            || source.left != screen.left + 8
            || source.top != screen.top + 4
            || self.proof.jobs.len() >= 10
            || self.proof.jobs.contains_key(name)
        {
            return;
        }
        let (Some(dir), Some(layer)) = (folder(profile), &self.overlay) else {
            return;
        };
        if layer.drawing || !lexift_recorder::recording_fixture_for_test(screen) {
            return;
        }
        let Some(has_text) = layer.fixture_text(cx) else {
            return;
        };
        let revision = layer.revision(cx);
        let Ok(Some(frame)) = layer.ink.update(cx, |root, w, cx| {
            let view = root.view().clone().downcast::<AnnotationView>().ok()?;
            let native = NativeWindow::from_window(w).ok()?;
            if view.read(cx).revision() != Some(revision)
                || native.excluded_from_capture()
                || native.bounds().ok()? != placement::native(source)
            {
                return None;
            }
            w.render_to_image().ok()
        }) else {
            return;
        };
        if frame.dimensions() != (640, 360) {
            return;
        }
        let request = self.state.identity.request;
        let dpi = self.monitor.dpi();
        let switches = layer.switches;
        let job = cx.background_spawn(async move {
            let stats = measure(&frame);
            let summary = serde_json::json!({
                "pid": std::process::id(), "session": 1, "request": request,
                "revision": revision, "dpi": dpi, "text": has_text, "switches": switches,
                "stroke_bins": stats.bins, "text_pixels": stats.text,
                "text_span": stats.span, "outside": stats.outside
            });
            if dir
                .parent()
                .is_some_and(|base| approved(base) && safe_ancestors(base))
                && safe_ancestors(&dir)
                && let Ok(file) = File::create_new(dir.join(name))
            {
                let _ = serde_json::to_writer(file, &summary);
            }
        });
        self.proof.jobs.insert(name, job);
    }
}

#[cfg(test)]
mod tests {
    use super::measure;

    #[test]
    fn ink_counts_distinguish_the_stroke_label_and_unwanted_controls() {
        let mut frame = image::RgbaImage::new(640, 360);
        let mark = image::Rgba([255, 0, 0, 255]);
        for x in 120..380 {
            frame.put_pixel(x, 110 + (x - 120) * 118 / 260, mark);
        }
        frame.put_pixel(102, 204, mark);
        frame.put_pixel(10, 10, image::Rgba([255, 0, 0, 63]));
        let before = measure(&frame);
        assert_eq!(before.bins, [65; 4]);
        assert_eq!((before.text, before.span, before.outside), (0, 0, 0));
        for x in 180..260 {
            frame.put_pixel(x, 260, mark);
        }
        frame.put_pixel(220, 100, mark);
        let after = measure(&frame);
        assert_eq!(after.bins, before.bins);
        assert_eq!((after.text, after.span, after.outside), (80, 79, 1));
    }
}
