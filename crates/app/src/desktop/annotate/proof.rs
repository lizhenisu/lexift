//! GPU readback of the test toolbar only. The desktop and annotation
//! planes are deliberately never read back, even in this build.
use super::*;
use std::{
    collections::BTreeMap, fs::OpenOptions, io::BufWriter, os::windows::fs::MetadataExt, path::Path,
};

#[derive(Default)]
pub(super) struct Scenes(BTreeMap<&'static str, Task<()>>);

fn allowed(dir: &Path) -> bool {
    let Some(id) = dir.file_name().and_then(|p| p.to_str()) else {
        return false;
    };
    let Some(nonce) = id
        .strip_prefix("oen96-")
        .or_else(|| id.strip_prefix("ozh96-"))
    else {
        return false;
    };
    nonce.len() == 32
        && nonce.bytes().all(|b| b.is_ascii_hexdigit())
        && Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .is_some_and(|base| base.join("target/m3/profiles").join(id) == dir)
        && dir.ancestors().take(4).all(|p| {
            p.symlink_metadata()
                .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
        })
        && dir
            .join("ink-tools")
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() == 0 && m.file_attributes() & 0x400 == 0)
}
impl Session {
    pub(super) fn observe_tools(&mut self, profile: &Profile, cx: &mut AsyncApp) {
        let (Some(h), Some(root)) = (self.tools, profile.evidence.as_deref()) else {
            return;
        };
        if !profile.test_selection || !allowed(root) || self.proof.0.len() >= 4 {
            return;
        }
        let Ok(Some(label)) = h.update(cx, |root, w, cx| {
            let view = root.view().clone().downcast::<Toolbar>().ok()?;
            let bar = view.read(cx);
            if !NativeWindow::from_window(w).ok()?.excluded_from_capture()
                || bar.input_active(cx)
                || self.canvas.read(cx).text_editing()
            {
                return None;
            }
            match self.canvas.read(cx).tool() {
                Tool::Select if bar.collapsed() => Some("compact"),
                Tool::Select if bar.busy(cx) => Some("menu"),
                Tool::Select => Some("initial"),
                Tool::Rectangle if bar.preferred_size().height <= px(110.) => Some("rectangle"),
                _ => None,
            }
        }) else {
            return;
        };
        if self.proof.0.contains_key(label) {
            return;
        }
        let Ok(Ok(frame)) = AnyWindowHandle::from(h).update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.render_to_image()
        }) else {
            return;
        };
        if !(1..=4096).contains(&frame.width()) || !(1..=1024).contains(&frame.height()) {
            return;
        }
        let file = root.join(format!("ink-{}-{label}.png", self.id));
        self.proof.0.insert(
            label,
            cx.background_spawn(async move {
                if file.parent().is_some_and(allowed)
                    && let Ok(output) = OpenOptions::new().create_new(true).write(true).open(file)
                {
                    let mut out = BufWriter::new(output);
                    let _ = frame.write_to(&mut out, image::ImageFormat::Png);
                }
            }),
        );
    }
}
