use super::{
    Appearance, Language, LocalOcr, OcrChange, OcrEvent, OcrSettings, OcrStatus, Pack, Resources,
    Status, language,
};
use gpui_kit::{AnyWindowHandle, App, AppContext, Entity, TestAppContext, Window, px, size};
use gpui_kit::{base::Root, test::TestWindowExt};
use std::{cell::RefCell, rc::Rc};
use tempfile::TempDir;

mod reading;

struct Fixture {
    dir: TempDir,
    handle: AnyWindowHandle,
    view: Entity<OcrSettings>,
    events: Rc<RefCell<Vec<OcrEvent>>>,
}

impl Fixture {
    fn open(
        cx: &mut TestAppContext,
        configure: impl FnOnce(&std::path::Path, OcrStatus) -> OcrStatus,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ocr");
        let engine = LocalOcr::new(path.clone());
        let state = configure(
            &path,
            OcrStatus::new(engine, true, Some("auto"), false).offline(),
        );
        cx.update(|cx| {
            gpui_kit::init(cx);
            Appearance::default().install(cx);
            cx.set_global(state);
        });
        let mut view = None;
        let events = Rc::new(RefCell::new(Vec::new()));
        let observations = events.clone();
        let handle = cx.open_window(size(px(456.), px(900.)), |window, cx| {
            let editor = cx.new(|cx| OcrSettings::new(window, cx));
            view = Some(editor.clone());
            App::subscribe(cx, &editor, move |_, event, _| {
                observations.borrow_mut().push(*event)
            })
            .detach();
            window.activate_window();
            Root::new(editor, window, cx)
        });
        cx.run_until_parked();
        let fixture = Self {
            dir,
            handle: handle.into(),
            view: view.unwrap(),
            events,
        };
        fixture.frame(cx, |window, _| {
            assert!(window.find("ocr-language").visible())
        });
        fixture
    }
    fn frame(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.handle, |_, window, cx| {
            window.render_frame(cx);
            f(window, cx);
        })
        .unwrap();
    }
    fn click(&self, id: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| window.click(id.to_owned(), cx));
        cx.run_until_parked();
    }
    fn press(&self, key: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| window.press(key, cx));
        cx.run_until_parked();
    }
    fn status(&self, cx: &mut TestAppContext, update: impl FnOnce(OcrStatus) -> OcrStatus) {
        cx.update(|cx| cx.set_global(update(cx.global::<OcrStatus>().clone())));
        cx.run_until_parked();
    }
    fn resources(&self, cx: &mut TestAppContext) -> Resources {
        cx.update(|cx| self.view.read(cx).resources.unwrap())
    }
}

fn archives(path: &std::path::Path, status: OcrStatus) -> OcrStatus {
    status.with_archives(
        path.with_extension("base.zip"),
        path.with_extension("ko.zip"),
    )
}

#[test]
fn every_choice_matches_the_recognition_policy() {
    use lexift_ocr::{LANGUAGES, Strategy};
    for lang in [Language::English, Language::SimplifiedChinese] {
        let options = language::entries(lang);
        assert_eq!(options.len(), LANGUAGES.len() + 2);
        assert_eq!(options[0].code, Some("auto"));
        assert_eq!(options[1].code, None);
        for &code in LANGUAGES {
            assert_eq!(
                options
                    .iter()
                    .filter(|entry| entry.code == Some(code))
                    .count(),
                1
            );
        }
        for choice in &options {
            let policy = Strategy::from_settings(choice.code, "en-US", true).unwrap();
            assert_eq!(
                policy.requires_korean(),
                matches!(choice.code, Some("ko" | "auto"))
            );
        }
    }
}

#[gpui_kit::test]
fn opening_checks_local_storage_only_and_reports_a_bounded_busy_interval(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, archives);
    let resources = f.resources(cx);
    assert_eq!(resources.base.status, Status::Missing);
    assert_eq!(resources.korean.status, Status::Missing);
    assert_eq!(
        *f.events.borrow(),
        vec![
            OcrEvent::ResourceBusy(true),
            OcrEvent::Resources(Some(resources)),
            OcrEvent::ResourceBusy(false)
        ]
    );
    assert!(!f.dir.path().join("ocr").exists());
    f.frame(cx, |window, _| {
        let base = window.find("ocr-base-download");
        assert!(base.visible() && !base.disabled().unwrap_or(false));
        assert_eq!(window.find("ocr-korean-download").disabled(), Some(true));
        assert_eq!(window.find("ocr-korean-auto").disabled(), Some(true));
        assert_eq!(
            window.find("ocr-feedback").label(),
            Some("Install the base package first.")
        );
    });
    f.click("ocr-base-details", cx);
    f.click("ocr-korean-details", cx);
    cx.update(|cx| {
        Appearance::default()
            .with_language(Language::SimplifiedChinese)
            .with_mode(lexift_ui::Mode::Dark)
            .install(cx)
    });
    cx.run_until_parked();
    f.frame(cx, |window, _| {
        for id in [
            "ocr-enabled",
            "ocr-language",
            "ocr-korean-download",
            "ocr-base-details",
            "ocr-refresh",
        ] {
            let element = window.find(id);
            assert!(element.visible() && element.bounds().right() <= px(456.));
        }
        assert_eq!(window.find("ocr-language").label(), Some("识别语言"));
        assert_eq!(
            window.find("ocr-korean-status").label(),
            Some("韩文扩展 · 未安装")
        );
    });
    assert_eq!(f.events.borrow().len(), 3);
}

#[gpui_kit::test]
fn failed_preference_does_not_advance_the_saved_value_and_retry_is_targeted(
    cx: &mut TestAppContext,
) {
    let f = Fixture::open(cx, archives);
    f.events.borrow_mut().clear();
    f.click("ocr-enabled", cx);
    let change = OcrChange::Enabled(false);
    assert_eq!(*f.events.borrow(), vec![OcrEvent::Change(change)]);
    f.status(cx, |status| status.with_busy(Some(change)));
    f.frame(cx, |window, _| {
        assert_eq!(window.find("ocr-enabled").disabled(), Some(true));
        assert_eq!(window.find("ocr-enabled").checked(), Some(true));
    });
    f.status(cx, |status| status.with_busy(None).with_error(Some(change)));
    f.click("ocr-save-retry", cx);
    assert_eq!(*f.events.borrow(), vec![OcrEvent::Change(change); 2]);
    f.status(cx, |mut status| {
        status.enabled = false;
        status.with_error(None)
    });
    f.frame(cx, |window, _| {
        assert_eq!(window.find("ocr-enabled").checked(), Some(false));
        assert!(window.try_find("ocr-save-error").is_none());
    });
    f.click("ocr-language", cx);
    f.press("down", cx);
    f.press("enter", cx);
    assert_eq!(
        f.events.borrow().last(),
        Some(&OcrEvent::Change(OcrChange::Language(None)))
    );
}

#[gpui_kit::test]
fn capture_disables_package_mutation_and_consumes_an_old_approval(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, |path, status| {
        archives(path, status.with_capture_busy(true))
    });
    assert!(f.events.borrow().is_empty());
    f.status(cx, |s| s.with_capture_busy(false));
    f.click("ocr-base-download", cx);
    f.status(cx, |s| {
        s.with_archives(f.dir.path().join("other.zip"), f.dir.path().join("ko.zip"))
    });
    f.click("ocr-dialog-approve", cx);
    assert!(!f.dir.path().join("ocr").exists());
    assert_eq!(f.events.borrow().len(), 3);
    f.click("ocr-base-download", cx);
    f.status(cx, |s| s.with_capture_busy(true));
    f.click("ocr-dialog-approve", cx);
    assert_eq!(f.events.borrow().len(), 3);
    assert!(!f.dir.path().join("ocr").exists());
    f.frame(cx, |window, _| {
        assert_eq!(window.find("ocr-base-download").disabled(), Some(true));
        assert_eq!(window.find("ocr-refresh").disabled(), Some(true));
    });
    f.status(cx, |s| s.with_capture_busy(false));
    f.click("ocr-base-download", cx);
    f.frame(cx, |window, cx| {
        f.view.update(cx, |view, cx| view.left_page(window, cx))
    });
    f.click("ocr-dialog-approve", cx);
    assert!(!f.dir.path().join("ocr").exists());
    assert_eq!(f.events.borrow().len(), 3);
}

#[gpui_kit::test]
fn bad_zip_reports_integrity_with_an_explicit_retry_and_no_activation(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, |path, s| {
        std::fs::write(path.with_extension("base.zip"), b"truncated").unwrap();
        archives(path, s)
    });
    f.click("ocr-base-download", cx);
    f.press("enter", cx);
    assert_eq!(f.events.borrow().len(), 3);
    f.click("ocr-base-download", cx);
    f.click("ocr-dialog-approve", cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find("ocr-base-error").label(),
            Some("Package verification failed. Install it again.")
        );
        assert_eq!(
            window.find("ocr-base-download").label(),
            Some("Retry Base package")
        );
    });
    assert_eq!(f.events.borrow().len(), 6);
    assert_eq!(f.resources(cx).base.status, Status::Missing);
    assert_eq!(
        std::fs::read_dir(f.dir.path().join("ocr")).unwrap().count(),
        0
    );
    f.click("ocr-base-download", cx);
    f.press("escape", cx);
    assert_eq!(f.events.borrow().len(), 6);
}

#[gpui_kit::test]
fn damaged_installations_are_removed_only_after_explicit_scoped_confirmation(
    cx: &mut TestAppContext,
) {
    let f = Fixture::open(cx, |path, s| {
        for (pack, name) in [(Pack::Base, "det.onnx"), (Pack::Korean, "korean.txt")] {
            let folder = path.join(pack.version());
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(name), b"broken").unwrap();
        }
        std::fs::write(path.join("unrelated"), b"retained").unwrap();
        archives(path, s)
    });
    let root = f.dir.path().join("ocr");
    assert_eq!(f.resources(cx).base.status, Status::Damaged);
    f.click("ocr-korean-remove", cx);
    f.press("escape", cx);
    assert_eq!(f.resources(cx).korean.status, Status::Damaged);
    f.click("ocr-base-remove", cx);
    f.click("ocr-dialog-cancel", cx);
    assert!(root.join(Pack::Base.version()).exists());
    f.click("ocr-base-remove", cx);
    f.click("ocr-dialog-approve", cx);
    assert_eq!(f.resources(cx).base.status, Status::Missing);
    assert_eq!(f.resources(cx).korean.status, Status::Missing);
    assert_eq!(std::fs::read(root.join("unrelated")).unwrap(), b"retained");
}

#[gpui_kit::test]
fn pending_removal_requires_cleanup_before_new_acquisition(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, |path, s| {
        std::fs::create_dir_all(path).unwrap();
        std::fs::write(
            path.join("pending-removal"),
            b"LexiftNext.OCR/v1+korean-v1\n",
        )
        .unwrap();
        archives(path, s)
    });
    assert_eq!(f.resources(cx).base.status, Status::PendingRemoval);
    f.frame(cx, |window, _| {
        assert!(window.try_find("ocr-base-download").is_none());
        assert!(window.try_find("ocr-base-remove").is_none());
        assert_eq!(
            window.find("ocr-feedback").label(),
            Some("Restart Lexift Next to finish removal.")
        );
    });
    f.click("ocr-refresh", cx);
    assert_eq!(f.resources(cx).base.status, Status::Missing);
}

#[gpui_kit::test]
fn missing_korean_allows_turning_explicit_auto_off_but_not_on(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, |_, mut s| {
        s.korean_auto = true;
        s
    });
    f.events.borrow_mut().clear();
    f.click("ocr-korean-auto", cx);
    assert_eq!(
        *f.events.borrow(),
        vec![OcrEvent::Change(OcrChange::KoreanAuto(false))]
    );
    f.status(cx, |mut s| {
        s.korean_auto = false;
        s
    });
    f.frame(cx, |window, _| {
        assert_eq!(window.find("ocr-korean-auto").disabled(), Some(true));
        assert_eq!(window.find("ocr-base-download").disabled(), Some(true));
    });
}
