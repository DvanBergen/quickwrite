use egui::{RichText, ScrollArea, Ui, vec2};

use crate::config::{
    AppSettings, AppTheme, GEMINI_API_KEY_ENV_VAR, MAX_PASTE_DELAY_MS, MIN_PASTE_DELAY_MS,
    ProviderMode,
};
use crate::ui::theme::{
    FONT_SIZE_BODY_PX, FONT_SIZE_SMALL_PX, QuickWritePalette, add_primary_cta,
    add_secondary_button, build_card_frame, paint_card_top_highlight, rich_bold, rich_semibold,
};
use crate::ui::worker::ModelCatalogState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAction {
    None,
    BackToWorkspace,
    SaveSettings,
    DetectGeminiModels,
    DetectOllamaModels,
    ThemeChanged(AppTheme),
}

pub struct SettingsPanelState<'state> {
    pub draft_settings: &'state mut AppSettings,
    pub show_api_key: &'state mut bool,
    pub catalog: &'state ModelCatalogState,
    pub status_message: Option<&'state str>,
    pub has_env_api_key: bool,
}

/// Renders the inline settings view for Gemini credentials, Ollama fallback, theme, and paste options.
pub fn render_settings_panel(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    state: SettingsPanelState<'_>,
) -> SettingsAction {
    let mut action = SettingsAction::None;

    let card_response = build_card_frame(palette, false).show(ui, |card_ui| {
        card_ui.horizontal(|header_ui| {
            header_ui.label(rich_bold("Settings", FONT_SIZE_BODY_PX, palette.text_primary));
            header_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |right_ui| {
                if add_secondary_button(right_ui, palette, "Back", vec2(68.0, 26.0), false)
                    .clicked()
                {
                    action = SettingsAction::BackToWorkspace;
                }
            });
        });

        card_ui.add_space(6.0);
        let max_scroll_height = (card_ui.available_height() - 42.0).max(160.0);

        ScrollArea::vertical()
            .id_salt("settings_scroll_area")
            .max_height(max_scroll_height)
            .show(card_ui, |body_ui| {
                render_provider_mode_section(body_ui, palette, state.draft_settings);
                body_ui.add_space(10.0);
                if render_gemini_section(
                    body_ui,
                    palette,
                    state.draft_settings,
                    state.show_api_key,
                    state.has_env_api_key,
                    state.catalog,
                ) {
                    action = SettingsAction::DetectGeminiModels;
                }
                body_ui.add_space(10.0);
                if render_ollama_section(body_ui, palette, state.draft_settings, state.catalog) {
                    action = SettingsAction::DetectOllamaModels;
                }
                body_ui.add_space(10.0);
                if let Some(next_theme) =
                    render_theme_and_paste_section(body_ui, palette, state.draft_settings)
                {
                    action = SettingsAction::ThemeChanged(next_theme);
                }
            });

        card_ui.add_space(6.0);
        card_ui.horizontal(|footer_ui| {
            if let Some(status_text) = state.status_message {
                footer_ui.label(
                    RichText::new(status_text)
                        .size(FONT_SIZE_SMALL_PX)
                        .color(palette.status_success_ink),
                );
            }
            footer_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |right_ui| {
                if add_primary_cta(right_ui, palette, "Save Settings", vec2(118.0, 30.0), true)
                    .clicked()
                {
                    action = SettingsAction::SaveSettings;
                }
            });
        });
    });
    paint_card_top_highlight(ui.painter(), card_response.response.rect, palette);

    action
}

fn render_provider_mode_section(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    settings: &mut AppSettings,
) {
    ui.label(rich_semibold(
        "AI Routing Mode",
        FONT_SIZE_BODY_PX,
        palette.text_primary,
    ));
    ui.horizontal(|row_ui| {
        for mode in [
            ProviderMode::Hybrid,
            ProviderMode::GeminiOnly,
            ProviderMode::OllamaOnly,
        ] {
            let is_selected = settings.provider_mode == mode;
            if add_secondary_button(row_ui, palette, mode.label(), vec2(96.0, 26.0), is_selected)
                .clicked()
            {
                settings.provider_mode = mode;
            }
        }
    });
}

fn render_gemini_section(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    settings: &mut AppSettings,
    show_api_key: &mut bool,
    has_env_api_key: bool,
    catalog: &ModelCatalogState,
) -> bool {
    let mut should_scan = false;

    ui.label(rich_semibold(
        "Gemini Cloud Primary (Google AI Studio)",
        FONT_SIZE_BODY_PX,
        palette.text_primary,
    ));
    ui.label(
        RichText::new(format!(
            "Claim monthly Google AI Pro credits at aistudio.google.com, or export {GEMINI_API_KEY_ENV_VAR}."
        ))
        .size(FONT_SIZE_SMALL_PX)
        .color(palette.text_muted),
    );
    ui.horizontal(|row_ui| {
        row_ui.label("API Key:");
        let input_width = (row_ui.available_width() - 150.0).max(180.0);
        row_ui.add_sized(
            vec2(input_width, 26.0),
            egui::TextEdit::singleline(&mut settings.gemini_api_key)
                .password(!*show_api_key)
                .hint_text(if has_env_api_key {
                    "Using GEMINI_API_KEY from environment"
                } else {
                    "Paste your Gemini API key"
                }),
        );
        let toggle_label = if *show_api_key { "Hide" } else { "Show" };
        if add_secondary_button(row_ui, palette, toggle_label, vec2(58.0, 26.0), false).clicked()
        {
            *show_api_key = !*show_api_key;
        }
    });

    let selectable_models = catalog.gemini_selectable_options(&settings.gemini_model);
    let has_effective_key = !settings.gemini_api_key.trim().is_empty() || has_env_api_key;
    ui.horizontal(|row_ui| {
        row_ui.label("Model:");
        let combo_width = (row_ui.available_width() - 154.0).max(200.0);
        egui::ComboBox::from_id_salt("gemini_settings_model_combo")
            .width(combo_width)
            .selected_text(settings.gemini_model.as_str())
            .show_ui(row_ui, |combo_ui| {
                for option in &selectable_models {
                    let option_label = if option.display_name == option.model_id
                        || option.display_name.contains(&option.model_id)
                    {
                        option.display_name.clone()
                    } else {
                        format!("{} ({})", option.model_id, option.display_name)
                    };
                    combo_ui.selectable_value(
                        &mut settings.gemini_model,
                        option.model_id.clone(),
                        option_label,
                    );
                }
            });

        let refresh_label = if catalog.is_scanning_gemini {
            "Scanning..."
        } else {
            "Refresh"
        };
        if row_ui
            .add_enabled_ui(!catalog.is_scanning_gemini && has_effective_key, |btn_ui| {
                add_secondary_button(btn_ui, palette, refresh_label, vec2(88.0, 26.0), false)
            })
            .inner
            .clicked()
        {
            should_scan = true;
        }
    });

    ui.horizontal(|row_ui| {
        row_ui.label(
            RichText::new("Custom ID:")
                .size(FONT_SIZE_SMALL_PX)
                .color(palette.text_muted),
        );
        let custom_width = (row_ui.available_width() - 78.0).max(180.0);
        row_ui.add_sized(
            vec2(custom_width, 24.0),
            egui::TextEdit::singleline(&mut settings.gemini_model)
                .hint_text("gemini-3.5-flash-lite"),
        );
    });

    let status_text = if catalog.is_scanning_gemini {
        "Checking available Gemini models..."
    } else if !has_effective_key {
        "Add a Gemini API key and click Refresh to load your account models."
    } else if !catalog.gemini_scan_status.is_empty() {
        catalog.gemini_scan_status.as_str()
    } else {
        "Click Refresh to query live Gemini models."
    };
    let status_color = if catalog.has_scanned_gemini
        && catalog.gemini_models.is_empty()
        && !catalog.is_scanning_gemini
    {
        palette.status_warning_ink
    } else {
        palette.text_muted
    };
    ui.label(
        RichText::new(status_text)
            .size(FONT_SIZE_SMALL_PX)
            .color(status_color),
    );

    should_scan
}

fn render_ollama_section(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    settings: &mut AppSettings,
    catalog: &ModelCatalogState,
) -> bool {
    let mut should_scan = false;

    ui.label(rich_semibold(
        "Offline Local Fallback (Ollama)",
        FONT_SIZE_BODY_PX,
        palette.text_primary,
    ));
    ui.horizontal(|row_ui| {
        row_ui.label("URL:");
        let url_width = (row_ui.available_width() - 134.0).max(200.0);
        row_ui.add_sized(
            vec2(url_width, 26.0),
            egui::TextEdit::singleline(&mut settings.ollama_base_url),
        );
        let refresh_label = if catalog.is_scanning_ollama {
            "Scanning..."
        } else {
            "Refresh"
        };
        if row_ui
            .add_enabled_ui(!catalog.is_scanning_ollama, |btn_ui| {
                add_secondary_button(btn_ui, palette, refresh_label, vec2(88.0, 26.0), false)
            })
            .inner
            .clicked()
        {
            should_scan = true;
        }
    });

    let ollama_options = catalog.ollama_selectable_options(&settings.ollama_model);
    ui.horizontal(|row_ui| {
        row_ui.label("Model:");
        egui::ComboBox::from_id_salt("ollama_settings_model_combo")
            .width(210.0)
            .selected_text(settings.ollama_model.as_str())
            .show_ui(row_ui, |combo_ui| {
                for model_name in &ollama_options {
                    combo_ui.selectable_value(
                        &mut settings.ollama_model,
                        model_name.clone(),
                        model_name,
                    );
                }
            });
        row_ui.label(
            RichText::new("Custom:")
                .size(FONT_SIZE_SMALL_PX)
                .color(palette.text_muted),
        );
        let custom_width = row_ui.available_width().max(110.0);
        row_ui.add_sized(
            vec2(custom_width, 24.0),
            egui::TextEdit::singleline(&mut settings.ollama_model),
        );
    });

    if !catalog.ollama_scan_status.is_empty() || catalog.is_scanning_ollama {
        let status_text = if catalog.is_scanning_ollama {
            "Scanning local Ollama models..."
        } else {
            catalog.ollama_scan_status.as_str()
        };
        ui.label(
            RichText::new(status_text)
                .size(FONT_SIZE_SMALL_PX)
                .color(palette.text_muted),
        );
    }

    ui.checkbox(
        &mut settings.allow_remote_ollama_url,
        "Allow non-localhost Ollama URL (LAN host)",
    );

    should_scan
}

fn render_theme_and_paste_section(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    settings: &mut AppSettings,
) -> Option<AppTheme> {
    let mut switched_theme: Option<AppTheme> = None;

    ui.label(rich_semibold(
        "Appearance and Paste Behavior",
        FONT_SIZE_BODY_PX,
        palette.text_primary,
    ));
    ui.horizontal(|row_ui| {
        row_ui.label("Theme:");
        for candidate_theme in AppTheme::ALL {
            let is_selected = settings.theme == candidate_theme;
            if add_secondary_button(
                row_ui,
                palette,
                candidate_theme.label(),
                vec2(106.0, 26.0),
                is_selected,
            )
            .clicked()
            {
                settings.theme = candidate_theme;
                switched_theme = Some(candidate_theme);
            }
        }
    });

    ui.horizontal(|row_ui| {
        row_ui.checkbox(&mut settings.should_auto_paste, "Auto-paste on Replace");
        row_ui.checkbox(
            &mut settings.should_restore_clipboard,
            "Restore previous clipboard after paste",
        );
    });

    ui.horizontal(|row_ui| {
        row_ui.label("Focus restore delay (ms):");
        row_ui.add(egui::Slider::new(
            &mut settings.paste_delay_ms,
            MIN_PASTE_DELAY_MS..=MAX_PASTE_DELAY_MS,
        ));
    });

    switched_theme
}
