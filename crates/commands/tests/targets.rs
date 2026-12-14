use lexift_commands::{
    Catalog, Command, CommandId, InFlight, Intent, OPEN_GUIDE, OPEN_SETTINGS, QUIT, Source,
    TOGGLE_THEME, Target, TargetList,
};

const PLAIN: CommandId = CommandId::new("fixture.plain");
const COUNT: CommandId = CommandId::new("fixture.count");
const TRIM: CommandId = CommandId::new("fixture.trim");
const SAVE: CommandId = CommandId::new("fixture.save");
const GET: CommandId = CommandId::new("fixture.get");

const SELECTION: Source = Source::Selection(44);
const IMAGE: Source = Source::ClipboardImage(71);
const TEXT: Source = Source::ClipboardText(71);
const FETCH: Source = Source::SelectionRequest(44);
const APP: Source = Source::App;

fn target(id: CommandId, source: Source) -> Target {
    Target::new(id, source)
}

// These are test-only metadata. The owner explicitly registers each feature.
fn fixture() -> Catalog {
    let mut catalog = Catalog::builtins();
    for command in [
        Command::new(PLAIN, "复制", "Copy", "copy", Intent::KeepPanel)
            .with_aliases(&["复制", "copy", "fuzhi", "fz", "fz"])
            .when(|s| matches!(s, Source::Selection(_) | Source::ClipboardText(_))),
        Command::new(COUNT, "统计字数", "Count", "hash", Intent::KeepPanel)
            .when(|s| matches!(s, Source::Selection(_))),
        Command::new(TRIM, "去除空白", "Trim", "scissors", Intent::KeepPanel)
            .when(|s| matches!(s, Source::ClipboardText(_))),
        Command::new(
            SAVE,
            "另存为 PNG…",
            "Save PNG…",
            "image",
            Intent::OpenWindow,
        )
        .when(|s| matches!(s, Source::ClipboardImage(_))),
        Command::new(
            GET,
            "获取选中文字",
            "Get selection",
            "text",
            Intent::KeepPanel,
        )
        .with_aliases(&["hqxzwz"])
        .when(|s| matches!(s, Source::SelectionRequest(_))),
    ] {
        catalog.register(command).unwrap();
    }
    catalog
}

#[test]
fn blank_query_groups_by_input_then_recent_and_keeps_quit_last_in_app() {
    let catalog = fixture();
    let sources = [APP, IMAGE, APP, TEXT, SELECTION, TEXT, FETCH];
    let recent = [QUIT, OPEN_GUIDE, TRIM, COUNT, TOGGLE_THEME, OPEN_GUIDE, GET];
    let items = catalog.search_targets(" 　", &sources, Some(APP), &recent);
    assert_eq!(
        items,
        [
            target(COUNT, SELECTION),
            target(PLAIN, SELECTION),
            target(TRIM, TEXT),
            target(PLAIN, TEXT),
            target(SAVE, IMAGE),
            target(OPEN_GUIDE, APP),
            target(TOGGLE_THEME, APP),
            target(OPEN_SETTINGS, APP),
            target(QUIT, APP),
        ]
    );
    assert_eq!(
        TargetList::new(items, "").selected(),
        Some(target(COUNT, SELECTION))
    );
    assert!(catalog.search_targets("", &[], None, &recent).is_empty());
    assert_eq!(
        catalog.search_targets("", &[IMAGE], Some(FETCH), &recent),
        [target(SAVE, IMAGE)]
    );
}

#[test]
fn requesting_selection_requires_explicit_choice_and_is_hidden_for_a_live_selection() {
    let catalog = fixture();
    let search = |query: &str, sources: &[Source]| {
        catalog.search_targets(query, sources, Some(FETCH), &[GET, QUIT])
    };
    let all = search("", &[FETCH, APP, TEXT]);
    assert_eq!(all.first(), Some(&target(PLAIN, TEXT)));
    assert_eq!(all.last(), Some(&target(GET, FETCH)));
    assert_eq!(all[all.len() - 2], target(QUIT, APP));
    assert!(search("获取", &[FETCH, SELECTION]).is_empty());
    let mut list = TargetList::new(search("", &[FETCH]), "");
    assert_eq!(list.selected(), None);
    list.step(1);
    assert_eq!(list.selected(), Some(target(GET, FETCH)));
    list.replace(search("hqxzwz", &[FETCH]), "hqxzwz", false);
    assert_eq!(list.selected(), Some(target(GET, FETCH)));
    list.replace(search("", &[SELECTION]), "", true);
    assert_eq!(list.selected(), None);
    assert!(list.selection_invalidated());
}

#[test]
fn blank_search_never_picks_an_unsafe_default_but_direct_search_can() {
    let quit = target(QUIT, APP);
    let fetch = target(GET, FETCH);
    let mut list = TargetList::new(vec![quit, fetch], " \n");
    assert_eq!(list.selected(), None);
    assert!(!list.selection_invalidated());
    list.replace(vec![quit, fetch, target(OPEN_SETTINGS, APP)], "", true);
    assert_eq!(list.selected(), Some(target(OPEN_SETTINGS, APP)));
    list.replace(vec![quit], "quit", false);
    assert_eq!(list.selected(), Some(quit));
    list.replace(vec![quit], "", false);
    assert_eq!(list.selected(), None);
    list.step(-1);
    assert_eq!(list.selected(), Some(quit));
}

#[test]
fn search_deduplicates_aliases_and_sources_without_conflating_input_versions() {
    let catalog = fixture();
    let sources = [TEXT, TEXT, APP, SELECTION, SELECTION, IMAGE];
    let expected = [target(PLAIN, SELECTION), target(PLAIN, TEXT)];
    for query in ["复制", "Copy", "fuzhi", "fù zhì", "ＦＺ", "f z"] {
        assert_eq!(
            catalog.search_targets(query, &sources, None, &[]),
            expected,
            "{query}"
        );
    }
    let mut preferred = expected;
    preferred.reverse();
    assert_eq!(
        catalog.search_targets("copy", &sources, Some(TEXT), &[]),
        preferred
    );
    assert_eq!(
        catalog.search_targets("copy", &sources, Some(Source::ClipboardText(72)), &[]),
        expected
    );
    for query in ["fixture.plain", "private content sentinel", "hqxzwz"] {
        assert!(
            catalog
                .search_targets(query, &sources, None, &[GET])
                .is_empty()
        );
    }
}

#[test]
fn match_strength_precedes_preferred_source_recency_and_registration_order() {
    let mut catalog = Catalog::default();
    for (key, alias, available) in [
        ("fuzzy", "x--y", TEXT),
        ("substring", "axyb", TEXT),
        ("prefix", "xyz", TEXT),
        ("first", "xy", SELECTION),
        ("next", "xy", SELECTION),
        ("other", "xy", APP),
        ("recent", "xy", APP),
        ("preferred", "xy", TEXT),
        ("preferred-recent", "xy", TEXT),
    ] {
        let command = Command::new(
            CommandId::new(key),
            "测试",
            alias,
            "check",
            Intent::KeepPanel,
        );
        let command = match available {
            SELECTION => command.when(|s| s == SELECTION),
            TEXT => command.when(|s| s == TEXT),
            _ => command,
        };
        catalog.register(command).unwrap();
    }
    let recent = ["fuzzy", "recent", "unregistered", "preferred-recent"].map(CommandId::new);
    let found = catalog.search_targets("XY", &[APP, TEXT, SELECTION], Some(TEXT), &recent);
    let ids: Vec<_> = found.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "preferred-recent",
            "preferred",
            "recent",
            "first",
            "next",
            "other",
            "prefix",
            "substring",
            "fuzzy"
        ]
    );
}

#[test]
fn pinyin_and_initials_also_find_synonyms_and_disambiguate_homophones() {
    let mut catalog = fixture();
    for (query, expected) in [
        ("设置", OPEN_SETTINGS),
        ("Settings", OPEN_SETTINGS),
        ("shè zhì", OPEN_SETTINGS),
        ("ＳＺ", OPEN_SETTINGS),
        ("phsz", OPEN_SETTINGS),
        ("Qiē huàn míng’àn zhǔ tí", TOGGLE_THEME),
        ("qhmazt", TOGGLE_THEME),
        ("waiguan", TOGGLE_THEME),
        ("Yong Hu Shou Ce", OPEN_GUIDE),
        ("yhsc", OPEN_GUIDE),
        ("tuichu lexift next", QUIT),
        ("TCLN", QUIT),
    ] {
        let matches = catalog.search_targets(query, &[APP], None, &[]);
        assert_eq!(matches.first(), Some(&target(expected, APP)), "{query}");
    }
    let other = CommandId::new("fixture.homophone");
    catalog
        .register(
            Command::new(other, "附值", "Assign", "edit", Intent::KeepPanel)
                .with_aliases(&["fuzhi", "fz"])
                .when(|s| s == SELECTION),
        )
        .unwrap();
    for query in ["fz", "fuzhi"] {
        let rows = catalog.search_targets(query, &[SELECTION], None, &[other]);
        assert_eq!(rows, [target(other, SELECTION), target(PLAIN, SELECTION)]);
    }
}

#[test]
fn a_late_source_can_improve_a_default_but_cannot_replace_a_deliberate_target() {
    let catalog = fixture();
    let search = |sources: &[Source]| catalog.search_targets("", sources, None, &[]);
    let mut list = TargetList::new(search(&[APP]), "");
    assert_eq!(list.selected(), Some(target(OPEN_SETTINGS, APP)));
    list.replace(search(&[APP, IMAGE]), "", false);
    let save = target(SAVE, IMAGE);
    assert_eq!(list.selected(), Some(save));
    assert!(list.select(save));
    list.replace(search(&[SELECTION, APP, IMAGE]), "", true);
    assert_eq!(list.items().first(), Some(&target(PLAIN, SELECTION)));
    assert_eq!(list.selected(), Some(save));

    let mut pending = InFlight::default();
    let request = pending.begin_target(list.selected().unwrap()).unwrap();
    assert_eq!(request.target(), save);
    assert!(pending.begin_target(target(PLAIN, SELECTION)).is_none());
    assert_eq!(pending.cancel(), Some(request));
    let retry = pending.begin_target(save).unwrap();
    assert!(!pending.finish(request));
    assert!(pending.finish(retry));
}

#[test]
fn losing_a_selection_never_retargets_the_same_command_on_new_content() {
    let catalog = fixture();
    let next = Source::ClipboardText(72);
    let search = |sources: &[Source]| catalog.search_targets("复制", sources, None, &[]);
    let mut list = TargetList::new(search(&[SELECTION, TEXT]), "复制");
    assert!(list.select(target(PLAIN, TEXT)));
    for sources in [vec![next, SELECTION], vec![], vec![TEXT, SELECTION]] {
        list.replace(search(&sources), "复制", true);
        assert_eq!(list.selected(), None);
        assert!(list.selection_invalidated());
        assert!(!list.select(target(PLAIN, Source::ClipboardText(2))));
    }
    list.step(1);
    assert_eq!(list.selected(), Some(target(PLAIN, SELECTION)));
    assert!(!list.selection_invalidated());
    list.clear_selection();
    list.step(-1);
    assert_eq!(list.selected(), Some(target(PLAIN, TEXT)));
    list.replace(search(&[next]), "复制", false);
    assert_eq!(list.selected(), Some(target(PLAIN, next)));
}

#[test]
fn duplicate_manual_rows_and_stale_clicks_do_not_trap_navigation() {
    let first = target(PLAIN, SELECTION);
    let second = target(PLAIN, TEXT);
    let mut list = TargetList::new(vec![first, second, first, second], "");
    assert_eq!(list.items(), [first, second]);
    list.step(-1);
    assert_eq!(list.selected(), Some(second));
    assert!(!list.select(target(PLAIN, Source::Selection(45))));
    assert_eq!(list.selected(), Some(second));
    list.step(isize::MAX);
    assert_eq!(list.selected(), Some(first));
    list.step(isize::MIN);
    assert_eq!(list.selected(), Some(first));
    list.clear_selection();
    list.step(0);
    assert_eq!(list.selected(), None);
    list.replace(Vec::new(), "no match", false);
    list.step(1);
    assert_eq!(list.selected(), None);
    assert!(!list.selection_invalidated());
}
