use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use quickwrite::config::{
    AppSettings, AppTheme, ProviderMode, SettingsStore, validate_ollama_url,
};
use quickwrite::models::{
    DiffKind, ProviderOrigin, RewriteAction, RewriteOutput, RewriteRequest, build_system_prompt,
    build_user_prompt, compute_word_diff, normalize_source_text, sanitize_model_output,
    validate_rewrite_action,
};
use quickwrite::platform::{
    SelectionSource, build_captured_text, is_terminal_app_id, parse_window_id_for_app_id,
};
use quickwrite::providers::{
    HybridRewriteRouter, ProviderError, RewriteProvider, clean_ocr_output, encode_base64,
    parse_gemini_model_list,
};

struct MockProvider {
    name: &'static str,
    response: Result<RewriteOutput, ProviderError>,
}

impl RewriteProvider for MockProvider {
    fn display_name(&self) -> &str {
        self.name
    }

    fn rewrite(&self, _request: &RewriteRequest) -> Result<RewriteOutput, ProviderError> {
        self.response.clone()
    }
}

fn build_temp_config_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), nanos))
}

#[test]
fn prompt_wrapping_preserves_language_rule_and_isolates_source_text() {
    let system_prompt = build_system_prompt();
    assert!(system_prompt.contains("same language"));
    assert!(system_prompt.contains("<source_text>"));

    let request = RewriteRequest {
        source_text: "Hoi team, stuur je het rapport nog door?".to_string(),
        action: RewriteAction::MakeFormal,
    };
    let user_prompt = build_user_prompt(&request);
    assert!(user_prompt.contains("professional tone"));
    assert!(user_prompt.contains("<source_text>\nHoi team, stuur je het rapport nog door?\n</source_text>"));
}

#[test]
fn output_sanitizer_strips_thinking_tags_fences_and_unrequested_quotes() {
    let raw = "<think>internal thoughts</think>\n```\n\"Dit is de verbeterde tekst.\"\n```";
    let cleaned = sanitize_model_output(raw, "Dit is slecht tekst.");
    assert_eq!(cleaned, "Dit is de verbeterde tekst.");

    let quoted_original = "\"Keep quotes if input had them.\"";
    let kept = sanitize_model_output("\"Keep quotes when requested.\"", quoted_original);
    assert_eq!(kept, "\"Keep quotes when requested.\"");
}

#[test]
fn input_validation_rejects_empty_text_and_empty_custom_instruction() {
    assert!(normalize_source_text("   \n\t ").is_err());
    assert!(validate_rewrite_action(&RewriteAction::Custom("  ".to_string())).is_err());
    assert!(validate_rewrite_action(&RewriteAction::Custom("Translate to Dutch".to_string())).is_ok());
}

#[test]
fn word_diff_tracks_unchanged_removed_and_added_spans() {
    let segments = compute_word_diff(
        "I am writing to inform you now.",
        "I am writing to update you today.",
    );
    assert!(
        segments
            .iter()
            .any(|seg| seg.kind == DiffKind::Removed && seg.text.contains("inform"))
    );
    assert!(
        segments
            .iter()
            .any(|seg| seg.kind == DiffKind::Added && seg.text.contains("update"))
    );
    assert!(
        segments
            .iter()
            .any(|seg| seg.kind == DiffKind::Unchanged && seg.text.contains("writing"))
    );
}

#[test]
fn settings_store_writes_0600_and_redacts_api_key_from_debug() {
    let temp_dir = build_temp_config_dir("quickwrite_cfg_test");
    let store = SettingsStore::from_directory(temp_dir.clone());

    let settings = AppSettings {
        gemini_api_key: "example-redacted-test-credential-000".to_string(),
        theme: AppTheme::NatureLight,
        paste_delay_ms: 5_000,
        ..AppSettings::default()
    };

    let debug_output = format!("{settings:?}");
    assert!(!debug_output.contains("example-redacted-test-credential-000"));
    assert!(debug_output.contains("[REDACTED]"));

    store.save(&settings).expect("settings save should succeed");
    let mode = fs::metadata(store.file_path())
        .expect("saved config file should exist")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);

    let reloaded = store.load().expect("settings reload should succeed");
    assert_eq!(reloaded.theme, AppTheme::NatureLight);
    assert_eq!(reloaded.gemini_api_key, "example-redacted-test-credential-000");
    assert_eq!(reloaded.paste_delay_ms, 1_000);

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn ollama_url_validator_blocks_remote_hosts_unless_explicitly_enabled() {
    assert!(validate_ollama_url("http://127.0.0.1:11434", false).is_ok());
    assert!(validate_ollama_url("http://localhost:11434/", false).is_ok());
    assert!(validate_ollama_url("http://[::1]:11434", false).is_ok());
    assert!(validate_ollama_url("http://198.51.100.50:11434", false).is_err());
    assert!(validate_ollama_url("http://169.254.169.254", false).is_err());
    assert!(validate_ollama_url("file:///etc/passwd", true).is_err());
    assert!(validate_ollama_url("http://198.51.100.50:11434", true).is_ok());
}

#[test]
fn niri_terminal_detection_distinguishes_terminals_from_browsers() {
    assert!(is_terminal_app_id("com.mitchellh.ghostty"));
    assert!(is_terminal_app_id("Alacritty"));
    assert!(is_terminal_app_id("kitty"));
    assert!(!is_terminal_app_id("librewolf"));
    assert!(!is_terminal_app_id("discord"));
}

#[test]
fn hybrid_router_uses_primary_when_healthy_and_falls_back_when_offline() {
    let request = RewriteRequest {
        source_text: "Test input".to_string(),
        action: RewriteAction::Proofread,
    };

    let happy_router = HybridRewriteRouter::with_providers(
        ProviderMode::Hybrid,
        Ok(Box::new(MockProvider {
            name: "Gemini",
            response: Ok(RewriteOutput {
                rewritten_text: "Test input.".to_string(),
                origin: ProviderOrigin::Gemini {
                    model_name: "gemini-3.5-flash-lite".to_string(),
                },
                latency_ms: 140,
                did_fallback_from_gemini: false,
                fallback_reason: None,
            }),
        })),
        Ok(Box::new(MockProvider {
            name: "Ollama",
            response: Err(ProviderError::NetworkUnreachable("offline".to_string())),
        })),
    );
    let happy_output = happy_router
        .rewrite(&request)
        .expect("primary rewrite should succeed");
    assert!(!happy_output.did_fallback_from_gemini);
    assert_eq!(
        happy_output.origin,
        ProviderOrigin::Gemini {
            model_name: "gemini-3.5-flash-lite".to_string()
        }
    );

    let fallback_router = HybridRewriteRouter::with_providers(
        ProviderMode::Hybrid,
        Ok(Box::new(MockProvider {
            name: "Gemini",
            response: Err(ProviderError::NetworkUnreachable("no internet".to_string())),
        })),
        Ok(Box::new(MockProvider {
            name: "Ollama",
            response: Ok(RewriteOutput {
                rewritten_text: "Test input fixed.".to_string(),
                origin: ProviderOrigin::Ollama {
                    model_name: "gemma3:12b".to_string(),
                },
                latency_ms: 420,
                did_fallback_from_gemini: false,
                fallback_reason: None,
            }),
        })),
    );
    let fallback_output = fallback_router
        .rewrite(&request)
        .expect("fallback rewrite should succeed");
    assert!(fallback_output.did_fallback_from_gemini);
    assert!(fallback_output.fallback_reason.is_some());
    assert_eq!(
        fallback_output.origin,
        ProviderOrigin::Ollama {
            model_name: "gemma3:12b".to_string()
        }
    );
}

#[test]
fn gemini_only_mode_surfaces_auth_failure_without_fallback() {
    let request = RewriteRequest {
        source_text: "Test input".to_string(),
        action: RewriteAction::Shorten,
    };
    let router = HybridRewriteRouter::with_providers(
        ProviderMode::GeminiOnly,
        Ok(Box::new(MockProvider {
            name: "Gemini",
            response: Err(ProviderError::Unauthorized("API key invalid".to_string())),
        })),
        Ok(Box::new(MockProvider {
            name: "Ollama",
            response: Ok(RewriteOutput {
                rewritten_text: "Should not be called".to_string(),
                origin: ProviderOrigin::Ollama {
                    model_name: "gemma3:12b".to_string(),
                },
                latency_ms: 100,
                did_fallback_from_gemini: false,
                fallback_reason: None,
            }),
        })),
    );

    let err = router
        .rewrite(&request)
        .expect_err("bad credentials should not mask auth errors");
    assert!(matches!(err, ProviderError::Unauthorized(_)));
}

#[test]
fn legacy_gemini_2_5_model_migrates_automatically_on_load() {
    let temp_dir = build_temp_config_dir("quickwrite_legacy_migration");
    fs::create_dir_all(&temp_dir).expect("temp dir creation should succeed");
    let store = SettingsStore::from_directory(temp_dir.clone());
    fs::write(
        store.file_path(),
        r#"{"gemini_model":"gemini-2.5-flash-lite"}"#,
    )
    .expect("fixture config write should succeed");

    let loaded = store.load().expect("legacy config load should succeed");
    assert_eq!(loaded.gemini_model, "gemini-3.5-flash-lite");

    fs::write(store.file_path(), r#"{"gemini_model":"gemini-2.5-flash"}"#)
        .expect("fixture flash write should succeed");
    let loaded_flash = store.load().expect("legacy flash load should succeed");
    assert_eq!(loaded_flash.gemini_model, "gemini-3.8-flash");

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn gemini_model_list_parser_filters_generate_content_and_sorts_newest_first() {
    let sample_payload = r#"{
        "models": [
            {
                "name": "models/gemini-2.5-flash",
                "displayName": "Gemini 2.5 Flash",
                "supportedGenerationMethods": ["generateContent", "countTokens"]
            },
            {
                "name": "models/gemini-embedding-001",
                "displayName": "Gemini Embedding 001",
                "supportedGenerationMethods": ["generateContent", "embedContent"]
            },
            {
                "name": "models/gemini-3.5-flash-lite",
                "displayName": "Gemini 3.5 Flash-Lite",
                "supportedGenerationMethods": ["generateContent"]
            },
            {
                "name": "models/imagen-3.0-generate-002",
                "displayName": "Imagen 3",
                "supportedGenerationMethods": ["generateContent"]
            },
            {
                "name": "models/gemini-4-hydrogen",
                "displayName": "Gemini 4 Hydrogen",
                "supportedGenerationMethods": ["generateContent"]
            },
            {
                "name": "models/text-embedding-004",
                "displayName": "Text Embedding 004",
                "supportedGenerationMethods": ["embedContent"]
            },
            {
                "name": "models/gemini-3.5-flash-lite",
                "displayName": "Duplicate Flash-Lite",
                "supportedGenerationMethods": ["generateContent"]
            },
            {
                "name": "models/gemini-3.8-flash",
                "displayName": "Gemini 3.8 Flash",
                "supportedGenerationMethods": ["generateContent"]
            },
            {
                "name": "models/gemini-3.0-pro",
                "displayName": "Gemini 3.0 Pro",
                "supportedGenerationMethods": ["generateContent"]
            },
            {
                "name": "models/gemini-2.5-flash-preview-tts",
                "displayName": "Gemini 2.5 TTS",
                "supportedGenerationMethods": ["generateContent"]
            },
            {
                "name": "models/veo-2.0-generate-001",
                "displayName": "Veo 2",
                "supportedGenerationMethods": ["generateContent"]
            },
            {
                "name": "models/invalid..model",
                "displayName": "Bad Path Model",
                "supportedGenerationMethods": ["generateContent"]
            },
            {
                "name": "models/gemma-3-27b-it",
                "displayName": "Gemma 3 27B",
                "supportedGenerationMethods": ["generateContent"]
            }
        ]
    }"#;

    let parsed_models =
        parse_gemini_model_list(sample_payload).expect("valid Gemini catalog JSON should parse");
    let parsed_ids: Vec<&str> = parsed_models
        .iter()
        .map(|entry| entry.model_id.as_str())
        .collect();

    assert_eq!(
        parsed_ids,
        vec![
            "gemini-4-hydrogen",
            "gemini-3.8-flash",
            "gemini-3.5-flash-lite",
            "gemini-3.0-pro",
            "gemini-2.5-flash",
            "gemma-3-27b-it",
        ]
    );
}

#[test]
fn captured_text_keeps_both_selection_and_clipboard_buffers() {
    let both = build_captured_text(
        Some("https://example.invalid/status".to_string()),
        Some("Please review this draft.".to_string()),
    );
    assert_eq!(both.source, SelectionSource::PrimarySelection);
    assert_eq!(both.text, "https://example.invalid/status");
    assert_eq!(both.selection_text.as_deref(), Some("https://example.invalid/status"));
    assert_eq!(both.clipboard_text.as_deref(), Some("Please review this draft."));
    assert_eq!(both.previous_clipboard.as_deref(), Some("Please review this draft."));

    let clipboard_only = build_captured_text(None, Some("Copied draft text".to_string()));
    assert_eq!(clipboard_only.source, SelectionSource::Clipboard);
    assert_eq!(clipboard_only.text, "Copied draft text");
    assert!(clipboard_only.selection_text.is_none());
    assert_eq!(clipboard_only.clipboard_text.as_deref(), Some("Copied draft text"));

    let selection_only = build_captured_text(Some("Highlighted text".to_string()), None);
    assert_eq!(selection_only.source, SelectionSource::PrimarySelection);
    assert_eq!(selection_only.selection_text.as_deref(), Some("Highlighted text"));
    assert!(selection_only.clipboard_text.is_none());

    let empty = build_captured_text(Some("   ".to_string()), None);
    assert_eq!(empty.source, SelectionSource::Empty);
    assert!(empty.text.is_empty());
    assert!(empty.selection_text.is_none());
    assert!(empty.clipboard_text.is_none());
}

#[test]
fn niri_windows_parser_extracts_existing_quickwrite_window_id() {
    let niri_windows_json = r#"{"Ok":{"Windows":[
        {"id":17,"title":"Shell","app_id":"com.mitchellh.ghostty","pid":101},
        {"id":42,"title":"QuickWrite","app_id":"quickwrite","pid":202}
    ]}}"#;
    assert_eq!(parse_window_id_for_app_id(niri_windows_json, "quickwrite"), Some(42));
    assert_eq!(parse_window_id_for_app_id(niri_windows_json, "QUICKWRITE"), Some(42));
    assert_eq!(parse_window_id_for_app_id(niri_windows_json, "missing-app"), None);
}

#[test]
fn base64_encoder_matches_rfc4648_vectors() {
    assert_eq!(encode_base64(b""), "");
    assert_eq!(encode_base64(b"f"), "Zg==");
    assert_eq!(encode_base64(b"fo"), "Zm8=");
    assert_eq!(encode_base64(b"foo"), "Zm9v");
    assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
    assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
}

#[test]
fn ocr_output_cleaner_strips_markdown_fences_and_preserves_inner_lines() {
    let fenced = "```text\nERROR: line 1\n  at: object.cpp:1644\n```";
    assert_eq!(
        clean_ocr_output(fenced),
        "ERROR: line 1\n  at: object.cpp:1644"
    );
    assert_eq!(
        clean_ocr_output("  plain error 404  \n"),
        "plain error 404"
    );
}
