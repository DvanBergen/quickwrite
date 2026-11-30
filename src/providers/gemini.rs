use std::collections::HashSet;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::models::{
    ProviderOrigin, RewriteOutput, RewriteRequest, build_system_prompt, build_user_prompt,
    sanitize_model_output,
};
use crate::providers::{
    GEMINI_CONNECT_TIMEOUT_MS, GEMINI_TOTAL_TIMEOUT_MS, ProviderError, RewriteProvider,
    build_http_agent, map_transport_error, read_bounded_response_text,
    read_bounded_response_with_limit,
};

const GEMINI_API_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models";
const GEMINI_GENERATION_TEMPERATURE: f32 = 0.35;
const GEMINI_OCR_TEMPERATURE: f32 = 0.0;
const GEMINI_OCR_SYSTEM_PROMPT: &str = "You are a precise OCR transcription engine. Transcribe ALL visible text, code, numbers, URLs, and punctuation from the image verbatim. Preserve exact line breaks, casing, and symbols. Return ONLY the extracted text without markdown fences or commentary.";
const GEMINI_OCR_USER_PROMPT: &str = "Transcribe all text visible in this image verbatim.";
const GEMINI_MODEL_LIST_PAGE_SIZE: usize = 200;
const GEMINI_MODEL_LIST_TIMEOUT_MS: u64 = 4_000;
const MAX_MODEL_LIST_RESPONSE_BYTES: u64 = 512 * 1024;
const GEMINI_MODEL_RESOURCE_PREFIX: &str = "models/";
const EXCLUDED_GEMINI_MODEL_FAMILIES: [&str; 8] = [
    "embedding",
    "aqa",
    "imagen",
    "veo",
    "tts",
    "audio",
    "robotics",
    "computer-use",
];

/// Discovered Gemini model entry eligible for text rewriting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiModelOption {
    pub model_id: String,
    pub display_name: String,
}

/// Queries Gemini's `/v1beta/models` endpoint with header auth and returns compatible models.
pub fn fetch_gemini_models(api_key: &str) -> Result<Vec<GeminiModelOption>, ProviderError> {
    let trimmed_key = api_key.trim();
    if trimmed_key.is_empty() {
        return Err(ProviderError::MissingCredentials);
    }

    let endpoint_url = format!("{GEMINI_API_BASE_URL}?pageSize={GEMINI_MODEL_LIST_PAGE_SIZE}");
    let agent = build_http_agent(GEMINI_CONNECT_TIMEOUT_MS, GEMINI_MODEL_LIST_TIMEOUT_MS);
    let mut response = agent
        .get(&endpoint_url)
        .header("x-goog-api-key", trimmed_key)
        .call()
        .map_err(map_transport_error)?;

    let status_code = response.status().as_u16();
    let raw_body =
        read_bounded_response_with_limit(&mut response, MAX_MODEL_LIST_RESPONSE_BYTES)?;
    map_gemini_http_error(status_code, &raw_body)?;

    parse_gemini_model_list(&raw_body)
}

/// Parses, filters, deduplicates, and sorts Gemini model entries for text rewriting.
pub fn parse_gemini_model_list(raw_json: &str) -> Result<Vec<GeminiModelOption>, ProviderError> {
    let decoded: GeminiModelListResponse = serde_json::from_str(raw_json)
        .map_err(|parse_error| ProviderError::InvalidResponse(parse_error.to_string()))?;

    let mut seen_model_ids = HashSet::new();
    let mut discovered_models = Vec::new();
    for entry in decoded.models {
        if !supports_generate_content(&entry) {
            continue;
        }
        let cleaned_id = entry
            .name
            .trim()
            .strip_prefix(GEMINI_MODEL_RESOURCE_PREFIX)
            .unwrap_or(entry.name.trim());
        if !is_eligible_text_model(cleaned_id) || !seen_model_ids.insert(cleaned_id.to_string()) {
            continue;
        }
        let display_name = if entry.display_name.trim().is_empty() {
            cleaned_id.to_string()
        } else {
            entry.display_name.trim().to_string()
        };
        discovered_models.push(GeminiModelOption {
            model_id: cleaned_id.to_string(),
            display_name,
        });
    }

    discovered_models.sort_by(|left, right| {
        gemini_family_sort_rank(&left.model_id)
            .cmp(&gemini_family_sort_rank(&right.model_id))
            .then_with(|| left.model_id.cmp(&right.model_id))
    });
    Ok(discovered_models)
}

fn supports_generate_content(entry: &GeminiListedModel) -> bool {
    entry
        .supported_generation_methods
        .iter()
        .any(|method| method == "generateContent")
}

fn is_eligible_text_model(model_id: &str) -> bool {
    if !is_valid_gemini_model(model_id) {
        return false;
    }
    let lowercase_id = model_id.to_ascii_lowercase();
    !EXCLUDED_GEMINI_MODEL_FAMILIES
        .iter()
        .any(|excluded_family| lowercase_id.contains(excluded_family))
}

fn gemini_family_sort_rank(model_id: &str) -> u8 {
    let lowercase_id = model_id.to_ascii_lowercase();
    if lowercase_id.starts_with("gemini-4-") {
        return 0;
    }
    if lowercase_id.starts_with("gemini-3.8-") {
        return 1;
    }
    if lowercase_id.starts_with("gemini-3.5-") {
        return 2;
    }
    if lowercase_id.starts_with("gemini-3.") {
        return 3;
    }
    if lowercase_id.starts_with("gemini-2.5-") {
        return 4;
    }
    5
}

/// Cloud text-rewrite provider calling the Google Gemini REST API with `x-goog-api-key`.
pub struct GeminiProvider {
    api_key: String,
    model_name: String,
}

impl GeminiProvider {
    /// Creates a Gemini provider after validating the credential and model slug.
    pub fn new(api_key: String, model_name: String) -> Result<Self, ProviderError> {
        let trimmed_key = api_key.trim().to_string();
        if trimmed_key.is_empty() {
            return Err(ProviderError::MissingCredentials);
        }
        let trimmed_model = model_name.trim().to_string();
        if !is_valid_gemini_model(&trimmed_model) {
            return Err(ProviderError::Configuration(
                "Invalid Gemini model name.".to_string(),
            ));
        }
        Ok(Self {
            api_key: trimmed_key,
            model_name: trimmed_model,
        })
    }
}

impl RewriteProvider for GeminiProvider {
    fn display_name(&self) -> &str {
        "Gemini"
    }

    fn rewrite(&self, request: &RewriteRequest) -> Result<RewriteOutput, ProviderError> {
        let started_at = Instant::now();
        let endpoint_url = format!("{GEMINI_API_BASE_URL}/{}:generateContent", self.model_name);
        let payload = GeminiGenerateRequest {
            system_instruction: GeminiSystemInstruction {
                parts: [GeminiTextPart {
                    text: build_system_prompt(),
                }],
            },
            contents: [GeminiContentTurn {
                role: "user",
                parts: [GeminiTextPartRef {
                    text: build_user_prompt(request),
                }],
            }],
            generation_config: GeminiGenerationConfig {
                temperature: GEMINI_GENERATION_TEMPERATURE,
            },
        };

        let agent = build_http_agent(GEMINI_CONNECT_TIMEOUT_MS, GEMINI_TOTAL_TIMEOUT_MS);
        let mut response = agent
            .post(&endpoint_url)
            .header("x-goog-api-key", &self.api_key)
            .send_json(&payload)
            .map_err(map_transport_error)?;

        let status_code = response.status().as_u16();
        let body_text = read_bounded_response_text(&mut response)?;
        map_gemini_http_error(status_code, &body_text)?;

        let parsed: GeminiGenerateResponse = serde_json::from_str(&body_text)
            .map_err(|json_error| ProviderError::InvalidResponse(json_error.to_string()))?;
        let raw_output = extract_candidate_text(&parsed)?;
        let rewritten_text = sanitize_model_output(&raw_output, &request.source_text);
        if rewritten_text.trim().is_empty() {
            return Err(ProviderError::InvalidResponse(
                "Gemini returned an empty rewrite.".to_string(),
            ));
        }

        let latency_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(RewriteOutput {
            rewritten_text,
            origin: ProviderOrigin::Gemini {
                model_name: self.model_name.clone(),
            },
            latency_ms,
            did_fallback_from_gemini: false,
            fallback_reason: None,
        })
    }
}

impl GeminiProvider {
    /// Extracts verbatim text from a Base64-encoded PNG image using Gemini Vision.
    pub fn extract_text_from_base64_png(
        &self,
        base64_png: &str,
    ) -> Result<String, ProviderError> {
        let endpoint_url = format!("{GEMINI_API_BASE_URL}/{}:generateContent", self.model_name);
        let payload = GeminiOcrRequest {
            system_instruction: GeminiSystemInstruction {
                parts: [GeminiTextPart {
                    text: GEMINI_OCR_SYSTEM_PROMPT,
                }],
            },
            contents: [GeminiOcrContentTurn {
                role: "user",
                parts: (
                    GeminiTextPart {
                        text: GEMINI_OCR_USER_PROMPT,
                    },
                    GeminiInlineImagePart {
                        inline_data: GeminiInlineData {
                            mime_type: "image/png",
                            data: base64_png,
                        },
                    },
                ),
            }],
            generation_config: GeminiGenerationConfig {
                temperature: GEMINI_OCR_TEMPERATURE,
            },
        };

        let agent = build_http_agent(GEMINI_CONNECT_TIMEOUT_MS, GEMINI_TOTAL_TIMEOUT_MS);
        let mut response = agent
            .post(&endpoint_url)
            .header("x-goog-api-key", &self.api_key)
            .send_json(&payload)
            .map_err(map_transport_error)?;

        let status_code = response.status().as_u16();
        let body_text = read_bounded_response_text(&mut response)?;
        map_gemini_http_error(status_code, &body_text)?;

        let parsed: GeminiGenerateResponse = serde_json::from_str(&body_text)
            .map_err(|json_error| ProviderError::InvalidResponse(json_error.to_string()))?;
        extract_candidate_text(&parsed)
    }
}

fn is_valid_gemini_model(model_name: &str) -> bool {
    !model_name.is_empty()
        && !model_name.contains("..")
        && model_name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn extract_candidate_text(response: &GeminiGenerateResponse) -> Result<String, ProviderError> {
    let Some(first_candidate) = response.candidates.first() else {
        return Err(ProviderError::InvalidResponse(
            "No candidate returned by Gemini.".to_string(),
        ));
    };
    let Some(content) = &first_candidate.content else {
        return Err(ProviderError::InvalidResponse(
            "Candidate lacked content parts.".to_string(),
        ));
    };
    let joined: String = content
        .parts
        .iter()
        .filter_map(|part| part.text.as_deref())
        .collect::<Vec<&str>>()
        .join("");
    if joined.trim().is_empty() {
        return Err(ProviderError::InvalidResponse(
            "Candidate content parts were empty.".to_string(),
        ));
    }
    Ok(joined)
}

fn extract_gemini_error_message(raw_body: &str) -> String {
    serde_json::from_str::<GeminiErrorEnvelope>(raw_body)
        .ok()
        .and_then(|envelope| envelope.error.map(|details| details.message))
        .unwrap_or_else(|| "Unexpected Gemini API response.".to_string())
}

fn map_gemini_http_error(status_code: u16, raw_body: &str) -> Result<(), ProviderError> {
    if (200..300).contains(&status_code) {
        return Ok(());
    }
    let api_message = extract_gemini_error_message(raw_body);
    if status_code == 401 || status_code == 403 {
        return Err(ProviderError::Unauthorized(api_message));
    }
    if status_code == 429 {
        return Err(ProviderError::RateLimited(api_message));
    }
    if status_code >= 500 {
        return Err(ProviderError::NetworkUnreachable(format!(
            "HTTP {status_code}: {api_message}"
        )));
    }
    Err(ProviderError::InvalidResponse(format!(
        "HTTP {status_code}: {api_message}"
    )))
}

#[derive(Serialize)]
struct GeminiGenerateRequest<'prompt> {
    system_instruction: GeminiSystemInstruction<'prompt>,
    contents: [GeminiContentTurn; 1],
    #[serde(rename = "generationConfig")]
    generation_config: GeminiGenerationConfig,
}

#[derive(Serialize)]
struct GeminiSystemInstruction<'prompt> {
    parts: [GeminiTextPart<'prompt>; 1],
}

#[derive(Serialize)]
struct GeminiTextPart<'prompt> {
    text: &'prompt str,
}

#[derive(Serialize)]
struct GeminiContentTurn {
    role: &'static str,
    parts: [GeminiTextPartRef; 1],
}

#[derive(Serialize)]
struct GeminiTextPartRef {
    text: String,
}

#[derive(Serialize)]
struct GeminiGenerationConfig {
    temperature: f32,
}

#[derive(Serialize)]
struct GeminiOcrRequest<'payload> {
    system_instruction: GeminiSystemInstruction<'payload>,
    contents: [GeminiOcrContentTurn<'payload>; 1],
    #[serde(rename = "generationConfig")]
    generation_config: GeminiGenerationConfig,
}

#[derive(Serialize)]
struct GeminiOcrContentTurn<'payload> {
    role: &'static str,
    parts: (GeminiTextPart<'payload>, GeminiInlineImagePart<'payload>),
}

#[derive(Serialize)]
struct GeminiInlineImagePart<'payload> {
    inline_data: GeminiInlineData<'payload>,
}

#[derive(Serialize)]
struct GeminiInlineData<'payload> {
    mime_type: &'static str,
    data: &'payload str,
}

#[derive(Deserialize)]
struct GeminiGenerateResponse {
    #[serde(default)]
    candidates: Vec<GeminiCandidate>,
}

#[derive(Deserialize)]
struct GeminiCandidate {
    content: Option<GeminiCandidateContent>,
}

#[derive(Deserialize)]
struct GeminiCandidateContent {
    #[serde(default)]
    parts: Vec<GeminiResponsePart>,
}

#[derive(Deserialize)]
struct GeminiResponsePart {
    text: Option<String>,
}

#[derive(Deserialize)]
struct GeminiErrorEnvelope {
    error: Option<GeminiErrorBody>,
}

#[derive(Deserialize)]
struct GeminiErrorBody {
    message: String,
}

#[derive(Deserialize)]
struct GeminiModelListResponse {
    #[serde(default)]
    models: Vec<GeminiListedModel>,
}

#[derive(Deserialize)]
struct GeminiListedModel {
    #[serde(default)]
    name: String,
    #[serde(default, rename = "displayName")]
    display_name: String,
    #[serde(default, rename = "supportedGenerationMethods")]
    supported_generation_methods: Vec<String>,
}
