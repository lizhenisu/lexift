use super::{KeyView, Page, ServiceEvent, ServiceSettings, TranslationServices};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Entity, TestAppContext, Window,
    base::Root,
    px, size,
    test::{TestEventExt, TestQueryExt, TestWindowExt},
};
use lexift_translation::{Config, Protocol, Provider, Store};
use lexift_ui::{Appearance, Language};
use std::{cell::Cell, rc::Rc};

mod reading;

struct Fixture {
    handle: AnyWindowHandle,
    view: Entity<ServiceSettings>,
    store: Store,
    dir: tempfile::TempDir,
    saved: Rc<Cell<usize>>,
}

impl Fixture {
    fn open(cx: &mut TestAppContext, width: f32, lang: Language) -> Self {
        Self::seed(cx, width, lang, |_| {})
    }
    fn seed(
        cx: &mut TestAppContext,
        width: f32,
        lang: Language,
        prepare: impl FnOnce(&Store),
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::isolated(dir.path().to_path_buf());
        prepare(&store);
        cx.update(|cx| {
            gpui_kit::init(cx);
            Appearance::default().with_language(lang).install(cx);
            cx.set_global(TranslationServices::new(store.clone()));
        });
        let mut view = None;
        let saved = Rc::new(Cell::new(0));
        let seen = saved.clone();
        let handle = cx.open_window(size(px(width), px(710.)), |window, cx| {
            let editor = cx.new(|cx| ServiceSettings::new(window, cx));
            view = Some(editor.clone());
            App::subscribe(cx, &editor, move |_, event, _| {
                let ServiceEvent::Saved(_) = event;
                seen.set(seen.get() + 1);
            })
            .detach();
            window.activate_window();
            Root::new(editor, window, cx)
        });
        cx.run_until_parked();
        let this = Self {
            handle: handle.into(),
            view: view.unwrap(),
            store,
            dir,
            saved,
        };
        this.frame(cx, |window, _| {
            assert!(window.find("service-deepl").visible())
        });
        this
    }

    fn frame(&self, cx: &mut TestAppContext, check: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.handle, |_, window, cx| {
            window.render_frame(cx);
            check(window, cx);
        })
        .unwrap();
    }

    fn click(&self, id: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| window.click(id.to_owned(), cx));
        cx.run_until_parked();
    }

    fn click_label(&self, label: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| {
            let at = window.find_by_label(label).bounds().center();
            window.pointer_down(at, gpui_kit::MouseButton::Left, cx);
            window.pointer_up(at, gpui_kit::MouseButton::Left, cx);
        });
        cx.run_until_parked();
    }

    fn input(&self, id: &str, value: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| {
            window.click(id.to_owned(), cx);
            window.press("secondary-a", cx);
            window.input(value, cx);
        });
        cx.run_until_parked();
    }

    fn saved(&self) -> Config {
        self.store.load().unwrap()
    }

    fn dirty(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| self.view.read(cx).has_draft(cx))
    }
}

#[gpui_kit::test]
fn save_receipts_cover_failed_persistence_retry_and_the_final_exit_lock(cx: &mut TestAppContext) {
    use super::SaveState;
    use lexift_translation::{Change, Error};
    let f = Fixture::open(cx, 610., Language::English);
    let received = Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = received.clone();
    cx.update(|cx| {
        App::subscribe(cx, &f.view, move |_, state: &SaveState, _| {
            seen.borrow_mut().push(*state);
        })
        .detach();
    });
    let blocked = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(f.dir.path().join("translation.lock"))
        .unwrap();
    blocked.try_lock().unwrap();
    let submit = |cx: &mut TestAppContext| {
        f.frame(cx, |window, cx| {
            f.view.update(cx, |view, cx| {
                view.save(Change::Enabled(Provider::Ollama, false), window, cx);
                let SaveState::Writing(serial) = view.save_state() else {
                    panic!("save must be visible before returning to the dispatcher");
                };
                view.save(Change::Enabled(Provider::DeepL, false), window, cx);
                view.left_page(window, cx);
                assert!(view.is_saving());
                assert_eq!(view.save_state(), SaveState::Writing(serial));
            });
        });
        cx.run_until_parked();
    };
    submit(cx);
    assert_eq!(received.borrow().len(), 1);
    let SaveState::Failed(first, Error::Busy) = received.borrow()[0] else {
        panic!("one failed receipt expected");
    };
    assert_eq!(f.saved.get(), 0);
    drop(blocked);
    submit(cx);
    let receipt = cx.update(|cx| f.view.read(cx).save_state());
    assert!(matches!(receipt, SaveState::Committed(second) if second != first));
    assert_eq!(received.borrow().len(), 2);
    assert_eq!(f.saved.get(), 1);
    assert!(!f.saved().enabled(Provider::Ollama));
    f.frame(cx, |window, cx| {
        f.view.update(cx, |view, cx| {
            view.lock_exit(true, cx);
            view.save(Change::Enabled(Provider::DeepL, false), window, cx);
            assert_eq!(view.save_state(), receipt);
            view.lock_exit(false, cx);
        });
    });
    cx.run_until_parked();
    assert!(f.saved().enabled(Provider::DeepL));
    assert_eq!(received.borrow().len(), 2);
    assert_eq!(f.saved.get(), 1);
}

#[gpui_kit::test]
fn overview_switch_persists_without_opening_a_connection(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, 456., Language::English);
    f.frame(cx, |window, _| {
        let left = window.find("services-source").bounds();
        let right = window.find("services-target").bounds();
        assert!(left.right() <= right.left());
        assert_eq!(left.top(), right.top());
        assert!(right.right() <= px(456.));
        for id in [
            "service-deepl",
            "service-ollama",
            "service-lmstudio",
            "service-deepseek",
        ] {
            let row = window.find(id);
            assert!(row.visible() && row.bounds().right() <= px(456.));
        }
    });
    f.click("service-enable-ollama", cx);
    assert!(!f.saved().enabled(Provider::Ollama));
    assert!(f.saved().enabled(Provider::DeepL));
    assert_eq!(f.saved.get(), 1);
    f.click("service-enable-ollama", cx);
    assert!(f.saved().enabled(Provider::Ollama));
    assert_eq!(f.saved.get(), 2);
    f.click("services-select", cx);
    f.frame(cx, |window, _| {
        assert!(window.find("services-model-search").visible())
    });
    assert_eq!(f.saved.get(), 2);
    f.click("services-back", cx);
    assert!(!f.dirty(cx));
}

#[gpui_kit::test]
fn credential_is_masked_saved_only_on_commit_and_never_in_toml(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, 456., Language::SimplifiedChinese);
    f.click("service-deepl", cx);
    f.click("service-key-edit", cx);
    f.input("service-key-input", "synthetic-key-47", cx);
    f.frame(cx, |window, _| {
        let key = window.find("service-key-input");
        assert!(key.focused().unwrap_or_default());
        assert!(key.value().is_none());
    });
    assert!(f.dirty(cx));
    assert!(!f.saved().has_key(Provider::DeepL));
    f.click("service-key-save", cx);
    let saved = f.saved();
    assert!(saved.has_key(Provider::DeepL));
    assert!(
        f.store
            .secret(&saved, Provider::DeepL)
            .unwrap()
            .unwrap()
            .expose()
            == b"synthetic-key-47"
    );
    assert!(
        !std::fs::read_to_string(f.dir.path().join("translation.toml"))
            .unwrap()
            .contains("synthetic-key-47")
    );
    f.click("service-key-reveal", cx);
    cx.update(|cx| assert!(matches!(f.view.read(cx).credential, KeyView::Revealed(_))));
    f.click("service-key-reveal", cx);
    f.click("service-key-copy", cx);
    cx.update(|cx| {
        let service = cx.global::<TranslationServices>();
        assert!(
            service
                .isolated_copy
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|secret| secret.expose() == b"synthetic-key-47")
        );
    });
    f.click("service-key-delete", cx);
    f.frame(cx, |window, cx| window.press("escape", cx));
    cx.run_until_parked();
    assert!(f.saved().has_key(Provider::DeepL));
    assert_eq!(f.saved.get(), 1);
}

#[gpui_kit::test]
fn connection_changes_stay_in_the_form_until_applied(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, 624., Language::English);
    f.click("service-ollama", cx);
    let provider = Provider::Ollama;
    let original = provider.default_address();
    f.input("service-url", "invalid", cx);
    assert!(f.dirty(cx));
    f.click("service-apply", cx);
    f.frame(cx, |window, _| {
        assert!(window.find("services-feedback").visible());
        assert_eq!(window.find("service-url").value(), Some("invalid"));
    });
    assert_eq!(f.saved().draft(provider).current().base_url, original);
    f.click("service-cancel", cx);
    assert!(!f.dirty(cx));
    f.input("service-url", "http://127.0.0.1:14531", cx);
    f.click("service-add-header", cx);
    f.input("service-header-native-1-name", "x-demo", cx);
    f.input("service-header-native-1-value", "controlled-header-47", cx);
    f.click("service-apply", cx);
    let draft = f.saved().draft(provider);
    assert_eq!(draft.current().headers.len(), 1);
    assert_eq!(draft.current().base_url, "http://127.0.0.1:14531");
    assert!(
        !std::fs::read_to_string(f.dir.path().join("translation.toml"))
            .unwrap()
            .contains("controlled-header-47")
    );
    assert_eq!(f.saved.get(), 1);
    assert!(!f.dirty(cx));
    f.click("services-back", cx);
    cx.update(|cx| assert_eq!(f.view.read(cx).page, Page::Overview));
}

#[gpui_kit::test]
fn empty_model_view_does_not_send_a_request(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, 456., Language::English);
    f.click("service-lmstudio", cx);
    f.frame(cx, |window, cx| {
        let tab = window.find_by_label("Models").bounds().center();
        assert!(tab.x > px(0.));
        gpui_kit::test::TestEventExt::pointer_down(window, tab, gpui_kit::MouseButton::Left, cx);
        gpui_kit::test::TestEventExt::pointer_up(window, tab, gpui_kit::MouseButton::Left, cx);
    });
    cx.run_until_parked();
    f.frame(cx, |window, _| {
        assert_eq!(window.find("service-model-batch").disabled(), Some(true));
        assert!(window.find("service-model-sync").visible());
    });
    assert_eq!(f.saved.get(), 0);
}

#[gpui_kit::test]
fn prompt_requires_placeholder_can_undo_and_never_saves_on_reset(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, 456., Language::English);
    f.click("services-prompt", cx);
    f.click_label("Translation prompt", cx);
    f.frame(cx, |window, cx| {
        window.press("secondary-a", cx);
        window.input("Missing", cx);
    });
    cx.run_until_parked();
    f.frame(cx, |window, _| {
        assert_eq!(window.find("services-prompt-apply").disabled(), Some(true))
    });
    f.click("services-prompt-reset", cx);
    assert!(!f.dirty(cx));
    f.click("services-prompt-reset", cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find_by_label("Translation prompt").value(),
            Some("Missing")
        )
    });
    assert_eq!(f.saved.get(), 0);
    f.click_label("Translation prompt", cx);
    f.frame(cx, |window, cx| {
        window.press("secondary-a", cx);
        window.input("Translate {target_language}", cx);
    });
    cx.run_until_parked();
    f.click("services-prompt-apply", cx);
    assert_eq!(f.saved().prompt, "Translate {target_language}");
    assert!(!f.dirty(cx));
    assert_eq!(f.saved.get(), 1);
}

#[gpui_kit::test]
fn changing_pages_discards_secret_inputs_and_resets_search(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, 456., Language::English);
    f.click("service-ollama", cx);
    f.click("service-key-edit", cx);
    f.input("service-key-input", "local-sample", cx);
    assert!(f.dirty(cx));
    f.click("service-url", cx);
    assert!(!f.dirty(cx));
    assert!(!f.saved().has_key(Provider::Ollama));
    f.click_label("Models", cx);
    f.input("services-model-search", "something", cx);
    f.frame(cx, |window, cx| {
        f.view.update(cx, |view, cx| view.left_page(window, cx))
    });
    f.frame(cx, |window, _| {
        assert_eq!(window.find("services-model-search").value(), Some(""))
    });
    assert_eq!(f.saved.get(), 0);
}

#[gpui_kit::test]
fn failed_connection_save_keeps_exact_input_until_discard(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, 456., Language::English);
    f.click("service-ollama", cx);
    f.input("service-url", "http://127.0.0.1:45678", cx);
    let external = f
        .store
        .save(
            &f.saved(),
            &lexift_translation::Change::Enabled(Provider::DeepSeek, false),
        )
        .unwrap();
    f.click("service-apply", cx);
    f.frame(cx, |window, _| {
        assert!(window.find("services-retry").visible());
        assert_eq!(
            window.find("service-url").value(),
            Some("http://127.0.0.1:45678")
        );
    });
    assert!(f.dirty(cx));
    assert_eq!(f.saved(), external);
    f.frame(cx, |window, cx| {
        f.view.update(cx, |view, cx| view.discard(window, cx))
    });
    assert!(!f.dirty(cx));
    assert_eq!(f.saved.get(), 0);
}

fn seed_models(store: &Store) {
    seed_provider(store, Provider::LmStudio);
}

fn catalog_server<const N: usize>(
    replies: [(&'static str, &'static str); N],
) -> (String, std::thread::JoinHandle<()>) {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let server = std::thread::spawn(move || {
        for (path, body) in replies {
            let since = Instant::now();
            let (mut socket, _) = loop {
                if let Ok(conn) = listener.accept() {
                    break conn;
                }
                assert!(since.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(10));
            };
            // On Windows accept can inherit the listener's nonblocking mode.
            // A bounded blocking read must also work before the first byte arrives.
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = vec![];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let mut part = [0; 1024];
                let len = socket.read(&mut part).unwrap();
                assert!(len > 0 && request.len() < 8192);
                request.extend_from_slice(&part[..len]);
            }
            assert!(request.starts_with(format!("GET {path} ").as_bytes()));
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    (base, server)
}

fn discover_at(store: &Store, p: Provider, protocol: Protocol, base: &str) -> Config {
    use lexift_translation::{Cancel, Change, Client};
    let mut cfg = store.load().unwrap();
    if p == Provider::DeepSeek {
        let key = lexift_translation::Secret::new(b"controlled".to_vec()).unwrap();
        cfg = store
            .save(&cfg, &Change::SetKey(p, std::sync::Arc::new(key)))
            .unwrap();
    }
    let mut draft = cfg.draft(p);
    draft.protocol = protocol;
    draft.current_mut().base_url = base.into();
    cfg = store
        .save(&cfg, &Change::Connection(draft.clone()))
        .unwrap();
    let endpoint = store.prepare_connection(&cfg, &draft).unwrap();
    let discovered = Client::new()
        .unwrap()
        .discover(&endpoint, &Cancel::new())
        .unwrap();
    store.save(&cfg, &Change::Catalog(discovered)).unwrap()
}

fn seed_provider(store: &Store, p: Provider) {
    use lexift_translation::Change;
    let reply = if p == Provider::DeepSeek {
        ("/models", r#"{"data":[{"id":"one"},{"id":"two"}]}"#)
    } else {
        (
            "/api/v1/models",
            r#"{"models":[{"key":"one","type":"llm"},{"key":"two","type":"llm"},{"key":"embedding","type":"embedding"}]}"#,
        )
    };
    let (base, server) = catalog_server([reply]);
    let mut cfg = discover_at(store, p, Protocol::Native, &base);
    server.join().unwrap();
    for name in ["one", "two"] {
        cfg = store
            .save(&cfg, &Change::ModelEnabled(p, name.into(), true))
            .unwrap();
    }
}

const REASONING_MODEL: (&str, &str) = (
    "/api/v1/models",
    r#"{"models":[{"key":"one","type":"llm","capabilities":{"reasoning":{"allowed_options":["off","high"]}}}]}"#,
);

fn seed_high(store: &Store, base: &str) {
    use lexift_translation::{Change, Parameters};
    let p = Provider::LmStudio;
    let cfg = discover_at(store, p, Protocol::Native, base);
    let cfg = store
        .save(&cfg, &Change::ModelEnabled(p, "one".into(), true))
        .unwrap();
    let parameters = Parameters {
        reasoning: "high".into(),
        temperature: Some(37),
        top_p: Some(93),
    };
    store
        .save(&cfg, &Change::Options(p, "one".into(), parameters, true))
        .unwrap();
}

#[gpui_kit::test]
fn switching_to_responses_can_repair_a_saved_mode_only_on_apply(cx: &mut TestAppContext) {
    use lexift_translation::Change;
    let p = Provider::LmStudio;
    let (base, server) = catalog_server([
        REASONING_MODEL,
        (
            "/models",
            r#"{"data":[{"id":"one","type":"llm","capabilities":{"reasoning":{"allowed_options":["high"]}}}]}"#,
        ),
    ]);
    let f = Fixture::seed(cx, 456., Language::English, |store| {
        seed_high(store, &base);
        let cfg = discover_at(store, p, Protocol::Responses, &base);
        assert!(!cfg.model(p, "one").unwrap().enabled);
        store
            .save(&cfg, &Change::ModelEnabled(p, "one".into(), true))
            .unwrap();
    });
    server.join().unwrap();
    let original = f.saved();
    let one = original.model(p, "one").unwrap();
    assert!(one.model.reasoning.is_empty());
    assert_eq!(one.parameters.reasoning, "high");
    assert!(one.parameters.validate(p, &one.model).is_err());
    f.click("service-lmstudio", cx);
    f.click_label("Models", cx);
    f.click("service-model-lmstudio-one-options", cx);
    assert!(f.dirty(cx));
    f.frame(cx, |window, _| {
        let hint = window.find("model-reasoning-unavailable");
        assert_eq!(
            hint.label(),
            Some(super::Label::ReasoningUnavailable.text(Language::English))
        );
        assert!(hint.bounds().right() <= px(456.));
        assert!(
            !window
                .find("model-options-apply")
                .disabled()
                .unwrap_or(false)
        );
    });
    f.click("model-options-cancel", cx);
    assert!(!f.dirty(cx));
    assert!(f.saved() == original);
    assert_eq!(f.saved.get(), 0);
    f.click("service-model-lmstudio-one-options", cx);
    f.click("model-options-apply", cx);
    let saved = f.saved();
    let updated = saved.model(p, "one").unwrap();
    let mut expected = one.parameters.clone();
    expected.reasoning = "off".into();
    assert_eq!(updated.parameters, expected);
    assert!(updated.streaming);
    updated.parameters.validate(p, &updated.model).unwrap();
    assert_eq!(f.saved.get(), 1);
    assert!(!f.dirty(cx));
}

#[gpui_kit::test]
fn catalog_refresh_reconciles_the_retained_draft_before_reopening(cx: &mut TestAppContext) {
    let (base, server) = catalog_server([
        REASONING_MODEL,
        (
            "/api/v1/models",
            r#"{"models":[{"key":"one","type":"llm","capabilities":{"reasoning":{"allowed_options":["low","off"]}}}]}"#,
        ),
    ]);
    let f = Fixture::seed(cx, 456., Language::English, |store| seed_high(store, &base));
    f.click("service-lmstudio", cx);
    f.click_label("Models", cx);
    f.click("service-model-lmstudio-one-options", cx);
    assert!(!f.dirty(cx));
    f.click("model-stream", cx);
    f.input("model-temperature", "0.62", cx);
    f.click("services-back", cx);
    assert!(f.dirty(cx));
    f.click("service-model-sync", cx);
    server.join().unwrap();
    let synced = f.saved();
    let model = synced.model(Provider::LmStudio, "one").unwrap();
    assert_eq!(model.model.reasoning, ["low", "off"]);
    assert_eq!(model.parameters.reasoning, "high");
    assert_eq!(model.parameters.temperature, Some(37));
    assert!(model.streaming);
    f.click("service-model-lmstudio-one-options", cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("model-temperature").value(), Some("0.62"));
    });
    assert!(f.saved() == synced);
    f.click("model-options-apply", cx);
    let saved = f.saved();
    let updated = saved.model(Provider::LmStudio, "one").unwrap();
    assert_eq!(updated.parameters.reasoning, "off");
    assert_eq!(updated.parameters.temperature, Some(62));
    assert_eq!(updated.parameters.top_p, Some(93));
    assert!(!updated.streaming);
    assert_eq!(f.saved.get(), 2);
    assert!(!f.dirty(cx));
}

#[gpui_kit::test]
fn model_choice_rechecks_missing_credentials_without_contacting_a_provider(
    cx: &mut TestAppContext,
) {
    let f = Fixture::seed(cx, 456., Language::English, |store| {
        seed_provider(store, Provider::DeepSeek)
    });
    f.click("services-select", cx);
    f.frame(cx, |window, _| {
        assert!(
            !window
                .find("services-choose-deepseek-one")
                .disabled()
                .unwrap_or(false)
        )
    });
    f.click("services-back", cx);
    f.click("service-deepseek", cx);
    f.click("service-key-delete", cx);
    f.click("service-dialog-approve", cx);
    f.click("services-back", cx);
    f.click("services-select", cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find("services-choose-deepseek-one").disabled(),
            Some(true)
        )
    });
    assert_eq!(f.saved.get(), 1);
    assert_eq!(f.saved().provider, Provider::DeepL);
}

#[gpui_kit::test]
fn enabled_model_options_stay_isolated_and_selection_is_an_explicit_save(cx: &mut TestAppContext) {
    let f = Fixture::seed(cx, 456., Language::English, seed_models);
    f.click("service-lmstudio", cx);
    f.click_label("Models", cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window
                .find("service-model-lmstudio-embedding-enable")
                .disabled(),
            Some(true)
        );
    });
    f.click("service-model-lmstudio-one-options", cx);
    f.click("model-stream", cx);
    f.frame(cx, |window, _| {
        for name in ["model-temperature", "model-top-p"] {
            assert_eq!(window.find(name).disabled(), Some(true));
        }
    });
    f.click("model-temperature-default", cx);
    f.input("model-temperature", "1.01", cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("model-options-apply").disabled(), Some(true))
    });
    f.input("model-temperature", "0.37", cx);
    f.click("services-back", cx);
    assert!(f.dirty(cx));
    f.click("service-model-lmstudio-two-options", cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find("model-temperature-default").checked(),
            Some(true)
        )
    });
    f.click("model-options-cancel", cx);
    f.click("service-model-lmstudio-one-options", cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("model-temperature").value(), Some("0.37"))
    });
    f.click("model-options-apply", cx);
    let saved = f.saved();
    let one = saved.model(Provider::LmStudio, "one").unwrap();
    assert_eq!(one.parameters.temperature, Some(37));
    assert!(!one.streaming);
    assert!(saved.model(Provider::LmStudio, "two").unwrap().streaming);
    assert_eq!(saved.provider, Provider::DeepL);
    f.click("services-back", cx);
    f.click("services-select", cx);
    f.click("services-choose-lmstudio-one", cx);
    let saved = f.saved();
    assert_eq!(saved.provider, Provider::LmStudio);
    assert_eq!(saved.selected(saved.provider), Some("one"));
    assert_eq!(f.saved.get(), 2);
}

#[gpui_kit::test]
fn escape_dismisses_just_the_active_editor_and_never_persists_it(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, 456., Language::English);
    f.click("service-deepl", cx);
    f.click("service-key-edit", cx);
    f.input("service-key-input", "ephemeral", cx);
    f.frame(cx, |window, cx| window.press("escape", cx));
    cx.run_until_parked();
    f.frame(cx, |window, _| {
        assert!(window.try_find("service-key-input").is_none());
        assert!(window.find("service-key-edit").visible());
    });
    assert!(!f.dirty(cx));
    f.click("services-back", cx);
    f.click("services-prompt", cx);
    f.click_label("Translation prompt", cx);
    f.frame(cx, |window, cx| {
        window.press("secondary-a", cx);
        window.input("Not saved", cx);
        window.press("escape", cx);
    });
    cx.run_until_parked();
    f.frame(cx, |window, _| {
        assert!(window.find("service-deepl").visible())
    });
    assert!(!f.dirty(cx));
    assert_eq!(f.saved.get(), 0);
}

#[gpui_kit::test]
fn header_validation_and_duplicate_rows_do_not_coerce_the_draft(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, 624., Language::English);
    f.click("service-ollama", cx);
    f.click("service-add-header", cx);
    f.input("service-header-native-1-name", "x-label", cx);
    f.input("service-header-native-1-value", "sample-one", cx);
    f.click("service-add-header", cx);
    f.input("service-header-native-2-name", "X-label", cx);
    f.input("service-header-native-2-value", "sample-two", cx);
    f.click("service-apply", cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find("services-feedback").label(),
            Some(lexift_translation::Error::DuplicateHeader.en())
        );
        assert!(
            window
                .find("service-header-native-1-value")
                .value()
                .is_none()
        );
    });
    f.click("service-header-native-1-remove", cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find("service-header-native-2-name").value(),
            Some("X-label")
        )
    });
    f.click("service-apply", cx);
    assert_eq!(f.saved.get(), 1);
    let saved = f.saved().draft(Provider::Ollama);
    assert_eq!(saved.current().headers[0].name, "X-label");
}

#[gpui_kit::test]
fn keyboard_language_change_saves_one_revision_and_other_service_is_unchanged(
    cx: &mut TestAppContext,
) {
    let f = Fixture::open(cx, 456., Language::English);
    f.click("services-source", cx);
    f.frame(cx, |window, cx| {
        window.press("down", cx);
        window.press("enter", cx);
    });
    cx.run_until_parked();
    let config = f.saved();
    assert_eq!(config.source, lexift_translation::SourceLanguage::English);
    assert_eq!(
        config.target,
        lexift_translation::TargetLanguage::SimplifiedChinese
    );
    assert_eq!(config.provider, Provider::DeepL);
    assert_eq!(f.saved.get(), 1);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("services-source").focused(), Some(true))
    });
    cx.update(|cx| {
        Appearance::default()
            .with_language(Language::SimplifiedChinese)
            .install(cx)
    });
    cx.run_until_parked();
    f.frame(cx, |window, _| {
        assert_eq!(window.find("services-source").label(), Some("原文语言"))
    });
    assert_eq!(f.saved.get(), 1);
}

#[gpui_kit::test]
fn enter_on_fresh_key_deletion_prompt_preserves_the_credential(cx: &mut TestAppContext) {
    let f = Fixture::seed(cx, 456., Language::English, |store| {
        let key = lexift_translation::Secret::new(b"controlled".to_vec()).unwrap();
        store
            .save(
                &store.load().unwrap(),
                &lexift_translation::Change::SetKey(Provider::DeepL, std::sync::Arc::new(key)),
            )
            .unwrap();
    });
    f.click("service-deepl", cx);
    f.click("service-key-delete", cx);
    f.frame(cx, |window, cx| window.press("enter", cx));
    cx.run_until_parked();
    assert!(f.saved().has_key(Provider::DeepL));
    assert_eq!(f.saved.get(), 0);
    f.click("service-key-delete", cx);
    f.click("service-dialog-cancel", cx);
    assert!(f.saved().has_key(Provider::DeepL));
    f.click("service-key-delete", cx);
    for _ in 0..3 {
        let mut focused = false;
        f.frame(cx, |window, cx| {
            focused = window.find("service-dialog-approve").focused() == Some(true);
            if !focused {
                window.press("tab", cx);
            }
        });
        cx.run_until_parked();
        if focused {
            break;
        }
    }
    f.frame(cx, |window, cx| {
        assert_eq!(window.find("service-dialog-approve").focused(), Some(true));
        window.press("enter", cx);
    });
    cx.run_until_parked();
    assert!(!f.saved().has_key(Provider::DeepL));
    assert_eq!(f.saved.get(), 1);
}

#[gpui_kit::test]
fn no_global_never_falls_back_to_the_system_store(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default().install(cx);
    });
    let window = cx.open_window(size(px(456.), px(340.)), |window, cx| {
        let editor = cx.new(|cx| ServiceSettings::new(window, cx));
        Root::new(editor, window, cx)
    });
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("services-feedback").label(),
            Some("Translation settings are unavailable.")
        );
        assert!(window.try_find("service-deepl").is_none());
        assert!(window.try_find("services-retry").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn protocols_keep_separate_drafts_and_enabled_state(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, 456., Language::English);
    f.click("service-ollama", cx);
    let choose = |id: &str, key: &str, cx: &mut TestAppContext| {
        f.click(id, cx);
        f.frame(cx, |window, cx| {
            window.press(key, cx);
            window.press("enter", cx);
        });
        cx.run_until_parked();
    };
    f.input("service-url", "http://127.0.0.1:12541", cx);
    choose("service-protocol", "down", cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find("service-url").value(),
            Some("http://127.0.0.1:11434/v1")
        )
    });
    f.input("service-url", "http://127.0.0.1:12542/v1", cx);
    choose("service-auth", "down", cx);
    choose("service-protocol", "down", cx);
    f.input("service-url", "http://127.0.0.1:12543/v1", cx);
    choose("service-protocol", "up", cx);
    choose("service-protocol", "up", cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find("service-url").value(),
            Some("http://127.0.0.1:12541")
        )
    });
    f.click("service-enable-ollama", cx);
    assert!(!f.saved().enabled(Provider::Ollama));
    f.frame(cx, |window, _| {
        assert_eq!(window.find("service-check").disabled(), Some(true))
    });
    assert_eq!(
        f.saved().draft(Provider::Ollama).current().base_url,
        Provider::Ollama.default_address()
    );
    f.click("service-enable-ollama", cx);
    f.click("service-apply", cx);
    let draft = f.saved().draft(Provider::Ollama);
    assert_eq!(draft.current().base_url, "http://127.0.0.1:12541");
    assert_eq!(draft.profiles[1].base_url, "http://127.0.0.1:12542/v1");
    assert_eq!(
        draft.profiles[1].authentication,
        super::Authentication::Headers
    );
    assert_eq!(draft.profiles[2].base_url, "http://127.0.0.1:12543/v1");
    assert_eq!(f.saved.get(), 3);
}

#[gpui_kit::test]
fn discarding_connection_requires_explicit_approval(cx: &mut TestAppContext) {
    let f = Fixture::open(cx, 456., Language::English);
    f.click("service-ollama", cx);
    f.input("service-url", "http://127.0.0.1:12345", cx);
    f.click("services-back", cx);
    f.frame(cx, |window, cx| window.press("enter", cx));
    cx.run_until_parked();
    assert!(f.dirty(cx));
    f.click("services-back", cx);
    f.click("service-dialog-approve", cx);
    assert!(!f.dirty(cx));
    assert_eq!(f.saved.get(), 0);
    f.frame(cx, |window, _| {
        assert!(window.find("service-ollama").visible())
    });
}

#[gpui_kit::test]
fn options_escape_cancels_and_disabled_models_remember_committed_values(cx: &mut TestAppContext) {
    let f = Fixture::seed(cx, 456., Language::English, seed_models);
    f.click("service-lmstudio", cx);
    f.click_label("Models", cx);
    f.click("service-model-lmstudio-one-options", cx);
    f.click("model-temperature-default", cx);
    f.input("model-temperature", "0.62", cx);
    f.frame(cx, |window, cx| window.press("escape", cx));
    cx.run_until_parked();
    assert!(!f.dirty(cx));
    assert_eq!(f.saved.get(), 0);
    f.click("service-model-lmstudio-one-options", cx);
    f.click("model-temperature-default", cx);
    f.input("model-temperature", "0.72", cx);
    f.click("model-options-apply", cx);
    f.click("service-model-lmstudio-one-enable", cx);
    assert!(!f.saved().model(Provider::LmStudio, "one").unwrap().enabled);
    f.click("service-model-lmstudio-one-enable", cx);
    let saved = f.saved();
    let model = saved.model(Provider::LmStudio, "one").unwrap();
    assert!(model.enabled);
    assert_eq!(model.parameters.temperature, Some(72));
    assert_eq!(f.saved.get(), 3);
}

#[gpui_kit::test]
fn explicit_environment_choice_survives_key_deletion_without_loading_system_values(
    cx: &mut TestAppContext,
) {
    let f = Fixture::open(cx, 456., Language::English);
    f.click("service-deepseek", cx);
    for locale in [Language::English, Language::SimplifiedChinese] {
        cx.update(|cx| Appearance::default().with_language(locale).install(cx));
        cx.run_until_parked();
        f.frame(cx, |window, _| {
            let hint = window.find("service-environment-hint");
            assert!(
                hint.label()
                    .is_some_and(|label| label.contains(lexift_translation::DEEPSEEK_KEY_ENV)
                        && !label.contains("{variable}"))
            );
            assert!(hint.bounds().right() <= px(456.));
        });
    }
    assert!(!f.saved().use_deepseek_environment);
    f.click("service-environment", cx);
    f.click("service-key-edit", cx);
    f.input("service-key-input", "controlled", cx);
    f.click("service-key-save", cx);
    assert!(f.saved().has_key(Provider::DeepSeek));
    f.click("service-key-delete", cx);
    f.click("service-dialog-approve", cx);
    let saved = f.saved();
    assert!(!saved.has_key(Provider::DeepSeek));
    assert!(saved.use_deepseek_environment);
    assert_eq!(f.saved.get(), 3);
}
