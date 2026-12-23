//! Translation service contracts. Network and credential operations belong on
//! bounded background workers, never on the application's UI thread.

mod client;
mod config;
mod error;
mod language;
mod model;
mod store;
mod validation;

pub use client::{Client, Prepared, PreparedConnection};
pub use config::{Change, Config, ServiceBinding};
pub use error::{Error, Result};
pub use language::{SourceLanguage, TargetLanguage};
pub use lexift_platform::Secret;
pub use model::*;
pub use store::{ProfileRemoval, Store};
pub use tokio_util::sync::CancellationToken as Cancel;
pub use validation::{validate_header_name, validate_prompt};

/// Explicit opt-in only. Legacy variables and .env files are never consulted.
pub const DEEPSEEK_KEY_ENV: &str = "LEXIFT_NEXT_DEEPSEEK_API_KEY";

pub struct Request {
    pub text: String,
    pub source: SourceLanguage,
    pub target: TargetLanguage,
}

#[derive(Clone, Eq, PartialEq)]
pub struct Translation {
    pub text: String,
    pub detected: Option<SourceLanguage>,
}
