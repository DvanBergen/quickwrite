use std::env;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Environment variable checked when `gemini_api_key` is empty in saved settings.
pub const GEMINI_API_KEY_ENV_VAR: &str = "GEMINI_API_KEY";

/// Default cloud Gemini model optimized for sub-second inline rewrites.
pub const DEFAULT_GEMINI_MODEL: &str = "gemini-3.5-flash-lite";

/// Default local Ollama daemon endpoint bound to loopback.
pub const DEFAULT_OLLAMA_BASE_URL: &str = "http://127.0.0.1:11434";

/// Default local Ollama model recommended for RTX 4080 SUPER fallback.
pub const DEFAULT_OLLAMA_MODEL: &str = "gemma3:12b";

/// Minimum delay in milliseconds before emitting synthetic paste after closing overlay.
pub const MIN_PASTE_DELAY_MS: u64 = 40;

/// Maximum delay in milliseconds before emitting synthetic paste after closing overlay.
pub const MAX_PASTE_DELAY_MS: u64 = 1_000;

/// Default delay in milliseconds after closing overlay so Niri restores target focus cleanly.
pub const DEFAULT_PASTE_DELAY_MS: u64 = 120;

const CONFIG_DIR_NAME: &str = "quickwrite";
const CONFIG_FILE_NAME: &str = "config.json";
const TEMP_CONFIG_FILE_NAME: &str = "config.json.tmp";
const CONFIG_DIR_MODE: u32 = 0o700;
const CONFIG_FILE_MODE: u32 = 0o600;
const MAX_CONFIG_FILE_BYTES: u64 = 128 * 1024;

/// Routing strategy across cloud Gemini and offline local Ollama.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProviderMode {
    #[default]
    Hybrid,
    GeminiOnly,
    OllamaOnly,
}

impl ProviderMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Hybrid => "Hybrid (Gemini + Ollama fallback)",
            Self::GeminiOnly => "Gemini only",
            Self::OllamaOnly => "Ollama only (offline)",
        }
    }
}

/// Canonical color themes supported by QuickWrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppTheme {
    #[default]
    MochaDark,
    NatureLight,
    RusticDark,
}

impl AppTheme {
    pub const ALL: [Self; 3] = [Self::MochaDark, Self::NatureLight, Self::RusticDark];

    pub fn label(self) -> &'static str {
        match self {
            Self::MochaDark => "Mocha Dark",
            Self::NatureLight => "Fresh Nature",
            Self::RusticDark => "Autumn Hearth",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "mocha" | "mocha_dark" | "dark" => Some(Self::MochaDark),
            "nature" | "nature_light" | "fresh_nature" | "light" => Some(Self::NatureLight),
            "hearth" | "rustic" | "rustic_dark" => Some(Self::RusticDark),
            _ => None,
        }
    }
}

/// Persistent user settings for QuickWrite.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub provider_mode: ProviderMode,
    pub gemini_api_key: String,
    pub gemini_model: String,
    pub ollama_base_url: String,
    pub ollama_model: String,
    pub allow_remote_ollama_url: bool,
    pub theme: AppTheme,
    pub should_auto_paste: bool,
    pub should_restore_clipboard: bool,
    pub paste_delay_ms: u64,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            provider_mode: ProviderMode::Hybrid,
            gemini_api_key: String::new(),
            gemini_model: DEFAULT_GEMINI_MODEL.to_string(),
            ollama_base_url: DEFAULT_OLLAMA_BASE_URL.to_string(),
            ollama_model: DEFAULT_OLLAMA_MODEL.to_string(),
            allow_remote_ollama_url: false,
            theme: AppTheme::MochaDark,
            should_auto_paste: true,
            should_restore_clipboard: true,
            paste_delay_ms: DEFAULT_PASTE_DELAY_MS,
        }
    }
}

impl fmt::Debug for AppSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key_status = if self.gemini_api_key.trim().is_empty() {
            "[EMPTY]"
        } else {
            "[REDACTED]"
        };
        formatter
            .debug_struct("AppSettings")
            .field("provider_mode", &self.provider_mode)
            .field("gemini_api_key", &key_status)
            .field("gemini_model", &self.gemini_model)
            .field("ollama_base_url", &self.ollama_base_url)
            .field("ollama_model", &self.ollama_model)
            .field("allow_remote_ollama_url", &self.allow_remote_ollama_url)
            .field("theme", &self.theme)
            .field("should_auto_paste", &self.should_auto_paste)
            .field("should_restore_clipboard", &self.should_restore_clipboard)
            .field("paste_delay_ms", &self.paste_delay_ms)
            .finish()
    }
}

impl AppSettings {
    /// Resolves Gemini credentials from saved settings first, then `GEMINI_API_KEY` env var.
    pub fn resolved_gemini_api_key(&self) -> Option<(String, bool)> {
        let configured = self.gemini_api_key.trim();
        if !configured.is_empty() {
            return Some((configured.to_string(), false));
        }
        let env_value = env::var(GEMINI_API_KEY_ENV_VAR).ok()?;
        let trimmed_env = env_value.trim();
        if trimmed_env.is_empty() {
            return None;
        }
        Some((trimmed_env.to_string(), true))
    }

    /// Normalizes mutable user fields after deserialization or UI edits.
    pub fn clamp_fields(&mut self) {
        self.paste_delay_ms = self
            .paste_delay_ms
            .clamp(MIN_PASTE_DELAY_MS, MAX_PASTE_DELAY_MS);
        let trimmed_gemini = self.gemini_model.trim();
        if trimmed_gemini.is_empty() || trimmed_gemini == "gemini-2.5-flash-lite" {
            self.gemini_model = DEFAULT_GEMINI_MODEL.to_string();
        } else if trimmed_gemini == "gemini-2.5-flash" || trimmed_gemini == "gemini-2.5-pro" {
            self.gemini_model = "gemini-3.8-flash".to_string();
        }
        if self.ollama_model.trim().is_empty() {
            self.ollama_model = DEFAULT_OLLAMA_MODEL.to_string();
        }
        if self.ollama_base_url.trim().is_empty() {
            self.ollama_base_url = DEFAULT_OLLAMA_BASE_URL.to_string();
        }
    }
}

/// Errors returned while loading, validating, or saving persistent settings.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("Unable to resolve user configuration directory.")]
    ConfigDirectoryUnavailable,
    #[error("Failed to read or write configuration file: {0}")]
    Io(#[from] std::io::Error),
    #[error("Configuration file is corrupted JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Configuration file exceeds safety limit of {MAX_CONFIG_FILE_BYTES} bytes.")]
    FileTooLarge,
    #[error("Invalid Ollama URL: {0}")]
    InvalidOllamaUrl(String),
}

/// Validates and normalizes the Ollama HTTP endpoint while guarding against SSRF.
pub fn validate_ollama_url(raw_url: &str, allow_remote: bool) -> Result<String, ConfigError> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(ConfigError::InvalidOllamaUrl(
            "URL cannot be empty.".to_string(),
        ));
    }

    let (scheme, authority_and_path) = if let Some(rest) = trimmed.strip_prefix("http://") {
        ("http", rest)
    } else if let Some(rest) = trimmed.strip_prefix("https://") {
        ("https", rest)
    } else {
        return Err(ConfigError::InvalidOllamaUrl(
            "Only http:// and https:// URLs are permitted.".to_string(),
        ));
    };

    let authority = authority_and_path.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(ConfigError::InvalidOllamaUrl(
            "URL must specify a valid host without embedded credentials.".to_string(),
        ));
    }

    let host = extract_host_from_authority(authority);
    if host.is_empty() {
        return Err(ConfigError::InvalidOllamaUrl(
            "URL host cannot be empty.".to_string(),
        ));
    }

    let is_loopback =
        host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1";
    if !allow_remote && !is_loopback {
        return Err(ConfigError::InvalidOllamaUrl(
            "Remote Ollama hosts are blocked by default; enable remote access explicitly in Settings or use 127.0.0.1 / localhost.".to_string(),
        ));
    }

    Ok(format!("{scheme}://{authority_and_path}"))
}

fn extract_host_from_authority(authority: &str) -> &str {
    if let Some(after_open_bracket) = authority.strip_prefix('[') {
        return after_open_bracket.split(']').next().unwrap_or("");
    }
    authority.split(':').next().unwrap_or("")
}

/// Manages loading and saving `AppSettings` with `0600` private permissions.
pub struct SettingsStore {
    config_file_path: PathBuf,
}

impl SettingsStore {
    /// Initializes a `SettingsStore` under `$XDG_CONFIG_HOME/quickwrite/config.json`.
    pub fn new_default() -> Result<Self, ConfigError> {
        let base_config_dir = dirs::config_dir().ok_or(ConfigError::ConfigDirectoryUnavailable)?;
        Ok(Self::from_directory(base_config_dir.join(CONFIG_DIR_NAME)))
    }

    /// Initializes a `SettingsStore` inside an explicit directory (primarily for tests).
    pub fn from_directory(directory_path: PathBuf) -> Self {
        Self {
            config_file_path: directory_path.join(CONFIG_FILE_NAME),
        }
    }

    /// Absolute path of the persisted JSON file.
    pub fn file_path(&self) -> &Path {
        &self.config_file_path
    }

    /// Loads saved settings, or returns defaults when the config file does not yet exist.
    pub fn load(&self) -> Result<AppSettings, ConfigError> {
        if !self.config_file_path.exists() {
            return Ok(AppSettings::default());
        }
        let metadata = fs::metadata(&self.config_file_path)?;
        if metadata.len() > MAX_CONFIG_FILE_BYTES {
            return Err(ConfigError::FileTooLarge);
        }
        let raw_json = fs::read_to_string(&self.config_file_path)?;
        let mut settings: AppSettings = serde_json::from_str(&raw_json)?;
        settings.clamp_fields();
        Ok(settings)
    }

    /// Validates settings and writes `config.json` atomically with `0600` file permissions.
    pub fn save(&self, settings: &AppSettings) -> Result<(), ConfigError> {
        let mut normalized = settings.clone();
        normalized.clamp_fields();
        normalized.ollama_base_url = validate_ollama_url(
            &normalized.ollama_base_url,
            normalized.allow_remote_ollama_url,
        )?;

        let parent_dir = self
            .config_file_path
            .parent()
            .ok_or(ConfigError::ConfigDirectoryUnavailable)?;
        fs::create_dir_all(parent_dir)?;
        fs::set_permissions(parent_dir, fs::Permissions::from_mode(CONFIG_DIR_MODE))?;

        let serialized_json = serde_json::to_string_pretty(&normalized)?;
        let temp_path = parent_dir.join(TEMP_CONFIG_FILE_NAME);
        {
            let mut temp_file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .mode(CONFIG_FILE_MODE)
                .open(&temp_path)?;
            temp_file.write_all(serialized_json.as_bytes())?;
            temp_file.write_all(b"\n")?;
            temp_file.sync_all()?;
        }
        fs::set_permissions(&temp_path, fs::Permissions::from_mode(CONFIG_FILE_MODE))?;
        fs::rename(&temp_path, &self.config_file_path)?;
        Ok(())
    }
}
