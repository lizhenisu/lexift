use super::*;

#[test]
fn configuration_has_no_payload_or_implicit_opt_in() {
    let p = Preferences::default();
    assert_eq!(
        p,
        Preferences {
            enabled: false,
            limit: 50
        }
    );
    assert!(p.valid());
    assert!(toml::from_str::<Preferences>("enabled=true\ntext='secret'").is_err());
    for limit in [0, 9, 201, u16::MAX] {
        assert!(!Preferences { limit, ..p }.valid())
    }
    for limit in [10, 200] {
        assert!(Preferences { limit, ..p }.valid())
    }
}

#[test]
fn exact_duplicates_move_to_front_without_aliasing_recycled_rows() {
    let mut history = History::default();
    let key = history.record(" abc \r\n".into(), 10).unwrap();
    for value in ["abc", " abc \n", "  ", "é", "e\u{301}", "中文🙂"] {
        assert_ne!(history.record(value.into(), 10).unwrap(), key);
    }
    let before = history.snapshot();
    let bytes = history.bytes();
    assert_eq!(history.record(" abc \r\n".into(), 10).unwrap(), key);
    assert_eq!(history.bytes(), bytes);
    assert_eq!(history.entries()[0].id(), key);
    assert_eq!(history.entries().len(), 7);
    assert!(!format!("{:?}", history.entries()).contains("abc"));
    assert_eq!(before.entries().last().unwrap().id(), key);
    assert!(history.delete(key));
    assert!(!history.delete(key));
    assert_ne!(history.record(" abc \r\n".into(), 10).unwrap(), key);
    let old = history.entries()[0].id();
    history.clear();
    assert_eq!(history.bytes(), 0);
    assert_ne!(history.record(" abc \r\n".into(), 10).unwrap(), old);
}

#[test]
fn count_and_byte_limits_apply_independently_oldest_first() {
    let mut history = History::default();
    for i in 0..250 {
        history.record(i.to_string(), 200).unwrap();
    }
    assert_eq!(history.entries().len(), 200);
    assert!(history.entries().last().unwrap().text() == "50");
    assert!(history.trim(10));
    assert_eq!(history.entries().len(), 10);
    assert!(!history.trim(10));
    history.clear();
    for i in 0..17 {
        let text = format!("{i:04}{}", "🙂".repeat((MAX_ENTRY_BYTES - 4) / 4));
        history.record(text, 200).unwrap();
    }
    assert_eq!(history.entries().len(), 16);
    assert_eq!(history.bytes(), MAX_TOTAL_BYTES);
    assert!(history.entries().last().unwrap().text().starts_with("0001"));
    let revision = history.revision();
    assert_eq!(
        history.record("🙂".repeat(MAX_ENTRY_BYTES / 4 + 1), 200),
        Err(Rejection::TooLarge)
    );
    for invalid in ["", "a\0b"] {
        assert_eq!(history.record(invalid.into(), 200), Err(Rejection::Invalid));
    }
    assert_eq!(history.revision(), revision);
}

#[test]
fn damaged_input_is_never_partially_restored() {
    for items in [
        [(1, "x"), (1, "y")],
        [(1, "x"), (2, "x")],
        [(0, "x"), (1, "y")],
        [(1, "x"), (2, "")],
    ] {
        assert!(History::restore(items).is_err());
    }
    let mut history = History::restore([(4, "x"), (9, "y")]).unwrap();
    assert_eq!(history.record("z".into(), 50).unwrap().value(), 10);
}
