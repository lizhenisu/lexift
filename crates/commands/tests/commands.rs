use lexift_commands::{
    Catalog, Command, CommandId, InFlight, Intent, OPEN_GUIDE, OPEN_SETTINGS, QUIT,
    RegistrationError, Source, TOGGLE_THEME,
};

fn ids(catalog: &Catalog, query: &str, source: Source) -> Vec<CommandId> {
    catalog
        .search(query, source)
        .into_iter()
        .map(Command::id)
        .collect()
}

#[test]
fn only_wired_commands_are_visible_at_launch() {
    let catalog = Catalog::builtins();
    assert_eq!(
        ids(&catalog, "  ", Source::App),
        [OPEN_SETTINGS, TOGGLE_THEME, OPEN_GUIDE, QUIT]
    );
    for (id, key, icon, intent) in [
        (
            OPEN_SETTINGS,
            "app.settings",
            "settings",
            Intent::OpenWindow,
        ),
        (
            TOGGLE_THEME,
            "app.toggle-theme",
            "sun-moon",
            Intent::KeepPanel,
        ),
        (OPEN_GUIDE, "app.guide", "book-open", Intent::OpenWindow),
        (QUIT, "app.quit", "power", Intent::Quit),
    ] {
        let command = catalog.get(id).unwrap();
        assert_eq!(catalog.resolve(key), Some(id));
        assert_eq!(command.id().as_str(), key);
        assert_eq!(command.icon(), icon);
        assert_eq!(command.intent(), intent);
        assert!(command.shortcut().is_none());
        assert!(
            command
                .zh()
                .chars()
                .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
        );
        assert!(
            !command
                .en()
                .chars()
                .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
        );
        assert_eq!(command.zh().ends_with('…'), intent == Intent::OpenWindow);
        assert_eq!(command.en().ends_with('…'), intent == Intent::OpenWindow);
        for label in [command.zh(), command.en()] {
            assert_eq!(ids(&catalog, label, Source::App)[0], id);
        }
    }
}

#[test]
fn recent_ids_are_exact_keys_from_the_current_catalog_only() {
    let catalog = Catalog::builtins();
    let persisted = String::from("app.guide");
    let id = catalog.resolve(&persisted);
    drop(persisted);
    assert_eq!(id, Some(OPEN_GUIDE));
    for invalid in [
        "",
        "app.removed",
        "app.guide ",
        "APP.GUIDE",
        "guide",
        "使用指南",
    ] {
        assert!(catalog.resolve(invalid).is_none(), "{invalid}");
    }
}

#[test]
fn display_locale_never_restricts_search_terms() {
    let catalog = Catalog::builtins();
    for (id, queries) in [
        (
            OPEN_SETTINGS,
            ["设置", "SETTINGS", "  shezhi ", "sz", "preferences"],
        ),
        (TOGGLE_THEME, ["切换主题", "theme", "zhuti", "qhzt", "明暗"]),
        (
            OPEN_GUIDE,
            ["指南", "help", "shiyongzhinan", "syzn", "dksyzn"],
        ),
        (QUIT, ["退出", "exit", "tuichu", "tc", "quit"]),
    ] {
        for query in queries {
            assert_eq!(
                ids(&catalog, query, Source::App).first(),
                Some(&id),
                "{query}"
            );
        }
    }
    assert_eq!(ids(&catalog, "打开置", Source::App), [OPEN_SETTINGS]);
    assert!(ids(&catalog, "not in the command catalog", Source::App).is_empty());
    assert!(ids(&catalog, "app.settings", Source::App).is_empty());
}

#[test]
fn best_matching_alias_wins_once_with_stable_ties() {
    let mut catalog = Catalog::default();
    for (name, aliases) in [
        ("fuzzy", &["x b y", "x c y"][..]),
        ("substring", &["aXYb", "bXYc"]),
        ("first-prefix", &["XYcd", "XYab"]),
        ("second-prefix", &["XYcd", "x...y"]),
        ("exact", &["xyzz", "xy"]),
    ] {
        catalog
            .register(
                Command::new(
                    CommandId::new(name),
                    "测试",
                    "Test",
                    "check",
                    Intent::KeepPanel,
                )
                .with_aliases(aliases),
            )
            .unwrap();
    }
    let ordered: Vec<_> = ids(&catalog, "xy", Source::App)
        .into_iter()
        .map(CommandId::as_str)
        .collect();
    assert_eq!(
        ordered,
        [
            "exact",
            "first-prefix",
            "second-prefix",
            "substring",
            "fuzzy"
        ]
    );
}

#[test]
fn a_feature_registers_its_own_metadata_and_source_predicate() {
    let mut catalog = Catalog::builtins();
    let id = CommandId::new("test.inspect");
    let command = Command::new(id, "查看", "Inspect", "eye", Intent::KeepPanel)
        .with_shortcut("Ctrl+I")
        .when(|source| matches!(source, Source::Selection(_) | Source::ClipboardText(_)));
    catalog.register(command).unwrap();
    assert_eq!(catalog.get(id).unwrap().shortcut(), Some("Ctrl+I"));
    for source in [Source::Selection(34), Source::ClipboardText(9)] {
        assert_eq!(ids(&catalog, "", source), [id]);
        assert_eq!(ids(&catalog, "Inspect", source), [id]);
    }
    assert!(ids(&catalog, "", Source::ClipboardImage(9)).is_empty());
    assert!(ids(&catalog, "Inspect", Source::App).is_empty());
}

#[test]
fn registration_failure_does_not_replace_a_valid_command() {
    let mut catalog = Catalog::builtins();
    let before = ids(&catalog, "", Source::App);
    let command = |id| Command::new(id, "其他", "Other", "check", Intent::KeepPanel);
    assert_eq!(
        catalog.register(command(OPEN_SETTINGS)),
        Err(RegistrationError::DuplicateId)
    );
    for key in [
        "",
        "app.id ",
        "embedded\nnewline",
        "\0",
        "../escape",
        ".hidden",
        "主题",
        r"test\file",
    ] {
        assert_eq!(
            catalog.register(command(CommandId::new(key))),
            Err(RegistrationError::InvalidId)
        );
    }
    let id = CommandId::new("test.invalid");
    for incomplete in [
        Command::new(id, "", "Test", "check", Intent::KeepPanel),
        Command::new(id, "测试", " ", "check", Intent::KeepPanel),
        Command::new(id, "测试", "Test", "", Intent::KeepPanel),
        command(id).with_aliases(&[" "]),
        command(id).with_shortcut(""),
    ] {
        assert_eq!(
            catalog.register(incomplete),
            Err(RegistrationError::IncompleteMetadata)
        );
    }
    assert_eq!(ids(&catalog, "", Source::App), before);
    assert_eq!(
        catalog.get(OPEN_SETTINGS).unwrap().intent(),
        Intent::OpenWindow
    );
    assert!(catalog.get(id).is_none());
}

#[test]
fn stable_keys_have_a_bounded_portable_representation() {
    for key in ["app.example-id", "feature_2.Action", "8"] {
        assert!(CommandId::is_valid_key(key));
    }
    assert!(CommandId::is_valid_key(&"z".repeat(128)));
    assert!(!CommandId::is_valid_key(&"z".repeat(129)));
    assert!(!CommandId::is_valid_key("command\0suffix"));
}

#[test]
fn requests_are_owned_by_one_panel_instance_and_finish_only_once() {
    let mut original = InFlight::default();
    let first = original.begin(OPEN_SETTINGS, Source::App).unwrap();
    assert!(original.begin(OPEN_SETTINGS, Source::App).is_none());
    assert!(original.begin(QUIT, Source::App).is_none());
    let mut reopened = InFlight::default();
    let second = reopened.begin(OPEN_SETTINGS, Source::App).unwrap();
    assert_ne!(first, second);
    assert!(!reopened.finish(first));
    assert_eq!(reopened.pending(), Some(second));
    assert!(reopened.finish(second));
    assert!(!reopened.finish(second));
    assert!(original.finish(first));
}

#[test]
fn cancellation_and_retry_preserve_exact_source_and_ignore_old_results() {
    let mut owner = InFlight::default();
    let id = CommandId::new("test.inspect");
    let source = Source::ClipboardText(7);
    let initial = owner.begin(id, source).unwrap();
    assert_eq!(initial.id(), id);
    assert_eq!(initial.source(), source);
    assert_eq!(owner.cancel(), Some(initial));
    assert_eq!(owner.cancel(), None);
    let retry = owner.begin(id, source).unwrap();
    assert!(!owner.finish(initial));
    assert!(owner.finish(retry));
    let latest = owner.begin(id, Source::ClipboardText(8)).unwrap();
    assert!(!owner.finish(retry));
    assert_eq!(owner.pending().unwrap().source(), Source::ClipboardText(8));
    assert!(owner.finish(latest));
}
