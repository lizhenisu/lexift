use super::*;
use std::time::Instant;

pub(crate) enum Probe {
    Check,
    Sync,
    Single(Model),
    Batch,
}

impl ServiceSettings {
    pub(crate) fn probe(&mut self, probe: Probe, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        let (Some(config), Some(service), Some(form)) =
            (self.saved.clone(), self.services.clone(), &self.connection)
        else {
            return;
        };
        if !config.enabled(form.provider) {
            self.fail(Error::Disabled, cx);
            return;
        }
        let draft = match form.draft(cx) {
            Ok(draft) => draft,
            Err(err) => {
                self.fail(err, cx);
                return;
            }
        };
        match probe {
            Probe::Check => {
                self.run(
                    Kind::Check,
                    window,
                    cx,
                    move |cancel| {
                        let frozen = service.store.prepare_connection(&config, &draft)?;
                        Client::new()?.check(&frozen, &cancel)
                    },
                    |this, result, _, cx| match result {
                        Ok(time) => this.notice = Some(Notice::Connected(time)),
                        Err(err) => this.fail(err, cx),
                    },
                );
            }
            Probe::Sync => {
                if form.changed(cx) {
                    return;
                }
                self.run(
                    Kind::Sync,
                    window,
                    cx,
                    move |cancel| {
                        let frozen = service.store.prepare_connection(&config, &draft)?;
                        Client::new()?.discover(&frozen, &cancel)
                    },
                    |this, result, window, cx| match result {
                        Ok(catalog) => this.save(Change::Catalog(catalog), window, cx),
                        Err(err) => this.fail(err, cx),
                    },
                );
            }
            Probe::Single(model) => {
                let id = model.id.clone();
                self.catalog.results.insert(id.clone(), TestState::Running);
                self.run(
                    Kind::Single,
                    window,
                    cx,
                    move |cancel| {
                        let start = Instant::now();
                        let result = service
                            .store
                            .prepare_connection(&config, &draft)
                            .and_then(|frozen| Client::new()?.test(&frozen, &model, &cancel));
                        Ok((result, start.elapsed()))
                    },
                    move |this, result, _, _| {
                        if let Ok((result, time)) = result {
                            this.catalog
                                .results
                                .insert(id, TestState::Done(result, time));
                        }
                    },
                );
            }
            Probe::Batch => {
                self.catalog.stop();
                self.catalog.results.clear();
                for item in config.models(self.provider).filter(|item| item.enabled) {
                    let state = if item.available && item.model.issue.is_none() {
                        self.catalog.queue.push_back(item.model.clone());
                        TestState::Queued
                    } else {
                        TestState::Skipped
                    };
                    self.catalog.results.insert(item.model.id.clone(), state);
                }
                if self.catalog.queue.is_empty() {
                    cx.notify();
                    return;
                }
                self.run(
                    Kind::Batch,
                    window,
                    cx,
                    move |_| service.store.prepare_connection(&config, &draft),
                    |this, result, window, cx| match result {
                        Ok(frozen) => {
                            this.catalog.connection = Some(Arc::new(frozen));
                            this.next_test(window, cx);
                        }
                        Err(error) => {
                            this.catalog.stop();
                            this.fail(error, cx);
                        }
                    },
                );
            }
        }
    }

    pub(super) fn confirm_batch(
        &mut self,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if count == 0 || self.pending.is_some() {
            return;
        }
        let provider = self.provider;
        let (title, note) = match language(cx) {
            Language::English => (
                format!("Test {count} enabled {} models?", provider.name()),
                "Each test sends a short sample. Your provider may charge for these requests.",
            ),
            Language::SimplifiedChinese => (
                format!("检测已启用的 {count} 个 {} 模型？", provider.name()),
                "检测会逐个发送固定短句，服务商可能收取费用。",
            ),
        };
        self.confirm(
            title,
            Some(note),
            Label::RunTests,
            window,
            cx,
            |this, window, cx| {
                this.probe(Probe::Batch, window, cx);
            },
        );
    }

    pub(super) fn skip_test(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = &self.pending
            && job.kind == Kind::Batch
            && self.catalog.running.is_some()
        {
            self.catalog.skipping = true;
            job.cancel.cancel();
            cx.notify();
        }
    }

    pub(crate) fn complete_skip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.catalog.skipping = false;
        if let Some(id) = self.catalog.running.take() {
            self.catalog.results.insert(id, TestState::Skipped);
        }
        self.next_test(window, cx);
    }

    fn next_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(model) = self.catalog.queue.pop_front() else {
            self.catalog.connection = None;
            self.catalog.running = None;
            return;
        };
        let Some(connection) = self.catalog.connection.clone() else {
            return;
        };
        let id = model.id.clone();
        self.catalog.running = Some(id.clone());
        self.catalog.results.insert(id.clone(), TestState::Running);
        self.run(
            Kind::Batch,
            window,
            cx,
            move |cancel| {
                let start = Instant::now();
                let result =
                    Client::new().and_then(|client| client.test(&connection, &model, &cancel));
                Ok((result, start.elapsed()))
            },
            move |this, result, window, cx| {
                if let Ok((result, time)) = result {
                    this.catalog
                        .results
                        .insert(id, TestState::Done(result, time));
                }
                this.next_test(window, cx);
            },
        );
    }
}
