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
fn a_coalesced_batch_keeps_the_prior_id_even_at_the_item_boundary() {
    let mut history = History::default();
    let original = history.record("first".into(), 10).unwrap();
    for i in 2..=10 {
        history.record(i.to_string(), 10).unwrap();
    }
    let before = history.snapshot();
    history
        .record_batch(["additional".into(), "first".into()], 10)
        .unwrap();
    assert_eq!(history.entries().len(), 10);
    assert_eq!(history.entries()[0].id(), original);
    assert_eq!(history.entries()[1].id().value(), 11);
    assert!(history.entries()[9].text() == "3");
    assert_eq!(
        history.bytes(),
        history
            .entries()
            .iter()
            .map(|e| e.text().len())
            .sum::<usize>()
    );
    assert_eq!(before.entries()[9].id(), original);
    assert!(history.delete(original));
    history.record_batch(["first".into()], 10).unwrap();
    assert_ne!(history.entries()[0].id(), original);
    assert_eq!(history.entries()[0].id().value(), 12);
    history.clear();
    history.record_batch(["first".into()], 10).unwrap();
    assert_eq!(history.entries()[0].id().value(), 13);
}

#[test]
fn invalid_or_stale_batches_cannot_publish_partial_rows() {
    let mut history = History::default();
    let id = history.record("already present".into(), 10).unwrap();
    let revision = history.revision();
    assert_eq!(
        history.record_batch(["next".into(), String::new()], 10),
        Err(Rejection::Invalid)
    );
    assert_eq!(
        history.record_batch(["other".into()], 201),
        Err(Rejection::Invalid)
    );
    assert_eq!(history.entries().len(), 1);
    assert_eq!(history.entries()[0].id(), id);
    assert_eq!(history.revision(), revision);
    assert_eq!(history.record("last".into(), 10).unwrap().value(), 2);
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
