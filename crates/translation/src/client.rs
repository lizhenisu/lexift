#[cfg(all(test, windows))]
mod allowance;
mod discover;
mod generation;
mod http;
mod stream;
#[cfg(test)]
mod tests;

use crate::*;
use generation::Generation;
use std::{
    sync::{Arc, atomic::AtomicUsize},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Client {
    active: Arc<AtomicUsize>,
    connect: Duration,
    discovery: Duration,
    generation: Duration,
    #[cfg(all(test, windows))]
    acceptance: Option<Arc<allowance::Budget>>,
}

pub(crate) struct Endpoint {
    pub provider: Provider,
    pub protocol: Protocol,
    pub base: String,
    pub key: Option<Arc<Secret>>,
    pub headers: Vec<(String, Arc<Secret>)>,
    pub isolated: bool,
}

pub struct PreparedConnection {
    pub(crate) active: Endpoint,
    pub(crate) native: Option<Endpoint>,
    pub(crate) endpoint: String,
    pub(crate) revision: Option<[u8; 32]>,
}

pub struct Prepared {
    pub(crate) connection: PreparedConnection,
    pub(crate) selection: Option<CatalogModel>,
    pub(crate) prompt: String,
}

impl Client {
    pub fn new() -> Result<Self> {
        Ok(Self {
            active: Default::default(),
            connect: Duration::from_secs(5),
            discovery: Duration::from_secs(10),
            generation: Duration::from_secs(120),
            #[cfg(all(test, windows))]
            acceptance: None,
        })
    }

    /// A progress callback receives only new, non-final text. The caller owns
    /// session identity and may publish success only after this returns Ok.
    pub fn translate(
        &self,
        prepared: Prepared,
        request: Request,
        cancel: &Cancel,
        progress: impl FnMut(&str),
    ) -> Result<Translation> {
        if request.text.trim().is_empty() {
            return Err(Error::EmptyInput);
        }
        if request.text.len() > http::MAX_BODY {
            return Err(Error::TooLarge);
        }
        let start = Instant::now();
        let ep = &prepared.connection.active;
        self.execute(ep, cancel, async {
            let http = self.http(ep)?;
            if ep.provider == Provider::DeepL {
                return http.deepl(ep, request).await;
            }
            let selection = prepared.selection.ok_or(Error::NoModel)?;
            let live = http.models(&prepared.connection).await?;
            let model = live
                .iter()
                .find(|m| m.same_identity(&selection.model))
                .ok_or(Error::Unavailable)?;
            let mut system = prepared
                .prompt
                .replace("{target_language}", request.target.en());
            if request.source != SourceLanguage::Auto {
                system.push_str("\n\nSource language: ");
                system.push_str(request.source.en());
                system.push('.');
            }
            let generation = Generation {
                system: &system,
                text: &request.text,
                model,
                parameters: &selection.parameters,
                streaming: selection.streaming,
            };
            let text = tokio::time::timeout(
                self.deadline(start)?,
                http.generate(ep, generation, cancel, progress),
            )
            .await
            .map_err(|_| Error::Timeout)??;
            Ok(Translation {
                text,
                detected: None,
            })
        })
    }

    pub fn discover(&self, connection: &PreparedConnection, cancel: &Cancel) -> Result<Discovery> {
        let ep = &connection.active;
        self.execute(ep, cancel, async {
            let models = self.http(ep)?.models(connection).await?;
            Ok(Discovery {
                provider: ep.provider,
                models,
                endpoint: connection.endpoint.clone(),
                revision: connection.revision,
            })
        })
    }

    pub fn check(&self, connection: &PreparedConnection, cancel: &Cancel) -> Result<Duration> {
        let start = Instant::now();
        let ep = &connection.active;
        self.execute(ep, cancel, async {
            self.http(ep)?.check(ep).await?;
            Ok(start.elapsed())
        })
    }

    pub fn test(
        &self,
        connection: &PreparedConnection,
        model: &Model,
        cancel: &Cancel,
    ) -> Result<Duration> {
        if model.issue.is_some() {
            return Err(Error::Unavailable);
        }
        let start = Instant::now();
        let mut tested = Err(Error::Unavailable);
        self.batch(connection, std::slice::from_ref(model), cancel, |test| {
            tested = test.result
        })?;
        tested?;
        Ok(start.elapsed())
    }

    /// One frozen list, one request at a time. Only an explicit cancellation or
    /// discovery failure aborts the batch. Generation failures remain per model.
    pub fn batch(
        &self,
        connection: &PreparedConnection,
        models: &[Model],
        cancel: &Cancel,
        mut report: impl FnMut(TestResult),
    ) -> Result<()> {
        if models.is_empty() {
            return Err(Error::NoModel);
        }
        if models.len() > validation::MAX_MODELS {
            return Err(Error::TooManyModels);
        }
        let mut ids = std::collections::HashSet::new();
        for model in models {
            model.validate()?;
            if !ids.insert(&model.id) {
                return Err(Error::InvalidCatalog);
            }
        }
        let ep = &connection.active;
        self.execute(ep, cancel, async {
            let http = self.http(ep)?;
            let known = http.models(connection).await?;
            for requested in models {
                if cancel.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                let start = Instant::now();
                let result = async {
                    let model = known
                        .iter()
                        .find(|m| m.same_identity(requested))
                        .ok_or(Error::Unavailable)?;
                    if requested.issue.is_some() || model.issue.is_some() {
                        return Err(Error::Unavailable);
                    }
                    let mut parameters = Parameters::default();
                    if !model.reasoning.is_empty()
                        && !model.reasoning.contains(&parameters.reasoning)
                    {
                        parameters.reasoning.clone_from(&model.reasoning[0]);
                    }
                    let probe = Generation {
                        system: "Reply with only OK.",
                        text: "Hello",
                        model,
                        parameters: &parameters,
                        streaming: false,
                    };
                    http.generate(ep, probe, cancel, |_| {}).await.map(|_| ())
                }
                .await;
                if cancel.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                report(TestResult {
                    model: requested.id.clone(),
                    elapsed: start.elapsed(),
                    result,
                });
            }
            Ok(())
        })
    }
}
