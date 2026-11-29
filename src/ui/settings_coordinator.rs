use std::env;

use egui::Ui;

use crate::config::{AppSettings, AppTheme, GEMINI_API_KEY_ENV_VAR, SettingsStore};
use crate::ui::settings_panel::{SettingsAction, SettingsPanelState, render_settings_panel};
use crate::ui::theme::{QuickWritePalette, apply_theme};
use crate::ui::worker::{ActiveModelTarget, ModelCatalogState, RewriteWorkerHandle};

/// Owns live settings, draft state, theme switching, and model-catalog synchronization.
pub struct SettingsCoordinator {
    pub settings: AppSettings,
    pub draft_settings: AppSettings,
    pub settings_store: SettingsStore,
    pub is_open: bool,
    pub show_api_key: bool,
    pub status_message: Option<String>,
    pub model_catalog: ModelCatalogState,
}

impl SettingsCoordinator {
    pub fn new(settings: AppSettings, settings_store: SettingsStore, is_open: bool) -> Self {
        Self {
            draft_settings: settings.clone(),
            settings,
            settings_store,
            is_open,
            show_api_key: false,
            status_message: None,
            model_catalog: ModelCatalogState::default(),
        }
    }

    pub fn active_theme(&self) -> AppTheme {
        if self.is_open {
            self.draft_settings.theme
        } else {
            self.settings.theme
        }
    }

    pub fn open(
        &mut self,
        worker: &RewriteWorkerHandle,
        is_interactive: bool,
        ctx: &egui::Context,
    ) {
        self.is_open = true;
        self.status_message = None;
        self.draft_settings = self.settings.clone();
        if is_interactive {
            self.model_catalog
                .auto_scan_if_needed(worker, &self.draft_settings, true, ctx);
        }
    }

    pub fn close(&mut self, ctx: &egui::Context) {
        self.is_open = false;
        self.status_message = None;
        self.draft_settings = self.settings.clone();
        apply_theme(ctx, self.settings.theme);
    }

    pub fn active_footer_model_state(&self) -> (ActiveModelTarget, &str, Vec<String>, bool) {
        let has_gemini_key = self.settings.resolved_gemini_api_key().is_some();
        let target = ActiveModelTarget::from_mode(self.settings.provider_mode, has_gemini_key);
        let active_id = match target {
            ActiveModelTarget::Gemini => self.settings.gemini_model.as_str(),
            ActiveModelTarget::Ollama => self.settings.ollama_model.as_str(),
        };
        let selectable_ids = self.model_catalog.selectable_ids_for_target(
            target,
            &self.settings.gemini_model,
            &self.settings.ollama_model,
        );
        let is_scanning = self.model_catalog.is_scanning_target(target);
        (target, active_id, selectable_ids, is_scanning)
    }

    pub fn select_active_model(
        &mut self,
        next_model_id: &str,
        target: ActiveModelTarget,
    ) -> Result<(), String> {
        let trimmed = next_model_id.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        match target {
            ActiveModelTarget::Gemini => {
                self.settings.gemini_model = trimmed.to_string();
                self.draft_settings.gemini_model = trimmed.to_string();
            }
            ActiveModelTarget::Ollama => {
                self.settings.ollama_model = trimmed.to_string();
                self.draft_settings.ollama_model = trimmed.to_string();
            }
        }
        self.settings_store
            .save(&self.settings)
            .map_err(|save_error| save_error.to_string())
    }

    pub fn render_and_handle(
        &mut self,
        ui: &mut Ui,
        palette: &QuickWritePalette,
        worker: &RewriteWorkerHandle,
        is_interactive: bool,
        ctx: &egui::Context,
    ) {
        let has_env_key = env::var(GEMINI_API_KEY_ENV_VAR)
            .map(|val| !val.trim().is_empty())
            .unwrap_or(false);
        let action = render_settings_panel(
            ui,
            palette,
            SettingsPanelState {
                draft_settings: &mut self.draft_settings,
                show_api_key: &mut self.show_api_key,
                catalog: &self.model_catalog,
                status_message: self.status_message.as_deref(),
                has_env_api_key: has_env_key,
            },
        );
        self.handle_action(action, worker, is_interactive, ctx);
    }

    fn handle_action(
        &mut self,
        action: SettingsAction,
        worker: &RewriteWorkerHandle,
        is_interactive: bool,
        ctx: &egui::Context,
    ) {
        match action {
            SettingsAction::None => {}
            SettingsAction::BackToWorkspace => self.close(ctx),
            SettingsAction::ThemeChanged(next_theme) => apply_theme(ctx, next_theme),
            SettingsAction::DetectGeminiModels => {
                self.status_message = None;
                match self.draft_settings.resolved_gemini_api_key() {
                    Some((api_key, _from_env)) => {
                        self.model_catalog.trigger_gemini_scan(worker, api_key, ctx);
                    }
                    None => {
                        self.model_catalog.gemini_scan_status =
                            "Add a Gemini API key first.".to_string();
                    }
                }
            }
            SettingsAction::DetectOllamaModels => {
                self.status_message = None;
                self.model_catalog.trigger_ollama_scan(
                    worker,
                    &self.draft_settings.ollama_base_url,
                    self.draft_settings.allow_remote_ollama_url,
                    ctx,
                );
            }
            SettingsAction::SaveSettings => {
                let previous_key = self.settings.gemini_api_key.clone();
                match self.settings_store.save(&self.draft_settings) {
                    Ok(()) => {
                        self.settings = self.draft_settings.clone();
                        apply_theme(ctx, self.settings.theme);
                        self.status_message =
                            Some("Saved settings cleanly (0600).".to_string());
                        if previous_key != self.settings.gemini_api_key {
                            self.model_catalog.has_scanned_gemini = false;
                        }
                        if is_interactive {
                            self.model_catalog
                                .auto_scan_if_needed(worker, &self.settings, true, ctx);
                        }
                    }
                    Err(save_error) => self.status_message = Some(save_error.to_string()),
                }
            }
        }
    }
}
