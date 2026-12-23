use super::*;

#[test]
fn cancelled_batch_does_not_start_the_next_model() {
    let p = Provider::DeepSeek;
    let mut f = Fixture::new(vec![
        Reply::json(json!({"data":[{"id":"a"},{"id":"b"}]})),
        Reply::json(complete(p, Protocol::Native, "OK")),
        Reply::json(complete(p, Protocol::Native, "OK")),
    ]);
    f.connect(p, Protocol::Native);
    f.save(Change::SetKey(p, credential()));
    let connection = f
        .store
        .prepare_connection(&f.config, &f.config.draft(p))
        .unwrap();
    let cancel = Cancel::new();
    let mut count = 0;
    let models = ["a", "b"].map(|id| Model {
        id: id.into(),
        lm_identity: None,
        aliases: vec![],
        reasoning: vec![],
        issue: None,
    });
    let result = f.client.batch(&connection, &models, &cancel, |item| {
        assert!(item.result.is_ok());
        count += 1;
        cancel.cancel();
    });
    assert_eq!(result, Err(Error::Cancelled));
    assert_eq!(count, 1);
    assert!(f.server.take().path == "/models");
    assert!(f.server.take().body["model"] == "a");
    f.server.no_extra();
}

#[test]
fn disconnected_and_cancelled_streams_never_return_partial_translation() {
    for stop in [true, false] {
        let p = Provider::DeepSeek;
        let native = Protocol::Native;
        let mut f = Fixture::new(vec![
            list(p, native),
            list(p, native),
            Reply::stream(
                format!(
                    "data: {}\n\n",
                    json!({"choices":[{"index":0,"delta":{"content":"partial"}}]})
                ),
                false,
            ),
        ]);
        f.connect(p, native);
        f.save(Change::SetKey(p, credential()));
        f.select(p, "local-test");
        let token = Cancel::new();
        let mut increments = String::new();
        let result = f.client.translate(
            f.store.prepare(&f.config).unwrap(),
            request(),
            &token,
            |text| {
                increments.push_str(text);
                if stop {
                    token.cancel();
                }
            },
        );
        assert_eq!(
            result.err(),
            Some(if stop {
                Error::Cancelled
            } else {
                Error::Incomplete
            })
        );
        assert!(increments == "partial");
    }
}

#[test]
fn discovery_rejects_duplicates_and_stops_after_malformed_results() {
    for (data, expected) in [
        (
            json!({"data":[{"id":"duplicate"},{"id":"duplicate"}]}),
            Error::InvalidCatalog,
        ),
        (json!({"data":[{"id":"broken\nid"}]}), Error::InvalidCatalog),
        (
            json!({"data":vec![json!({"id":"a"});257]}),
            Error::TooManyModels,
        ),
        (json!({"unrelated":[]}), Error::InvalidCatalog),
    ] {
        let mut f = Fixture::new(vec![Reply::json(data), Reply::json(json!({}))]);
        f.connect(Provider::DeepSeek, Protocol::Native);
        f.save(Change::SetKey(Provider::DeepSeek, credential()));
        let conn = f
            .store
            .prepare_connection(&f.config, &f.config.draft(Provider::DeepSeek))
            .unwrap();
        assert_eq!(
            f.client.discover(&conn, &Cancel::new()).err(),
            Some(expected)
        );
        f.server.take();
        f.server.no_extra();
    }
}
