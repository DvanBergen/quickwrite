use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::config::validate_ollama_url;
use crate::models::{
    ProviderOrigin, RewriteOutput, RewriteRequest, build_system_prompt, build_user_prompt,
    sanitize_model_output,
};
use crate::providers::{
    OLLAMA_CONNECT_TIMEOUT_MS, OLLAMA_TOTAL_TIMEOUT_MS, ProviderError, RewriteProvider,
    build_http_agent, map_transport_error, read_bounded_response_text,
};

const OLLAMA_KEEP_ALIVE_DURATION: &str = "10m";
const OLLAMA_TEMPERATURE: f32 = 0.35;
const OLLAMA_TAGS_TIMEOUT_MS: u64 = 1_500;

/// Offline local LLM provider communicating with an Ollama daemon over loopback HTTP.
pub struct OllamaProvider {
    validated_base_url: String,
    model_name: String,
}

impl OllamaProvider {
    /// Creates an Ollama provider after validating the base URL and model name.
    pub fn new(
        base_url: &str,
        model_name: String,
        allow_remote_ollama_url: bool,
    ) -> Result<Self, ProviderError> {
        let validated_base_url = validate_ollama_url(base_url, allow_remote_ollama_url)
            .map_err(|config_error| ProviderError::Configuration(config_error.to_string()))?;
        let trimmed_model = model_name.trim().to_string();
        if trimmed_model.is_empty() {
            return Err(ProviderError::Configuration(
                "Ollama model name cannot be empty.".to_string(),
            ));
        }
        Ok(Self {
            validated_base_url,
            model_name: trimmed_model,
        })
    }
}

impl RewriteProvider for OllamaProvider {
    fn display_name(&self) -> &str {
        "Ollama"
    }

    fn rewrite(&self, request: &RewriteRequest) -> Result<RewriteOutput, ProviderError> {
        let started_at = Instant::now();
        let endpoint_url = format!("{}/api/chat", self.validated_base_url);
        let payload = OllamaChatRequest {
            model: &self.model_name,
            stream: false,
            keep_alive: OLLAMA_KEEP_ALIVE_DURATION,
            messages: [
                OllamaChatMessage {
                    role: "system",
                    content: build_system_prompt().to_string(),
                },
                OllamaChatMessage {
                    role: "user",
                    content: build_user_prompt(request),
                },
            ],
            options: OllamaChatOptions {
                temperature: OLLAMA_TEMPERATURE,
            },
        };

        let agent = build_http_agent(OLLAMA_CONNECT_TIMEOUT_MS, OLLAMA_TOTAL_TIMEOUT_MS);
        let mut response = agent
            .post(&endpoint_url)
            .send_json(&payload)
            .map_err(map_transport_error)?;

        let status_code = response.status().as_u16();
        let body_text = read_bounded_response_text(&mut response)?;
        if status_code >= 400 {
            let error_msg = serde_json::from_str::<OllamaErrorResponse>(&body_text)
                .ok()
                .and_then(|err| err.error)
                .unwrap_or_else(|| format!("HTTP {status_code}"));
            return Err(ProviderError::InvalidResponse(error_msg));
        }

        let parsed: OllamaChatResponse = serde_json::from_str(&body_text)
            .map_err(|json_error| ProviderError::InvalidResponse(json_error.to_string()))?;
        let raw_content = parsed
            .message
            .map(|msg| msg.content)
            .unwrap_or_default();
        let rewritten_text = sanitize_model_output(&raw_content, &request.source_text);
        if rewritten_text.trim().is_empty() {
            return Err(ProviderError::InvalidResponse(
                "Ollama returned an empty rewrite.".to_string(),
            ));
        }

        let latency_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(RewriteOutput {
            rewritten_text,
            origin: ProviderOrigin::Ollama {
                model_name: self.model_name.clone(),
            },
            latency_ms,
            did_fallback_from_gemini: false,
            fallback_reason: None,
        })
    }
}

/// Queries the local Ollama `/api/tags` endpoint to discover installed models.
pub fn fetch_ollama_models(
    base_url: &str,
    allow_remote_ollama_url: bool,
) -> Result<Vec<String>, ProviderError> {
    let validated_base_url = validate_ollama_url(base_url, allow_remote_ollama_url)
        .map_err(|config_error| ProviderError::Configuration(config_error.to_string()))?;
    let endpoint_url = format!("{validated_base_url}/api/tags");
    let agent = build_http_agent(OLLAMA_CONNECT_TIMEOUT_MS, OLLAMA_TAGS_TIMEOUT_MS);
    let mut response = agent
        .get(&endpoint_url)
        .call()
        .map_err(map_transport_error)?;

    let status_code = response.status().as_u16();
    let body_text = read_bounded_response_text(&mut response)?;
    if status_code >= 400 {
        return Err(ProviderError::InvalidResponse(format!("HTTP {status_code}")));
    }

    let parsed: OllamaTagsResponse = serde_json::from_str(&body_text)
        .map_err(|json_error| ProviderError::InvalidResponse(json_error.to_string()))?;
    Ok(parsed.models.into_iter().map(|entry| entry.name).collect())
}

#[derive(Serialize)]
struct OllamaChatRequest<'model> {
    model: &'model str,
    stream: bool,
    keep_alive: &'static str,
    messages: [OllamaChatMessage; 2],
    options: OllamaChatOptions,
}

#[derive(Serialize)]
struct OllamaChatMessage {
    role: &'static str,
    content: String,
}

#[derive(Serialize)]
struct OllamaChatOptions {
    temperature: f32,
}

#[derive(Deserialize)]
struct OllamaChatResponse {
    message: Option<OllamaResponseMessage>,
}

#[derive(Deserialize)]
struct OllamaResponseMessage {
    content: String,
}

#[derive(Deserialize)]
struct OllamaErrorResponse {
    error: Option<String>,
}

#[derive(Deserialize)]
struct OllamaTagsResponse {
    #[serde(default)]
    models: Vec<OllamaTagModel>,
}

#[derive(Deserialize)]
struct OllamaTagModel {
    name: String,
}
