use crate::config::{AppSettings, ProviderMode};
use crate::models::{RewriteOutput, RewriteRequest};
use crate::providers::{GeminiProvider, OllamaProvider, ProviderError, RewriteProvider};

/// Coordinates cloud Gemini primary execution with automatic offline Ollama failover.
pub struct HybridRewriteRouter {
    mode: ProviderMode,
    primary_provider: Result<Box<dyn RewriteProvider>, ProviderError>,
    fallback_provider: Result<Box<dyn RewriteProvider>, ProviderError>,
}

impl HybridRewriteRouter {
    /// Constructs a router from live `AppSettings`, reading `GEMINI_API_KEY` if unset in JSON.
    pub fn from_settings(settings: &AppSettings) -> Self {
        let primary_provider: Result<Box<dyn RewriteProvider>, ProviderError> =
            match settings.resolved_gemini_api_key() {
                Some((api_key, _from_env)) => {
                    GeminiProvider::new(api_key, settings.gemini_model.clone())
                        .map(|provider| Box::new(provider) as Box<dyn RewriteProvider>)
                }
                None => Err(ProviderError::MissingCredentials),
            };

        let fallback_provider: Result<Box<dyn RewriteProvider>, ProviderError> =
            OllamaProvider::new(
                &settings.ollama_base_url,
                settings.ollama_model.clone(),
                settings.allow_remote_ollama_url,
            )
            .map(|provider| Box::new(provider) as Box<dyn RewriteProvider>);

        Self {
            mode: settings.provider_mode,
            primary_provider,
            fallback_provider,
        }
    }

    /// Dependency-injected constructor used in unit tests without live HTTP calls.
    pub fn with_providers(
        mode: ProviderMode,
        primary_provider: Result<Box<dyn RewriteProvider>, ProviderError>,
        fallback_provider: Result<Box<dyn RewriteProvider>, ProviderError>,
    ) -> Self {
        Self {
            mode,
            primary_provider,
            fallback_provider,
        }
    }

    /// Executes a rewrite according to the configured `ProviderMode`.
    pub fn rewrite(&self, request: &RewriteRequest) -> Result<RewriteOutput, ProviderError> {
        match self.mode {
            ProviderMode::GeminiOnly => self.run_primary(request),
            ProviderMode::OllamaOnly => self.run_fallback(request),
            ProviderMode::Hybrid => self.run_hybrid(request),
        }
    }

    fn run_primary(&self, request: &RewriteRequest) -> Result<RewriteOutput, ProviderError> {
        let provider = self
            .primary_provider
            .as_ref()
            .map_err(Clone::clone)?;
        provider.rewrite(request)
    }

    fn run_fallback(&self, request: &RewriteRequest) -> Result<RewriteOutput, ProviderError> {
        let provider = self
            .fallback_provider
            .as_ref()
            .map_err(Clone::clone)?;
        provider.rewrite(request)
    }

    fn run_hybrid(&self, request: &RewriteRequest) -> Result<RewriteOutput, ProviderError> {
        let primary_error = match self.run_primary(request) {
            Ok(output) => return Ok(output),
            Err(error) => error,
        };

        if !primary_error.is_fallback_eligible() {
            return Err(primary_error);
        }

        match self.run_fallback(request) {
            Ok(mut fallback_output) => {
                fallback_output.did_fallback_from_gemini = true;
                fallback_output.fallback_reason = Some(summarize_fallback_reason(&primary_error));
                Ok(fallback_output)
            }
            Err(fallback_error) => Err(ProviderError::NetworkUnreachable(format!(
                "Gemini failed ({primary_error}) and offline Ollama fallback failed ({fallback_error}). Configure a Gemini API key in Settings or install/start Ollama (ollama-cuda)."
            ))),
        }
    }
}

fn summarize_fallback_reason(error: &ProviderError) -> String {
    match error {
        ProviderError::MissingCredentials => "no Gemini key configured".to_string(),
        ProviderError::TimedOut(_) => "Gemini timed out".to_string(),
        ProviderError::RateLimited(_) => "Gemini rate limit".to_string(),
        ProviderError::NetworkUnreachable(_) => "offline / network error".to_string(),
        ProviderError::Unauthorized(_) => "Gemini auth error".to_string(),
        ProviderError::InvalidResponse(_) => "Gemini response error".to_string(),
        ProviderError::Configuration(_) => "Gemini config error".to_string(),
    }
}
