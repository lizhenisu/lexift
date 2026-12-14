//! Height follows actual wrapped input rows, without taking back control of
//! a size the user has chosen. The native host owns monitor clamping.
use super::*;

#[derive(Default)]
pub(super) struct Measure {
    pub dirty: bool,
    pub output_viewport: f32,
    width: f32,
    requested: i32,
    source_rows: usize,
    output_rows: usize,
}

fn content_height(rows: usize) -> f32 {
    (rows.clamp(1, 80) as f32 * 24. + 12.).max(84.)
}

fn desired(source: usize, output: usize) -> i32 {
    (195. + content_height(source).min(212.) + content_height(output).min(325.))
        .clamp(HEIGHT as f32, 732.)
        .ceil() as i32
}

impl Translator {
    pub(super) fn regions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Pixels, Pixels) {
        let size = window.viewport_size();
        let width = size.width.as_f32();
        if self.measure.dirty || self.measure.width != width {
            self.measure.dirty = false;
            self.measure.width = width;
            let owner = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                let _ = owner.update(cx, |this, cx| {
                    let rows = |field: &Entity<TextareaState>| {
                        field.read(cx).display_map().display_row_count()
                    };
                    let source = rows(&this.input);
                    let output = rows(&this.result);
                    let wanted = desired(source, output);
                    let changed =
                        (source, output) != (this.measure.source_rows, this.measure.output_rows);
                    this.measure.source_rows = source;
                    this.measure.output_rows = output;
                    if this.measure.requested != wanted {
                        this.measure.requested = wanted;
                        cx.emit(Event::Resize(wanted));
                    }
                    if changed {
                        cx.notify();
                    }
                });
            });
        }
        let total = (size.height.as_f32() - 194.).max(96.);
        let min = (total / 2.).min(66.);
        let ratio = content_height(self.measure.source_rows)
            / (content_height(self.measure.source_rows) + content_height(self.measure.output_rows));
        let top = (total * ratio.clamp(0.30, 0.54))
            .clamp(min, total - min)
            .floor();
        self.measure.output_viewport = total - top;
        (px(top), px(total - top))
    }
}

#[cfg(test)]
mod tests {
    use super::{HEIGHT, desired};
    #[test]
    fn output_grows_farther_than_source_and_both_are_bounded() {
        assert_eq!(desired(1, 1), HEIGHT);
        assert!(desired(1, 12) > desired(12, 1));
        assert!(desired(2000, 1000) <= 732);
        assert!(desired(5, 6) > desired(4, 6));
    }
}
