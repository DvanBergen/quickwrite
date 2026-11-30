use crate::config::{AppSettings, ProviderMode};
use crate::platform::ocr_capture::run_piped_command;
use crate::providers::{GeminiProvider, ProviderError};

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const MAX_OCR_TEXT_OUTPUT_BYTES: usize = 512 * 1024;
const MAX_PREPROCESSED_PNG_BYTES: usize = 16 * 1024 * 1024;
const DARK_THEME_MEAN_LUMA_THRESHOLD: f32 = 0.45;

/// Engine that extracted text during a screenshot OCR request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcrBackend {
    Gemini { model_name: String },
    Tesseract,
}

impl OcrBackend {
    pub fn display_label(&self) -> String {
        match self {
            Self::Gemini { model_name } => format!("Gemini ({model_name})"),
            Self::Tesseract => "Tesseract (offline)".to_string(),
        }
    }
}

/// Result returned from hybrid screenshot OCR extraction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrOutput {
    pub extracted_text: String,
    pub backend: OcrBackend,
    pub did_fallback_from_gemini: bool,
}

/// Extracts visible text from PNG bytes using Gemini Vision first, falling back to local Tesseract.
pub fn extract_text_from_png_hybrid(
    settings: &AppSettings,
    png_bytes: &[u8],
) -> Result<OcrOutput, ProviderError> {
    if png_bytes.is_empty() {
        return Err(ProviderError::InvalidResponse(
            "Screenshot image buffer is empty.".to_string(),
        ));
    }

    if settings.provider_mode != ProviderMode::OllamaOnly
        && let Some((api_key, _from_env)) = settings.resolved_gemini_api_key()
    {
        let provider = GeminiProvider::new(api_key, settings.gemini_model.clone())?;
        let base64_png = encode_base64(png_bytes);
        match provider.extract_text_from_base64_png(&base64_png) {
            Ok(raw_text) => {
                let cleaned = clean_ocr_output(&raw_text);
                if cleaned.is_empty() {
                    return Err(ProviderError::InvalidResponse(
                        "No text was detected in the selected region.".to_string(),
                    ));
                }
                return Ok(OcrOutput {
                    extracted_text: cleaned,
                    backend: OcrBackend::Gemini {
                        model_name: settings.gemini_model.clone(),
                    },
                    did_fallback_from_gemini: false,
                });
            }
            Err(gemini_error) if gemini_error.is_fallback_eligible() => {
                let fallback_text = extract_text_with_tesseract(png_bytes)?;
                return Ok(OcrOutput {
                    extracted_text: fallback_text,
                    backend: OcrBackend::Tesseract,
                    did_fallback_from_gemini: true,
                });
            }
            Err(gemini_error) => return Err(gemini_error),
        }
    }

    let tesseract_text = extract_text_with_tesseract(png_bytes)?;
    Ok(OcrOutput {
        extracted_text: tesseract_text,
        backend: OcrBackend::Tesseract,
        did_fallback_from_gemini: false,
    })
}

/// Extracts text offline from PNG bytes using ImageMagick contrast normalization + Tesseract.
pub fn extract_text_with_tesseract(png_bytes: &[u8]) -> Result<String, ProviderError> {
    let preprocessed_bytes = preprocess_png_for_ocr(png_bytes);
    let candidate_input = preprocessed_bytes.as_deref().unwrap_or(png_bytes);

    let raw_bytes = run_piped_command(
        "tesseract",
        &["stdin", "stdout", "-l", "eng", "--psm", "6"],
        candidate_input,
        MAX_OCR_TEXT_OUTPUT_BYTES,
    )
    .map_err(ProviderError::NetworkUnreachable)?;

    let decoded = String::from_utf8(raw_bytes)
        .map_err(|utf_error| ProviderError::InvalidResponse(utf_error.to_string()))?;
    let cleaned = clean_ocr_output(&decoded);
    if cleaned.is_empty() {
        return Err(ProviderError::InvalidResponse(
            "Tesseract found no readable text in the screenshot.".to_string(),
        ));
    }
    Ok(cleaned)
}

/// Encodes arbitrary bytes into standard RFC 4648 Base64 without external dependencies.
pub fn encode_base64(input_bytes: &[u8]) -> String {
    if input_bytes.is_empty() {
        return String::new();
    }

    let encoded_len = input_bytes.len().div_ceil(3) * 4;
    let mut output = String::with_capacity(encoded_len);
    for chunk in input_bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);

        output.push(BASE64_ALPHABET[usize::from(first >> 2)] as char);
        output.push(BASE64_ALPHABET[usize::from(((first & 0x03) << 4) | (second >> 4))] as char);
        if chunk.len() > 1 {
            output.push(
                BASE64_ALPHABET[usize::from(((second & 0x0F) << 2) | (third >> 6))] as char,
            );
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(BASE64_ALPHABET[usize::from(third & 0x3F)] as char);
        } else {
            output.push('=');
        }
    }
    output
}

/// Trims trailing whitespace and strips accidental outer markdown code fences around OCR text.
pub fn clean_ocr_output(raw_text: &str) -> String {
    let trimmed = raw_text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(after_open) = trimmed.strip_prefix("```")
        && let Some(first_newline) = after_open.find('\n')
    {
        let inner = &after_open[(first_newline + 1)..];
        if let Some(stripped) = inner.strip_suffix("```") {
            return stripped.trim().to_string();
        }
    }
    trimmed.to_string()
}

fn preprocess_png_for_ocr(png_bytes: &[u8]) -> Option<Vec<u8>> {
    let mean_bytes = run_piped_command(
        "magick",
        &["png:-", "-colorspace", "Gray", "-format", "%[fx:mean]", "info:"],
        png_bytes,
        128,
    )
    .ok()?;
    let mean_luma: f32 = String::from_utf8_lossy(&mean_bytes).trim().parse().ok()?;
    let is_dark_background = mean_luma < DARK_THEME_MEAN_LUMA_THRESHOLD;

    let mut args = vec!["png:-", "-colorspace", "Gray"];
    if is_dark_background {
        args.push("-negate");
    }
    args.extend(["-resize", "200%", "-normalize", "png:-"]);

    let processed = run_piped_command("magick", &args, png_bytes, MAX_PREPROCESSED_PNG_BYTES).ok()?;
    if processed.is_empty() {
        None
    } else {
        Some(processed)
    }
}
