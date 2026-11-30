pub mod gemini;
pub mod hybrid;
pub mod ocr;
pub mod ollama;

use std::time::Duration;

use thiserror::Error;
use ureq::Agent;

use crate::models::{RewriteOutput, RewriteRequest};

pub use gemini::{
    GeminiModelOption, GeminiProvider, fetch_gemini_models, parse_gemini_model_list,
};
pub use hybrid::HybridRewriteRouter;
pub use ocr::{
    OcrBackend, OcrOutput, clean_ocr_output, encode_base64, extract_text_from_png_hybrid,
    extract_text_with_tesseract,
};
pub use ollama::{OllamaProvider, fetch_ollama_models};

/// Maximum HTTP response body size accepted from any AI backend.
pub const MAX_HTTP_RESPONSE_BYTES: u64 = 256 * 1024;

/// TCP/TLS connect timeout for cloud Gemini requests.
pub const GEMINI_CONNECT_TIMEOUT_MS: u64 = 2_500;

/// End-to-end timeout for a single Gemini rewrite request.
pub const GEMINI_TOTAL_TIMEOUT_MS: u64 = 15_000;

/// TCP connect timeout for local Ollama loopback requests.
pub const OLLAMA_CONNECT_TIMEOUT_MS: u64 = 1_500;

/// End-to-end timeout for local Ollama generation requests.
pub const OLLAMA_TOTAL_TIMEOUT_MS: u64 = 45_000;

/// Errors returned by `RewriteProvider` implementations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ProviderError {
    #[error("Gemini API key is not configured.")]
    MissingCredentials,
    #[error("Backend is unreachable: {0}")]
    NetworkUnreachable(String),
    #[error("Request timed out: {0}")]
    TimedOut(String),
    #[error("Provider rejected credentials or permissions: {0}")]
    Unauthorized(String),
    #[error("Provider rate limit or quota reached: {0}")]
    RateLimited(String),
    #[error("Provider returned an unusable response: {0}")]
    InvalidResponse(String),
    #[error("Provider configuration error: {0}")]
    Configuration(String),
}

impl ProviderError {
    /// Returns true when Hybrid mode should automatically fail over to offline Ollama.
    pub fn is_fallback_eligible(&self) -> bool {
        matches!(
            self,
            Self::MissingCredentials
                | Self::NetworkUnreachable(_)
                | Self::TimedOut(_)
                | Self::RateLimited(_)
        )
    }
}

/// Polymorphic contract for cloud and local text-rewriting engines.
pub trait RewriteProvider: Send + Sync {
    fn display_name(&self) -> &str;
    fn rewrite(&self, request: &RewriteRequest) -> Result<RewriteOutput, ProviderError>;
}

/// Builds a bounded `ureq::Agent` shared across cloud and local HTTP providers.
pub(crate) fn build_http_agent(connect_timeout_ms: u64, total_timeout_ms: u64) -> Agent {
    let config = Agent::config_builder()
        .timeout_connect(Some(Duration::from_millis(connect_timeout_ms)))
        .timeout_global(Some(Duration::from_millis(total_timeout_ms)))
        .http_status_as_error(false)
        .build();
    config.into()
}

/// Reads an HTTP response body cleanly up to `MAX_HTTP_RESPONSE_BYTES`.
pub(crate) fn read_bounded_response_text(
    response: &mut ureq::http::Response<ureq::Body>,
) -> Result<String, ProviderError> {
    read_bounded_response_with_limit(response, MAX_HTTP_RESPONSE_BYTES)
}

/// Reads an HTTP response body cleanly up to an explicit byte limit.
pub(crate) fn read_bounded_response_with_limit(
    response: &mut ureq::http::Response<ureq::Body>,
    max_response_bytes: u64,
) -> Result<String, ProviderError> {
    response
        .body_mut()
        .with_config()
        .limit(max_response_bytes)
        .read_to_string()
        .map_err(|read_error| ProviderError::InvalidResponse(read_error.to_string()))
}

/// Maps `ureq::Error` transport variants cleanly to domain `ProviderError` values.
pub(crate) fn map_transport_error(transport_error: ureq::Error) -> ProviderError {
    match transport_error {
        ureq::Error::Timeout(_) => ProviderError::TimedOut(
            "Connection or response exceeded timeout window.".to_string(),
        ),
        other_error => ProviderError::NetworkUnreachable(other_error.to_string()),
    }
}
