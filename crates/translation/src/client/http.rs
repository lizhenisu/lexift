use super::{Client, Endpoint};
use crate::{
    Cancel, Error, Protocol, Provider, Result,
    validation::{base_url, check_secret, loopback},
};
use reqwest::{
    Response,
    header::{AUTHORIZATION, HeaderName, HeaderValue},
};
use serde_json::Value;
use std::{
    future::Future,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

pub(super) const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_ACTIVE: usize = 4;

fn transport(error: reqwest::Error) -> Error {
    if error.is_timeout() {
        Error::Timeout
    } else if error.is_connect() {
        Error::Connect
    } else if error.is_builder() {
        Error::BadRequest
    } else {
        Error::Network
    }
}

fn status(code: u16) -> Result<()> {
    match code {
        200..=299 => Ok(()),
        300..=399 => Err(Error::Redirect),
        400 => Err(Error::BadRequest),
        401 | 403 => Err(Error::Unauthorized),
        404 => Err(Error::NotFound),
        408 | 504 => Err(Error::Timeout),
        413 => Err(Error::TooLarge),
        429 => Err(Error::RateLimited),
        456 => Err(Error::Quota),
        _ => Err(Error::Service),
    }
}

struct Permit<'a>(&'a AtomicUsize);
impl Drop for Permit<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

impl Client {
    /// Current-thread runtime lives only for an active user operation. The
    /// caller provides a worker. No resident reactor, work queue or retry loop.
    pub(super) fn execute<T>(
        &self,
        endpoint: &Endpoint,
        cancel: &Cancel,
        operation: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(Error::Busy);
        }
        if endpoint.isolated && !loopback(&base_url(&endpoint.base)?) {
            return Err(Error::Restricted);
        }
        self.active
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_ACTIVE).then_some(n + 1)
            })
            .map_err(|_| Error::Busy)?;
        let _permit = Permit(&self.active);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(2)
            .build()
            .map_err(|_| Error::Service)?;
        let result = rt.block_on(cancel.run_until_cancelled(operation));
        rt.shutdown_timeout(Duration::from_millis(120));
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        result.unwrap_or(Err(Error::Cancelled))
    }

    pub(super) fn http(&self, endpoint: &Endpoint) -> Result<Http> {
        let url = base_url(&endpoint.base)?;
        let mut builder = reqwest::Client::builder()
            .connect_timeout(self.connect)
            .timeout(self.generation)
            .pool_max_idle_per_host(1)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .user_agent(concat!("LexiftNext/", env!("CARGO_PKG_VERSION")));
        if endpoint.isolated
            || loopback(&url)
            || matches!(endpoint.provider, Provider::Ollama | Provider::LmStudio)
        {
            builder = builder.no_proxy();
        }
        #[cfg(all(test, windows))]
        if self.acceptance.is_some() {
            builder = builder.no_proxy();
        }
        Ok(Http {
            #[cfg(all(test, windows))]
            acceptance: self.acceptance.clone(),
            client: builder.build().map_err(transport)?,
            discovery: self.discovery,
            generation: self.generation,
        })
    }

    pub(super) fn deadline(&self, start: Instant) -> Result<Duration> {
        self.generation
            .checked_sub(start.elapsed())
            .ok_or(Error::Timeout)
    }
}

pub(super) struct Http {
    client: reqwest::Client,
    #[cfg(all(test, windows))]
    acceptance: Option<std::sync::Arc<super::allowance::Budget>>,
    pub discovery: Duration,
    pub generation: Duration,
}

fn route(base: &str, resource: &str) -> String {
    let mut suffix = resource;
    for prefix in ["/api/v1", "/api", "/v2"] {
        if base.ends_with(prefix)
            && resource
                .strip_prefix(prefix)
                .is_some_and(|part| part.starts_with('/'))
        {
            suffix = &resource[prefix.len()..];
            break;
        }
    }
    format!("{base}{suffix}")
}

impl Http {
    pub async fn send(
        &self,
        endpoint: &Endpoint,
        path: &str,
        body: Option<Value>,
        timeout: Duration,
    ) -> Result<Response> {
        let url = route(&endpoint.base, path);
        if endpoint.isolated && !loopback(&base_url(&url)?) {
            return Err(Error::Restricted);
        }
        #[cfg(all(test, windows))]
        let body = match &self.acceptance {
            Some(budget) => budget.reserve(endpoint, &url, body)?,
            None => body,
        };
        let mut request = if let Some(body) = body {
            let encoded = serde_json::to_vec(&body).map_err(|_| Error::BadRequest)?;
            if encoded.len() > MAX_BODY
                || (endpoint.provider == Provider::DeepL && encoded.len() > 128 * 1024)
            {
                return Err(Error::TooLarge);
            }
            self.client
                .post(url)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(encoded)
        } else {
            self.client.get(url)
        };
        if let Some(key) = &endpoint.key {
            let scheme = if endpoint.provider == Provider::DeepL {
                "DeepL-Auth-Key"
            } else {
                "Bearer"
            };
            let value = Zeroizing::new(format!("{scheme} {}", check_secret(key)?));
            let mut secret =
                HeaderValue::from_bytes(value.as_bytes()).map_err(|_| Error::InvalidSecret)?;
            secret.set_sensitive(true);
            request = request.header(AUTHORIZATION, secret);
        }
        for (name, value) in &endpoint.headers {
            let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| Error::InvalidHeader)?;
            let mut secret =
                HeaderValue::from_bytes(value.expose()).map_err(|_| Error::InvalidHeader)?;
            secret.set_sensitive(true);
            request = request.header(name, secret);
        }
        let response = request.timeout(timeout).send().await.map_err(transport)?;
        status(response.status().as_u16())?;
        if response
            .content_length()
            .is_some_and(|size| size > MAX_BODY as u64)
        {
            return Err(Error::ResponseTooLarge);
        }
        Ok(response)
    }

    pub async fn json(
        &self,
        ep: &Endpoint,
        path: &str,
        body: Option<Value>,
        timeout: Duration,
    ) -> Result<Value> {
        let mut response = self.send(ep, path, body, timeout).await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = chunk(&mut response).await? {
            if bytes.len() + chunk.len() > MAX_BODY {
                return Err(Error::ResponseTooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| Error::InvalidResponse)
    }
}

pub(super) async fn chunk(
    response: &mut Response,
) -> Result<Option<impl AsRef<[u8]> + std::ops::Deref<Target = [u8]> + use<>>> {
    response.chunk().await.map_err(transport)
}

pub(super) fn list_path(ep: &Endpoint) -> &'static str {
    match (ep.provider, ep.protocol) {
        (Provider::DeepL, _) => "/v2/usage",
        (Provider::Ollama, Protocol::Native) => "/api/tags",
        (Provider::LmStudio, Protocol::Native) => "/api/v1/models",
        _ => "/models",
    }
}
