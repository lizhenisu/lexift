use super::*;
use crate::{CustomPreferences, presets::CustomEdit};

#[test]
fn percentages_round_trip_extreme_dimensions_without_floating_point() {
    let cases = [
        1, 2, 3, 7, 23, 99, 1333, 1920, 2881, 32768, 1_000_000, 40_000_000,
    ];
    for original in cases {
        for pixels in cases {
            let value = format_dimension(pixels, true, original);
            assert_eq!(parse(&value, true, original), Some(pixels));
        }
    }
    let mut draft = Dimensions::new([1601, 901]).unwrap();
    draft.edit(SizeAxis::Width, "1500");
    assert_eq!(draft.size(), Some([1500, 844]));
    for _ in 0..50 {
        draft.toggle_unit();
        assert_eq!(draft.size(), Some([1500, 844]));
        assert_eq!(
            parse(&draft.text(SizeAxis::Height), draft.percent(), 901),
            Some(844)
        );
    }
    draft.edit(SizeAxis::Height, "901");
    assert_eq!(draft.size(), Some([1601, 901]));
}

#[test]
fn pixel_budget_and_localized_fractional_input_reject_invalid_edits() {
    assert!(Dimensions::new([0, 2]).is_none());
    let mut d = Dimensions::new([1000, 2000]).unwrap();
    d.toggle_unit();
    d.edit(SizeAxis::Width, "５０，２５");
    assert_eq!(d.size(), Some([503, 1006]));
    d.edit(SizeAxis::Width, ".1");
    assert_eq!(d.size(), Some([1, 2]));
    for invalid in [
        "",
        "-1",
        "+.1",
        "1.0.0",
        "1.0000001",
        "0.00001",
        "0",
        "NaN",
        "100%",
        "3e4",
        "18446744073709551615",
    ] {
        d.edit(SizeAxis::Width, invalid);
        assert!(d.size().is_none());
        assert!(d.text(SizeAxis::Height).is_empty());
    }
    d.toggle_unit();
    d.toggle_lock();
    d.edit(SizeAxis::Width, "8000");
    d.edit(SizeAxis::Height, "5000");
    assert_eq!(d.size(), Some([8000, 5000]));
    d.edit(SizeAxis::Width, "8001");
    assert!(d.size().is_none());
    d.reset();
    assert!(d.locked());
    assert_eq!(d.size(), Some([1000, 2000]));
    d.toggle_lock();
    d.edit(SizeAxis::Height, "500");
    d.toggle_lock();
    d.edit(SizeAxis::Height, "300");
    assert_eq!(d.size(), Some([600, 300]));
    assert!(!d.select([10_000, 10_000], false));
    assert_eq!(d.size(), Some([600, 300]));
}

#[test]
fn only_valid_fixed_size_presets_apply_without_position_or_delay() {
    let mut collection = CustomPresets::default();
    for (title, fixed_size, size) in [
        ("Move", false, (12, 10)),
        ("Both", true, (1280, 720)),
        ("Large", true, (10_000, 5000)),
    ] {
        collection
            .apply(&CustomEdit::Save {
                id: None,
                title: title.into(),
                description: String::new(),
                parameters: CustomPreferences {
                    size,
                    fixed_size,
                    fixed_position: true,
                    locked: true,
                    delay_ms: 3000,
                    ..Default::default()
                },
            })
            .unwrap();
    }
    assert_eq!(
        named_sizes(&collection).collect::<Vec<_>>(),
        [(2, "Both", [1280, 720], true)]
    );
}

#[test]
fn local_destinations_require_real_components_and_decode_once() {
    for invalid in [
        r"\\server\share\image.png",
        r"C:\..\image.jpg",
        r"C:\COM1\image.png",
        r"X:\lpt¹.jpg",
        r"X:\photo\image.png:ads",
        r"Y:\a\image.png.",
        "file:///C:/a%2fb/a.png",
        "file:///D:/z/a%5Cimage.jpg",
        "file:///D:/%2e%2e/a.jpeg",
    ] {
        assert!(paths::looks_like_destination(invalid));
        assert!(paths::pasted_destination(invalid).is_none());
    }
    assert!(!paths::looks_like_destination("图像 甲.png"));
    let target = paths::pasted_destination("file:///D:/%E5%9B%BE%20A/1%2520photo.jpg").unwrap();
    assert!(target.file_name == "1%20photo.jpg" && target.directory == r"D:\图 A");
    assert!(paths::local_directory(r"c:\"));
    assert!(!paths::local_directory(r"\\?\C:\dir"));
}

#[test]
fn tags_round_trip_are_bounded_and_edits_are_compare_and_swap_ready() {
    use paths::{Edit, Tag};
    let mut list = SavePaths::default();
    let save = |i| Edit::Save {
        previous: None,
        tag: Tag {
            directory: std::env::temp_dir()
                .join(format!("测试 {i}"))
                .to_string_lossy()
                .into_owned(),
            name: String::new(),
        },
    };
    for n in 0..32 {
        list = list.changed(&save(n)).unwrap()
    }
    let text = toml::to_string(&list).unwrap();
    let from_disk: SavePaths = toml::from_str(&text).unwrap();
    assert!(from_disk == list && from_disk.valid());
    assert!(list.changed(&save(32)).is_none());
    let victim = list.entries[0].directory.clone();
    list = list.changed(&Edit::Delete(victim.clone())).unwrap();
    assert!(list.changed(&Edit::Delete(victim)).is_none());
    let mut d = list.entries[1].clone();
    d.name = "Renamed".into();
    list = list
        .changed(&Edit::Save {
            previous: Some(d.directory.clone()),
            tag: d.clone(),
        })
        .unwrap();
    assert!(list.entries[1] == d);
    if cfg!(windows) {
        d.directory.make_ascii_uppercase();
        assert!(
            list.changed(&Edit::Save {
                previous: None,
                tag: d
            })
            .is_none()
        );
    }
}
