use super::{
    Appearance, AtomicBool, CustomPresets, Error, Image, ImageFormat, SaveEvent, SaveOptions,
    SavePaths, SavePreview, SaveReply, Thumbnail,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Entity, Focusable, TestAppContext, Window,
    base::Root,
    component::WindowExt,
    px, size,
    test::{TestEventExt, TestQueryExt, TestWindowExt},
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn only_non_opaque_previews_need_a_grid() {
    for alpha in [0, 64, 254, 255] {
        let image = Image::new(
            lexift_capture::Rect::new(0, 0, 2, 1),
            vec![12, 13, 14, 255, 20, 18, 37, alpha],
        )
        .unwrap();
        let thumb = Thumbnail::prepare(&image, &AtomicBool::new(false)).unwrap();
        assert_eq!(thumb.has_transparency, alpha < 255);
    }
}

struct Fixture {
    handle: AnyWindowHandle,
    view: Entity<SavePreview>,
    events: Rc<RefCell<Vec<SaveEvent>>>,
}
impl Fixture {
    fn new(shape: bool, cx: &mut TestAppContext) -> Self {
        cx.update(|cx| {
            gpui_kit::init(cx);
            Appearance::default().install(cx);
        });
        let image = Image::new(
            lexift_capture::Rect::new(-5, 0, 195, 120),
            [201, 24, 164, 64].repeat(200 * 120),
        )
        .unwrap();
        let thumb = Thumbnail::prepare(&image, &AtomicBool::new(false)).unwrap();
        let events = Rc::new(RefCell::new(Vec::new()));
        let output = events.clone();
        let mut view = None;
        let handle = cx.open_window(size(px(848.), px(548.)), |w, cx| {
            let page = cx.new(|cx| {
                SavePreview::new(
                    thumb,
                    "output.png".into(),
                    SaveOptions {
                        directory: Some(r"C:\Fixture".into()),
                        tags: Some(SavePaths::default()),
                        presets: Some(CustomPresets::default()),
                        last_size: Some([1280, 720]),
                        png_only: shape,
                        isolated: true,
                        replace: false,
                    },
                    w,
                    cx,
                )
            });
            view = Some(page.clone());
            App::subscribe(cx, &page, move |_, event, _| {
                output.borrow_mut().push(event.clone())
            })
            .detach();
            w.activate_window();
            Root::new(page, w, cx)
        });
        cx.run_until_parked();
        let this = Self {
            handle: handle.into(),
            view: view.unwrap(),
            events,
        };
        this.frame(cx, |_, _| {});
        this
    }
    fn frame(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.handle, |_, w, cx| {
            w.render_frame(cx);
            f(w, cx)
        })
        .unwrap();
        cx.run_until_parked();
    }
    fn click(&self, id: &str, cx: &mut TestAppContext) {
        self.frame(cx, |w, cx| w.click(id.to_owned(), cx))
    }
    fn press(&self, key: &str, cx: &mut TestAppContext) {
        self.frame(cx, |w, cx| w.press(key, cx))
    }
    fn reply(&self, reply: SaveReply, cx: &mut TestAppContext) {
        self.frame(cx, |w, cx| {
            self.view.update(cx, |page, cx| page.reply(reply, w, cx))
        });
    }
    fn type_in(&self, id: &str, value: &str, cx: &mut TestAppContext) {
        self.frame(cx, |w, cx| {
            if id == "picture-save-name" {
                let at = w.find_by_label("File name").bounds().center();
                w.pointer_down(at, gpui_kit::MouseButton::Left, cx);
                w.pointer_up(at, gpui_kit::MouseButton::Left, cx);
            } else {
                w.click(id.to_owned(), cx);
            }
            w.press("ctrl-a", cx);
            w.input(value, cx)
        });
    }
    fn next(&self) -> SaveEvent {
        self.events.borrow_mut().pop().expect("no request")
    }
}
#[gpui_kit::test]
fn a_locked_target_explains_recovery_and_preserves_the_draft(cx: &mut TestAppContext) {
    let f = Fixture::new(false, cx);
    f.type_in("picture-save-name", "held.png", cx);
    f.click("picture-save-submit", cx);
    f.reply(SaveReply::Failed(Error::Busy), cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find("picture-save-status").label(),
            Some("The file is in use. Close it and try again.")
        );
        assert_ne!(window.find("picture-save-submit").disabled(), Some(true));
        assert_eq!(window.find_by_label("File name").value(), Some("held.png"));
    });
}

#[gpui_kit::test]
fn format_and_units_expose_selection_while_writing_and_after_failure(cx: &mut TestAppContext) {
    let f = Fixture::new(false, cx);
    let check = |jpeg: bool, percent: bool, busy: bool, cx: &mut TestAppContext| {
        f.frame(cx, |w, _| {
            for (id, chosen) in [
                ("picture-save-png", !jpeg),
                ("picture-save-jpeg", jpeg),
                ("picture-save-pixels", !percent),
                ("picture-save-percent", percent),
                ("picture-save-ratio", true),
            ] {
                let item = w.find(id);
                assert_eq!(item.checked(), Some(chosen), "{id}");
                assert_eq!(item.disabled() == Some(true), busy, "{id}");
            }
            assert_eq!(
                w.find("picture-save-art").description(),
                Some(if jpeg {
                    "White background · 95% quality"
                } else {
                    "Preserves transparency"
                })
            );
        });
    };
    check(false, false, false, cx);
    f.click("picture-save-jpeg", cx);
    f.click("picture-save-percent", cx);
    check(true, true, false, cx);
    f.click("picture-save-submit", cx);
    check(true, true, true, cx);
    f.reply(SaveReply::Failed(Error::Write), cx);
    check(true, true, false, cx);
    f.click("picture-save-png", cx);
    f.click("picture-save-pixels", cx);
    check(false, false, false, cx);
}

#[gpui_kit::test]
fn formats_require_explicit_confirmation_and_shaped_images_keep_alpha(cx: &mut TestAppContext) {
    let f = Fixture::new(false, cx);
    f.click("picture-save-jpeg", cx);
    f.frame(cx, |w, _| {
        assert_eq!(w.find_by_label("File name").value(), Some("output.jpg"))
    });
    f.type_in("picture-save-name", "Conflict.png", cx);
    f.frame(cx, |w, _| {
        assert_eq!(w.find("picture-save-submit").disabled(), Some(true))
    });
    f.type_in("picture-save-name", "输出.JPEG", cx);
    f.press("enter", cx);
    assert!(
        matches!(f.next(),SaveEvent::Select{name,format:ImageFormat::Jpeg,size:[200,120],..} if name=="输出.JPEG")
    );
    f.reply(
        SaveReply::Replace {
            directory: r"C:\Fixture".into(),
            name: "输出.JPEG".into(),
        },
        cx,
    );
    f.frame(cx, |w, cx| {
        assert_eq!(w.find("picture-save-locked").label(), Some("输出.JPEG"));
        assert_eq!(w.find("picture-save-submit").label(), Some("Replace file"));
        assert!(f.view.read(cx).back.is_focused(w));
    });
    f.press("enter", cx);
    assert!(f.events.borrow().is_empty());
    f.press("escape", cx);
    f.frame(cx, |w, _| {
        assert_eq!(w.find("picture-save-submit").label(), Some("Save"))
    });
    f.press("escape", cx);
    assert!(matches!(f.next(), SaveEvent::Cancel));
    assert!(f.events.borrow().is_empty());
}
#[gpui_kit::test]
fn chooser_cancel_and_stale_paste_preserve_the_frozen_draft(cx: &mut TestAppContext) {
    let f = Fixture::new(false, cx);
    f.click("picture-save-folder", cx);
    assert!(matches!(f.next(), SaveEvent::Browse));
    f.reply(SaveReply::Ready, cx);
    f.type_in("picture-save-name", "First.png", cx);
    f.press("ctrl-v", cx);
    assert!(matches!(f.next(), SaveEvent::Paste));
    f.type_in("picture-save-name", "Second.png", cx);
    f.reply(
        SaveReply::Destination {
            directory: r"C:\Retired".into(),
            name: "Old.jpg".into(),
            format: ImageFormat::Jpeg,
        },
        cx,
    );
    f.click("picture-save-submit", cx);
    assert!(
        matches!(f.next(),SaveEvent::Select{name,directory:Some(dir),format:ImageFormat::Png,..} if name=="Second.png" && dir==r"C:\Fixture")
    );
    f.press("escape", cx);
    assert!(matches!(f.next(), SaveEvent::Cancel));
    f.reply(SaveReply::Failed(Error::Write), cx);
    f.click("picture-save-submit", cx);
    assert!(f.events.borrow().is_empty());
}

#[gpui_kit::test]
fn tag_failure_retry_rename_and_remove_only_mutate_the_preset_store(cx: &mut TestAppContext) {
    let f = Fixture::new(false, cx);
    let folder = std::env::temp_dir()
        .join("synthetic")
        .to_string_lossy()
        .into_owned();
    f.click("picture-save-folder", cx);
    assert!(matches!(f.next(), SaveEvent::Browse));
    f.reply(SaveReply::Directory(folder.clone()), cx);
    f.click("picture-save-tag-add", cx);
    f.type_in("picture-save-tag-name", "Folder 1", cx);
    f.click("picture-save-submit", cx);
    let SaveEvent::Tags { expected, next } = f.next() else {
        panic!("missing tag request")
    };
    assert!(expected.entries.is_empty() && next.entries.len() == 1);
    f.reply(SaveReply::Tags(None), cx);
    f.frame(cx, |w, _| {
        assert_eq!(w.find("picture-save-tag-name").value(), Some("Folder 1"))
    });
    f.click("picture-save-submit", cx);
    assert!(matches!(f.next(),SaveEvent::Tags{next:again,..} if again==next));
    f.reply(SaveReply::Tags(Some(next.clone())), cx);
    f.click("picture-save-tag-edit", cx);
    f.type_in("picture-save-tag-name", "新名称", cx);
    f.click("picture-save-submit", cx);
    let SaveEvent::Tags {
        expected,
        next: updated,
    } = f.next()
    else {
        panic!("no rename")
    };
    assert!(expected == next && updated.entries[0].name == "新名称");
    f.reply(SaveReply::Tags(Some(updated)), cx);
    f.click("picture-save-tag-edit", cx);
    f.click("picture-save-tag-delete", cx);
    f.press("enter", cx);
    assert!(f.events.borrow().is_empty());
    f.click("picture-save-tag-delete", cx);
    f.click("picture-tag-confirm", cx);
    let SaveEvent::Tags { next, .. } = f.next() else {
        panic!("no remove")
    };
    assert!(next.entries.is_empty());
    f.reply(SaveReply::Tags(Some(next)), cx);
    f.click("picture-save-submit", cx);
    assert!(matches!(f.next(),SaveEvent::Select{directory:Some(dir),..} if dir==folder));
}

#[gpui_kit::test]
fn external_preset_edits_refresh_choices_without_overwriting_the_save_draft(
    cx: &mut TestAppContext,
) {
    use super::Pick;
    use lexift_capture::{CustomPreferences, presets::CustomEdit};
    let f = Fixture::new(false, cx);
    f.type_in("picture-save-name", "existing.png", cx);
    let mut list = CustomPresets::default();
    list.apply(&CustomEdit::Save {
        id: None,
        title: "Landscape".into(),
        description: String::new(),
        parameters: CustomPreferences {
            size: (320, 240),
            fixed_size: true,
            locked: true,
            ..Default::default()
        },
    })
    .unwrap();
    f.frame(cx, |w, cx| {
        f.view.update(cx, |v, cx| {
            v.refresh_presets(list.clone(), w, cx);
            v.choose_size(Pick::Named(1), w, cx);
            assert_eq!(v.dimensions.size(), Some([320, 240]));
            list.entries[0].title = "Renamed".into();
            v.refresh_presets(list.clone(), w, cx);
            assert!(matches!(v.selected, Some(Pick::Named(1))));
            list.entries[0].parameters.size = (400, 200);
            v.refresh_presets(list.clone(), w, cx);
            assert!(v.selected.is_none());
            assert_eq!(v.dimensions.size(), Some([320, 240]));
            assert!(v.dimensions.locked());
            v.choose_size(Pick::Named(1), w, cx);
            assert_eq!(v.dimensions.size(), Some([400, 200]));
            list.apply(&CustomEdit::Delete(1)).unwrap();
            v.refresh_presets(list, w, cx);
            v.choose_size(Pick::Named(1), w, cx);
            assert!(v.selected.is_none());
            assert_eq!(v.dimensions.size(), Some([400, 200]));
            assert!(v.name.focus_handle(cx).is_focused(w));
        });
    });
    f.click("picture-save-submit", cx);
    assert!(
        matches!(f.next(), SaveEvent::Select { name, size: [400, 200], .. } if name == "existing.png")
    );
}

#[gpui_kit::test]
fn management_round_trip_preserves_original_draft_and_applies_only_fixed_dimensions(
    cx: &mut TestAppContext,
) {
    let f = Fixture::new(false, cx);
    f.type_in("picture-save-width", "80", cx);
    f.click("picture-save-add-preset", cx);
    let SaveEvent::Manage(Some(adding)) = f.next() else {
        panic!("not requested")
    };
    assert_eq!(adding.size, (80, 48));
    assert!(adding.fixed_size && adding.locked && !adding.fixed_position && adding.delay_ms == 0);
    let mut presets = CustomPresets::default();
    presets
        .apply(&lexift_capture::presets::CustomEdit::Save {
            id: None,
            title: "Test preset".into(),
            description: String::new(),
            parameters: lexift_capture::CustomPreferences {
                size: (168, 80),
                locked: false,
                delay_ms: 10000,
                fixed_position: true,
                ..adding
            },
        })
        .unwrap();
    f.reply(SaveReply::Presets(presets), cx);
    f.frame(cx, |w, cx| {
        assert_eq!(
            w.find("picture-save-dimensions").label(),
            Some("80 × 48 px")
        );
        f.view.update(cx, |view, cx| {
            view.choose_size(super::Pick::Named(1), w, cx)
        });
    });
    f.type_in("picture-save-height", "60", cx);
    f.click("picture-save-submit", cx);
    assert!(matches!(
        f.next(),
        SaveEvent::Select {
            size: [168, 60],
            ..
        }
    ));
}

#[gpui_kit::test]
fn invalid_output_labels_the_original_preview_until_the_limit_is_met(cx: &mut TestAppContext) {
    let f = Fixture::new(false, cx);
    f.click("picture-save-ratio", cx);
    f.type_in("picture-save-width", "8000", cx);
    f.type_in("picture-save-height", "5001", cx);
    f.frame(cx, |w, _| {
        assert_eq!(w.find("picture-save-submit").disabled(), Some(true));
        assert_eq!(
            w.find("picture-save-dimensions").label(),
            Some("Original size · 200 × 120 px")
        );
    });
    f.type_in("picture-save-height", "5000", cx);
    f.frame(cx, |w, _| {
        assert_ne!(w.find("picture-save-submit").disabled(), Some(true));
        assert_eq!(
            w.find("picture-save-dimensions").label(),
            Some("8000 × 5000 px")
        );
    });
}

#[gpui_kit::test]
fn bounds_percentage_edit_and_restore_are_export_only(cx: &mut TestAppContext) {
    let f = Fixture::new(true, cx);
    f.frame(cx, |w, _| {
        assert!(w.try_find("picture-save-jpeg").is_none())
    });
    f.click("picture-save-percent", cx);
    f.type_in("picture-save-width", "５０", cx);
    f.frame(cx, |w, _| {
        assert_eq!(w.find("picture-save-height").value(), Some("50"))
    });
    f.click("picture-save-pixels", cx);
    f.click("picture-save-ratio", cx);
    f.type_in("picture-save-height", "43", cx);
    f.frame(cx, |w, _| {
        assert_eq!(
            w.find("picture-save-dimensions").label(),
            Some("100 × 43 px")
        )
    });
    f.click("picture-save-original", cx);
    f.click("picture-save-submit", cx);
    assert!(matches!(
        f.next(),
        SaveEvent::Select {
            size: [200, 120],
            format: ImageFormat::Png,
            ..
        }
    ));
    f.reply(SaveReply::Failed(Error::Write), cx);
    f.click("picture-save-submit", cx);
    assert!(matches!(
        f.next(),
        SaveEvent::Select {
            size: [200, 120],
            ..
        }
    ));
}
#[gpui_kit::test]
fn explicit_path_paste_does_not_publish_until_another_action(cx: &mut TestAppContext) {
    let f = Fixture::new(false, cx);
    f.press("ctrl-v", cx);
    assert!(matches!(f.next(), SaveEvent::Paste));
    f.reply(
        SaveReply::Destination {
            directory: r"C:\Fixture\Exports".into(),
            name: "sample.jpg".into(),
            format: ImageFormat::Jpeg,
        },
        cx,
    );
    f.frame(cx, |w, _| {
        assert_eq!(w.find_by_label("File name").value(), Some("sample.jpg"))
    });
    assert!(f.events.borrow().is_empty());
    f.press("ctrl-a", cx);
    f.press("shift-insert", cx);
    assert!(matches!(f.next(), SaveEvent::Paste));
    f.reply(SaveReply::Text("Second".into()), cx);
    f.click("picture-save-submit", cx);
    assert!(
        matches!(f.next(),SaveEvent::Select{name,format:ImageFormat::Jpeg,..} if name=="Second.jpg")
    );
}

#[gpui_kit::test]
fn wrapped_filename_is_one_component_and_plain_enter_publishes_once(cx: &mut TestAppContext) {
    let f = Fixture::new(false, cx);
    let mut initial = px(0.);
    f.frame(cx, |w, _| {
        initial = w.find_by_label("File name").bounds().size.height
    });
    let name = format!("{}.png", "很长的文件名与空格 ".repeat(15));
    f.type_in("picture-save-name", &name, cx);
    f.frame(cx, |w, _| {
        let value = w.find_by_label("File name");
        assert_eq!(value.value(), Some(name.as_str()));
        assert!(value.bounds().size.height > initial);
    });
    f.press("shift-enter", cx);
    f.frame(cx, |w, _| {
        assert_eq!(w.find_by_label("File name").value(), Some(name.as_str()))
    });
    assert!(f.events.borrow().is_empty());
    f.press("enter", cx);
    assert!(matches!(f.next(),SaveEvent::Select{name:selected,..} if selected==name));
    assert!(f.events.borrow().is_empty());
}

#[gpui_kit::test]
fn modal_dismissals_do_not_reach_the_filename_or_cancel_its_parent(cx: &mut TestAppContext) {
    let f = Fixture::new(false, cx);
    f.type_in("picture-save-name", "draft.png", cx);
    for gesture in ["escape", "close", "enter"] {
        f.frame(cx, |w, cx| {
            assert!(
                f.view.read(cx).name.focus_handle(cx).is_focused(w),
                "before {gesture}"
            );
            lexift_ui::Confirmation::open(
                w,
                cx,
                |_| lexift_ui::Confirmation {
                    title: "Apply preference?".into(),
                    description: None,
                    cancel: "Cancel".into(),
                    accept: "Apply".into(),
                    cancel_id: "offer-no",
                    accept_id: "offer-yes",
                    destructive: false,
                },
                |_, _| panic!("implicit acceptance"),
            );
        });
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        f.frame(cx, |w, cx| assert!(w.has_active_dialog(cx)));
        if gesture == "close" {
            f.frame(cx, |w, cx| {
                f.view.update(cx, |view, cx| view.request_close(w, cx))
            });
        } else {
            f.press(gesture, cx);
        }
        // Confirmation defers focus restoration after an Enter dismissal
        // until the Kit dialog's exit transition has finished.
        assert!(f.events.borrow().is_empty());
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        f.frame(cx, |w, cx| {
            assert!(!w.has_active_dialog(cx));
            assert_eq!(w.find_by_label("File name").value(), Some("draft.png"));
            assert!(
                f.view.read(cx).name.focus_handle(cx).is_focused(w),
                "after {gesture}"
            );
        });
        assert!(f.events.borrow().is_empty());
    }
    f.press("enter", cx);
    assert!(matches!(f.next(),SaveEvent::Select{name,..} if name=="draft.png"));
}

#[gpui_kit::test]
fn tab_leaves_the_wrapped_field_and_post_close_replies_are_inert(cx: &mut TestAppContext) {
    let f = Fixture::new(false, cx);
    f.type_in("picture-save-name", "draft.png", cx);
    f.press("tab", cx);
    f.frame(cx, |w, cx| {
        assert_eq!(w.find_by_label("File name").value(), Some("draft.png"));
        assert!(!f.view.read(cx).name.focus_handle(cx).is_focused(w));
    });
    f.click("picture-save-submit", cx);
    assert!(matches!(f.next(),SaveEvent::Select{name,..} if name=="draft.png"));
    f.press("escape", cx);
    assert!(matches!(f.next(), SaveEvent::Cancel));
    f.reply(
        SaveReply::Replace {
            directory: r"C:\Fixture".into(),
            name: "late.png".into(),
        },
        cx,
    );
    f.press("enter", cx);
    f.frame(cx, |w, _| {
        assert_eq!(w.find_by_label("File name").value(), Some("draft.png"))
    });
    assert!(f.events.borrow().is_empty());
}
