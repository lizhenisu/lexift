use super::*;
use crate::labels::Label;
use std::sync::atomic::{AtomicU32, Ordering};

struct Clipboard {
    stamp: AtomicU32,
    value: &'static str,
    change: bool,
}
impl DimensionClipboard for Clipboard {
    fn version(&self) -> Option<u32> {
        Some(self.stamp.load(Ordering::Acquire))
    }
    fn read(&self, expected: u32) -> Option<String> {
        assert_eq!(expected, 7);
        if self.change {
            self.stamp.store(9, Ordering::Release);
        }
        Some(self.value.into())
    }
}

fn paste(f: &Fixture, cx: &mut TestAppContext, value: &'static str, change: bool) {
    f.modify(cx, |e, _, _| {
        e.set_dimension_clipboard(Arc::new(Clipboard {
            stamp: AtomicU32::new(7),
            value,
            change,
        }));
    });
    f.press("ctrl-a", cx);
    f.press("ctrl-v", cx);
}

#[gpui_kit::test]
fn dimensions_keep_paste_atomic_and_reject_invalid_numbers(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(780., false, cx);
    f.click("picture-resize", cx);
    for (sample, stale, problem) in [
        ("9\n8", false, Label::PasteSize),
        ("9\t8", false, Label::PasteSize),
        ("98", true, Label::PasteSize),
        ("0", false, Label::PixelCount),
        ("-98", false, Label::PixelCount),
        ("９．８", false, Label::PixelCount),
        ("4294967296", false, Label::Limit),
    ] {
        paste(&f, cx, sample, stale);
        f.press("enter", cx);
        f.modify(cx, |e, _, cx| {
            let Some(Draft::Resize(form)) = &e.draft else {
                panic!("invalid input was applied")
            };
            assert_eq!(form.problem, Some(problem));
            assert!(!form.can_apply(cx));
            assert_eq!(form.model.size().unwrap(), [196, 120]);
            assert!(!e.dirty());
        });
        f.frame(cx, |w, _| {
            assert!(w.try_find("picture-size-error").is_some());
        });
    }
    paste(&f, cx, "９８", false);
    f.modify(cx, |e, _, cx| {
        let Some(Draft::Resize(form)) = &e.draft else {
            panic!()
        };
        assert_eq!(form.model.size().unwrap(), [98, 60]);
        assert!(form.can_apply(cx));
    });
    f.press("tab", cx);
    f.modify(cx, |e, w, cx| {
        let Some(Draft::Resize(form)) = &e.draft else {
            panic!()
        };
        assert!(form.height.focus_handle(cx).is_focused(w));
    });
    f.press("3", cx);
    f.press("0", cx);
    f.press("shift-tab", cx);
    f.modify(cx, |e, w, cx| {
        let Some(Draft::Resize(form)) = &e.draft else {
            panic!()
        };
        assert!(form.width.focus_handle(cx).is_focused(w));
        assert_eq!(form.model.size().unwrap(), [49, 30]);
    });
    f.press("enter", cx);
    f.modify(cx, |e, _, _| {
        assert!(e.draft.is_none());
        assert_eq!(e.document.size(), [49, 30]);
    });
    f.press("ctrl-z", cx);
    f.modify(cx, |e, _, _| {
        assert_eq!(e.document.size(), [196, 120]);
        assert!(!e.document.session().can_undo());
    });
}

#[gpui_kit::test]
fn dimensions_drag_is_bounded_and_escape_aborts_only_the_drag(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(780., false, cx);
    f.click("picture-resize", cx);
    f.modify(cx, |e, _, _| {
        let Some(Draft::Resize(form)) = &mut e.draft else {
            panic!()
        };
        form.start_drag([12., 35.], &e.layout);
        assert!(form.drag([10000., -20000.], &e.layout));
        let [x, y] = form.offset(&e.layout);
        assert!(x > 0. && x <= 173. && (-117. ..0.).contains(&y));
    });
    f.press("escape", cx);
    f.modify(cx, |e, _, _| {
        let Some(Draft::Resize(form)) = &mut e.draft else {
            panic!()
        };
        assert_eq!(form.offset(&e.layout), [0., 0.]);
        form.start_drag([11., 12.], &e.layout);
        assert!(form.drag([61., 42.], &e.layout));
        form.deactivate();
        assert!(!form.drag([100., 100.], &e.layout));
        assert_eq!(form.offset(&e.layout), [50., 30.]);
    });
    f.press("escape", cx);
    f.modify(cx, |e, _, _| {
        assert!(e.draft.is_none());
        assert!(!e.dirty());
    });
}
