use egui::{RichText, Ui, vec2};

use crate::models::ProviderOrigin;
use crate::platform::PasteShortcut;
use crate::ui::preview_panel::PreviewAction;
use crate::ui::theme::{
    FONT_SIZE_SMALL_PX, QuickWritePalette, add_primary_cta, add_secondary_button,
};

const ACTION_BUTTON_HEIGHT_PX: f32 = 32.0;

/// View model passed to the fixed bottom action bar.
pub struct FooterRenderState<'state> {
    pub has_ready_result: bool,
    pub is_loading: bool,
    pub can_retry: bool,
    pub paste_shortcut: PasteShortcut,
    pub should_auto_paste: bool,
    pub origin: Option<&'state ProviderOrigin>,
    pub latency_ms: Option<u64>,
    pub did_fallback: bool,
    pub active_model_id: &'state str,
    pub selectable_model_ids: &'state [String],
    pub is_scanning_models: bool,
}

/// Renders the fixed bottom `egui::Panel::bottom` bar so CTA buttons never clip off-screen.
pub fn render_footer_panel(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    state: &FooterRenderState<'_>,
) -> PreviewAction {
    let mut action = PreviewAction::None;
    egui::Panel::bottom("quickwrite_footer")
        .frame(
            egui::Frame::NONE
                .fill(palette.bg_canvas)
                .inner_margin(egui::Margin {
                    left: 12,
                    right: 12,
                    top: 6,
                    bottom: 10,
                }),
        )
        .show_separator_line(false)
        .show(ui, |footer_ui| {
            action = render_footer_bar(footer_ui, palette, state);
        });
    action
}

/// Renders the live model selector dropdown alongside Retry, Copy, and Replace buttons.
pub fn render_footer_bar(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    state: &FooterRenderState<'_>,
) -> PreviewAction {
    let mut action = PreviewAction::None;
    let has_ready_result = state.has_ready_result;
    let can_retry = state.can_retry && !state.is_loading;

    ui.horizontal(|footer_ui| {
        let selected_label = if state.active_model_id.is_empty() {
            if state.is_scanning_models {
                "Scanning models..."
            } else {
                "Select model"
            }
        } else {
            state.active_model_id
        };
        let mut chosen_model = state.active_model_id.to_string();
        let combo_response = egui::ComboBox::from_id_salt("footer_model_combo")
            .width(195.0)
            .selected_text(selected_label)
            .show_ui(footer_ui, |combo_ui| {
                for model_id in state.selectable_model_ids {
                    combo_ui.selectable_value(&mut chosen_model, model_id.clone(), model_id);
                }
            });
        let combo_tooltip = if state.is_scanning_models {
            "Checking available models..."
        } else {
            "Switch active rewrite model (saved automatically)"
        };
        combo_response.response.on_hover_text(combo_tooltip);
        if chosen_model != state.active_model_id {
            action = PreviewAction::SelectModel(chosen_model);
        }

        if let Some(latency_ms) = state.latency_ms {
            let suffix_label = if state.did_fallback {
                format!("Fallback ({latency_ms} ms)")
            } else {
                format!("({latency_ms} ms)")
            };
            let suffix_color = if state.did_fallback {
                palette.status_warning_ink
            } else {
                palette.text_muted
            };
            footer_ui.label(
                RichText::new(suffix_label)
                    .size(FONT_SIZE_SMALL_PX)
                    .color(suffix_color),
            );
        } else if state.is_scanning_models {
            footer_ui.label(
                RichText::new("Scanning...")
                    .size(FONT_SIZE_SMALL_PX)
                    .color(palette.text_muted),
            );
        } else if let Some(active_origin) = state.origin {
            let prefix = if state.did_fallback { "Fallback: " } else { "" };
            footer_ui.label(
                RichText::new(format!("{prefix}{}", active_origin.badge_label()))
                    .size(FONT_SIZE_SMALL_PX)
                    .color(palette.text_muted),
            );
        }

        footer_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |right_ui| {
            let replace_tooltip = if state.should_auto_paste {
                format!(
                    "Copy result, close overlay, and paste ({}) [Ctrl+Enter]",
                    state.paste_shortcut.display_label()
                )
            } else {
                "Copy result and close overlay [Ctrl+Enter]".to_string()
            };
            if add_primary_cta(
                right_ui,
                palette,
                "Replace",
                vec2(96.0, ACTION_BUTTON_HEIGHT_PX),
                has_ready_result,
            )
            .on_hover_text(replace_tooltip)
            .clicked()
            {
                action = PreviewAction::Replace;
            }

            if right_ui
                .add_enabled_ui(has_ready_result, |btn_ui| {
                    add_secondary_button(
                        btn_ui,
                        palette,
                        "Copy",
                        vec2(72.0, ACTION_BUTTON_HEIGHT_PX),
                        false,
                    )
                    .on_hover_text("Copy to Wayland clipboard [Ctrl+Shift+C]")
                })
                .inner
                .clicked()
            {
                action = PreviewAction::Copy;
            }

            if right_ui
                .add_enabled_ui(can_retry, |btn_ui| {
                    add_secondary_button(
                        btn_ui,
                        palette,
                        "Retry",
                        vec2(70.0, ACTION_BUTTON_HEIGHT_PX),
                        false,
                    )
                })
                .inner
                .clicked()
            {
                action = PreviewAction::Retry;
            }
        });
    });

    action
}
