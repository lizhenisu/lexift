//! A decode request is only a proposal. The last painted and acknowledged
//! edit remains the source of selection indicators and recovery after failure.
use super::View;

pub(super) struct Presentation {
    pub(super) confirmed: View,
    pub(super) displayed: Option<(u64, i64)>,
}

pub(super) struct Receipt {
    pub(super) request: u64,
    pub(super) playing: bool,
    pub(super) index: u64,
    pub(super) pts: i64,
}

impl Presentation {
    pub(super) fn new(original: View) -> Self {
        // A sealed original can be saved even when its decoder never starts.
        Self {
            confirmed: original,
            displayed: None,
        }
    }

    pub(super) fn accept(&mut self, view: View, receipt: Receipt, draft: bool) -> bool {
        if receipt.request != view.request
            || receipt.playing != view.playing
            || !view.playing && receipt.index != view.index
            || !draft && !(view.edit.range.start..view.edit.range.end).contains(&receipt.index)
        {
            return false;
        }
        self.displayed = Some((receipt.index, receipt.pts));
        // A trim drag and a full-frame crop preview are reversible views,
        // never publishable edits. Mouse-up or Apply issues its own request.
        if !draft {
            self.confirmed = View {
                index: receipt.index,
                ..view
            };
        }
        true
    }

    pub(super) fn can_save(&self, view: View) -> bool {
        self.confirmed.edit == view.edit
    }

    pub(super) fn recover(&mut self, failed: View) -> View {
        self.displayed = None;
        View {
            request: failed.request.wrapping_add(1),
            playing: false,
            ..self.confirmed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lexift_media::{ExportAudio, FrameCrop, Range, Speed};

    fn initial() -> View {
        View {
            request: 1,
            index: 0,
            edit: Range::full(100).into(),
            playing: false,
            muted: false,
        }
    }

    fn receipt(view: View) -> Receipt {
        Receipt {
            request: view.request,
            playing: view.playing,
            index: view.index,
            pts: 19,
        }
    }

    #[test]
    fn stale_reply_cannot_publish_a_new_speed_or_audio_setting() {
        let original = initial();
        let mut history = Presentation::new(original);
        assert!(history.can_save(original));
        let mut speed = original;
        speed.request += 1;
        speed.edit.speed = Speed::OneAndHalf;
        let mut half = speed;
        half.request += 1;
        half.muted = true;
        half.edit.audio = ExportAudio::HalfVolume;
        assert!(!history.accept(half, receipt(speed), false));
        assert!(!history.can_save(half));
        assert_eq!(history.confirmed, original);
        let mut wrong_frame = receipt(half);
        wrong_frame.index = 5;
        assert!(!history.accept(half, wrong_frame, false));
        let mut wrong_mode = receipt(half);
        wrong_mode.playing = true;
        assert!(!history.accept(half, wrong_mode, false));
        assert!(history.accept(half, receipt(half), false));
        assert!(history.can_save(half));
        assert_eq!(history.confirmed, half);
    }

    #[test]
    fn transient_position_is_visible_but_failure_recovers_the_last_saved_choice() {
        let original = initial();
        let mut history = Presentation::new(original);
        let mut playing = original;
        playing.playing = true;
        playing.muted = true;
        playing.edit.range = Range { start: 8, end: 88 };
        playing.edit.crop = Some(FrameCrop::full(128, 96));
        playing.index = 8;
        playing.request += 1;
        let mut frame = receipt(playing);
        frame.index = 33;
        assert!(history.accept(playing, frame, false));
        let mut transient = playing;
        transient.index = 95;
        transient.playing = false;
        transient.request += 1;
        assert!(history.accept(transient, receipt(transient), true));
        assert_eq!(history.displayed, Some((95, 19)));
        let mut apply = transient;
        apply.request += 1;
        apply.edit.range.end = 96;
        apply.edit.crop = None;
        assert!(!history.can_save(apply));
        let recovered = history.recover(apply);
        assert!(history.can_save(recovered));
        assert_eq!(recovered.edit, playing.edit);
        assert_eq!(recovered.index, 33);
        assert!(!recovered.playing && recovered.muted);
        assert!(history.displayed.is_none());
        assert!(!history.accept(recovered, receipt(apply), false));
    }
}
