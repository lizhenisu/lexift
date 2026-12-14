use crate::*;
use reqwest::{
    Url,
    header::{HeaderName, HeaderValue},
};
use std::{collections::HashSet, net::IpAddr};

pub(crate) const MAX_HEADERS: usize = 16;
pub(crate) const MAX_MODELS: usize = 256;
pub(crate) const MAX_CATALOG: usize = MAX_MODELS * 6;

pub fn validate_prompt(value: &str) -> Result<()> {
    if !value.contains("{target_language}") || value.len() > 32768 || value.contains('\0') {
        return Err(Error::InvalidPrompt);
    }
    Ok(())
}

pub fn validate_header_name(value: &str) -> Result<()> {
    let name = HeaderName::from_bytes(value.as_bytes()).map_err(|_| Error::InvalidHeader)?;
    if value.len() > 96
        || matches!(
            name.as_str(),
            "host"
                | "content-length"
                | "connection"
                | "upgrade"
                | "te"
                | "trailer"
                | "transfer-encoding"
                | "proxy-authorization"
                | "proxy-authenticate"
                | "proxy-connection"
                | "keep-alive"
                | "content-type"
                | "accept-encoding"
                | "expect"
                | "http2-settings"
        )
    {
        return Err(Error::InvalidHeader);
    }
    Ok(())
}

pub(crate) fn check_secret(value: &Secret) -> Result<&str> {
    let text = std::str::from_utf8(value.expose()).map_err(|_| Error::InvalidSecret)?;
    if text.trim().is_empty()
        || text.chars().any(char::is_control)
        || HeaderValue::from_bytes(value.expose()).is_err()
    {
        return Err(Error::InvalidSecret);
    }
    Ok(text)
}

/// Parse without resolving the host, reject credentials, ambiguous paths and URL rewriting.
pub(crate) fn base_url(input: &str) -> Result<Url> {
    if input.len() > 2048
        || input.contains(['?', '#', '\\', '@'])
        || input.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(Error::InvalidAddress);
    }
    let (scheme, rest) = input.split_once("://").ok_or(Error::InvalidAddress)?;
    let authority = rest.split('/').next().unwrap_or_default();
    if !matches!(scheme, "http" | "https")
        || authority.is_empty()
        || authority.ends_with(':')
        || authority.contains('%')
        || rest.split('/').any(|segment| matches!(segment, "." | ".."))
        || rest.to_ascii_lowercase().contains("%2e")
    {
        return Err(Error::InvalidAddress);
    }
    let url = Url::parse(input).map_err(|_| Error::InvalidAddress)?;
    let host = url.host_str().ok_or(Error::InvalidAddress)?;
    if url.port() == Some(0)
        || !url.username().is_empty()
        || url.password().is_some()
        || (!host.starts_with('[')
            && host.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }))
    {
        return Err(Error::InvalidAddress);
    }
    Ok(url)
}

pub(crate) fn loopback(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        host.trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
    })
}

impl ConnectionDraft {
    pub fn validate(&self) -> Result<()> {
        for (profile, expected) in self.profiles.iter().zip(Protocol::ALL) {
            if profile.protocol != expected || profile.headers.len() > MAX_HEADERS {
                return Err(Error::InvalidHeader);
            }
            let url = base_url(&profile.base_url)?;
            if self.provider == Provider::DeepL
                && (profile.base_url
                    != ConnectionDraft::new(Provider::DeepL).profiles[expected as usize].base_url
                    || self.protocol != Protocol::Native
                    || !profile.headers.is_empty()
                    || profile.authentication != Authentication::Automatic)
            {
                return Err(Error::Unsupported);
            }
            let local = loopback(&url) || url.host_str() == Some("localhost");
            if self.provider == Provider::DeepSeek && url.scheme() != "https" && !local {
                return Err(Error::Insecure);
            }
            let mut names = HashSet::new();
            let mut auth = false;
            for field in &profile.headers {
                validate_header_name(&field.name)?;
                let name = field.name.to_ascii_lowercase();
                if matches!(name.as_str(), "authorization" | "x-api-key") {
                    if auth || profile.authentication != Authentication::Headers {
                        return Err(Error::AuthenticationConflict);
                    }
                    auth = true;
                }
                if !names.insert(name) {
                    return Err(Error::DuplicateHeader);
                }
                if let Some(value) = field.value.as_deref() {
                    check_secret(value).map_err(|_| Error::InvalidHeader)?;
                }
            }
        }
        Ok(())
    }
}
