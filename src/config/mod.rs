pub mod settings;

pub use settings::{
    AppSettings, AppTheme, ConfigError, DEFAULT_GEMINI_MODEL, DEFAULT_OLLAMA_BASE_URL,
    DEFAULT_OLLAMA_MODEL, DEFAULT_PASTE_DELAY_MS, GEMINI_API_KEY_ENV_VAR, MAX_PASTE_DELAY_MS,
    MIN_PASTE_DELAY_MS, ProviderMode, SettingsStore, validate_ollama_url,
};
