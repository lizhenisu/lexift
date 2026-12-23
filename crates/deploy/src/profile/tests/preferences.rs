//! Write exactly what the feature crates persist. Keep the destination in a
//! path tag purely textual; cleanup must never visit referenced directories.
use super::*;
use lexift_capture::{
    Point, Rect,
    paths::Tag,
    preferences::Preferences,
    presets::{CustomEdit, CustomPreferences, CustomPresets, Edit, LastRegion, Regions},
    save::SavePaths,
};
use lexift_history::clipboard;

pub(super) fn write_samples(store: &mut Store) {
    let capture = Preferences {
        pin_copy: true,
        ..Default::default()
    };
    let clipboard = clipboard::Preferences {
        enabled: false,
        limit: 23,
    };
    let paths = SavePaths {
        entries: vec![Tag {
            name: "样本".into(),
            directory: r"Q:\Lexift-Fixture\样本".into(),
        }],
    };
    let parameters = CustomPreferences {
        size: (640, 360),
        position: Point { x: -480, y: 36 },
        fixed_size: true,
        fixed_position: true,
        locked: true,
        delay_ms: 1000,
    };
    let mut presets = CustomPresets::default();
    presets
        .apply(&CustomEdit::Save {
            id: None,
            title: "桌面".into(),
            description: "Sample".into(),
            parameters,
        })
        .unwrap();
    let regions = Regions::default()
        .changed(&Edit::Create {
            name: "双屏".into(),
            region: LastRegion {
                bounds: Rect::new(-120, 40, 120, 180),
                layout: vec![Rect::new(-800, 0, 0, 600), Rect::new(0, 0, 800, 600)],
            },
        })
        .unwrap();
    store
        .replace_preferences(PreferenceFile::Capture, &Preferences::default(), &capture)
        .unwrap();
    store
        .replace_preferences(
            PreferenceFile::Clipboard,
            &clipboard::Preferences::default(),
            &clipboard,
        )
        .unwrap();
    store
        .replace_preferences(PreferenceFile::SavePaths, &SavePaths::default(), &paths)
        .unwrap();
    store
        .replace_preferences(
            PreferenceFile::CustomPresets,
            &CustomPresets::default(),
            &presets,
        )
        .unwrap();
    store
        .replace_preferences(
            PreferenceFile::CapturePresets,
            &Regions::default(),
            &regions,
        )
        .unwrap();
    store
        .replace_preferences(
            PreferenceFile::CustomCapture,
            &CustomPreferences::default(),
            &parameters,
        )
        .unwrap();
}

pub(super) fn snapshot(path: &Path) -> std::io::Result<Vec<Vec<u8>>> {
    PreferenceFile::ALL
        .into_iter()
        .map(|file| fs::read(path.join(file.filename())))
        .collect()
}

#[test]
fn isolated_guest_samples_match_the_application_wire_types() {
    macro_rules! sample {
        ($kind:ident, $name:literal) => {{
            let file = PreferenceFile::$kind;
            assert_eq!(file.filename(), $name);
            let bytes = include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../scripts/coexist/guest/samples/",
                $name
            ));
            assert!(recognizes_preference(file, bytes), $name);
        }};
    }
    sample!(Capture, "capture.toml");
    sample!(Clipboard, "clipboard.toml");
    sample!(SavePaths, "save-paths.toml");
    sample!(CustomCapture, "custom-capture.toml");
    sample!(CustomPresets, "capture-parameters.toml");
    sample!(CapturePresets, "capture-regions.toml");
}

#[test]
fn typed_preferences_reject_misplaced_and_unknown_fields_before_opening_the_vault() -> Result<()> {
    let folder = tempdir()?;
    let path = folder.path().join("LexiftNext");
    let mut store = Store::new(path.clone(), Language::English);
    write_samples(&mut store);
    let documents = snapshot(&path)?;
    for (file, bytes) in PreferenceFile::ALL.into_iter().zip(&documents) {
        for candidate in PreferenceFile::ALL {
            assert_eq!(
                recognizes_preference(candidate, bytes),
                candidate.filename() == file.filename()
            );
        }
        let name = path.join(file.filename());
        let mut future = b"future_setting = true\n".to_vec();
        future.extend_from_slice(bytes);
        fs::write(&name, &future)?;
        let expected = snapshot(&path)?;
        let mut changes = Changes::default();
        let keep = Removal::plan(&mut changes, false, &path, |_| panic!("unexpected store"))?;
        keep.commit(changes, || Ok(()))?;
        assert_eq!(snapshot(&path)?, expected);
        let mut changes = Changes::default();
        assert!(matches!(
            Removal::plan(&mut changes, true, &path, |_| panic!("unexpected store")),
            Err(Failure::Data)
        ));
        drop(changes);
        assert_eq!(snapshot(&path)?, expected);
        fs::write(name, bytes)?;
    }
    assert_eq!(snapshot(&path)?, documents);
    Ok(())
}

#[test]
fn supported_older_fields_and_empty_lists_have_unambiguous_shapes() {
    for (kind, data) in [
        (PreferenceFile::Capture, "pin_copy = true"),
        (PreferenceFile::Clipboard, "enabled = false"),
        (PreferenceFile::SavePaths, "entries = []"),
        (PreferenceFile::CustomPresets, "entries = []\nlast_id = 4"),
        (PreferenceFile::CapturePresets, "entries = []\nlast_id = 4"),
    ] {
        assert!(recognizes_preference(
            kind,
            format!("version = 1\n{data}").as_bytes()
        ));
    }
    for kind in PreferenceFile::ALL {
        for data in [
            b"version = 1".as_slice(),
            b"version = 1\nunrelated = false",
            b"version = 2\nentries = []",
        ] {
            assert!(!recognizes_preference(kind, data));
        }
    }
}

#[test]
fn a_well_formed_envelope_does_not_approve_unknown_nested_data_or_invalid_values() {
    for (kind, body) in [
        (PreferenceFile::Capture, "auto_save=true"),
        (PreferenceFile::Capture, "[decoration]\nfuture=true"),
        (PreferenceFile::Clipboard, "enabled=true\nlimit=201"),
        (
            PreferenceFile::SavePaths,
            "[[entries]]\nname='sample'\ndirectory='relative'",
        ),
        (
            PreferenceFile::CustomPresets,
            "last_id=0\n[[entries]]\nid=1\ntitle='A'\ndescription=''\n[entries.parameters]\nsize=[640,360]\nposition={x=0,y=0}\nfixed_size=true\nfixed_position=false\nlocked=false\ndelay_ms=0",
        ),
        (
            PreferenceFile::CapturePresets,
            "last_id=1\n[[entries]]\nid=1\nname='A'\n[entries.region]\nbounds={left=0,top=0,right=80,bottom=80}\nlayout=[{left=0,top=0,right=40,bottom=80}]",
        ),
        (
            PreferenceFile::CustomCapture,
            "size=[640,360]\nposition={x=0,y=0}\nfixed_size=true\nfixed_position=false\nlocked=false\ndelay_ms=7",
        ),
        (
            PreferenceFile::CustomCapture,
            "size=[640,360]\nposition={x=0,y=0,future=true}\nfixed_size=true\nfixed_position=false\nlocked=false\ndelay_ms=0",
        ),
    ] {
        assert!(!recognizes_preference(
            kind,
            format!("version=1\n{body}").as_bytes()
        ));
    }
}
