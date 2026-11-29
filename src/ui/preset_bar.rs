use egui::{Ui, vec2};

use crate::models::RewriteAction;
use crate::ui::theme::{QuickWritePalette, add_secondary_button};

const PRESET_BUTTON_MIN_HEIGHT_PX: f32 = 30.0;
const RUN_BUTTON_WIDTH_PX: f32 = 64.0;
const CUSTOM_PROMPT_HINT: &str = "Custom instruction (e.g. make friendlier, translate to English)...";

const PRESET_KEY_BINDINGS: [(egui::Key, RewriteAction); 5] = [
    (egui::Key::Num1, RewriteAction::Rephrase),
    (egui::Key::Num2, RewriteAction::MakeFormal),
    (egui::Key::Num3, RewriteAction::Extend),
    (egui::Key::Num4, RewriteAction::Shorten),
    (egui::Key::Num5, RewriteAction::Proofread),
];

/// Keyboard shortcut command resolved for one frame of the overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutCommand {
    None,
    Escape,
    Replace,
    Copy,
    FocusCustomInput,
    Preset(RewriteAction),
}

/// Polls global overlay keyboard shortcuts without interfering with focused text editors.
pub fn read_overlay_shortcut(
    egui_context: &egui::Context,
    is_settings_open: bool,
    has_ready_result: bool,
    is_loading: bool,
) -> ShortcutCommand {
    let is_typing = egui_context.egui_wants_keyboard_input();
    egui_context.input(|input| {
        if input.key_pressed(egui::Key::Escape) {
            return ShortcutCommand::Escape;
        }
        if has_ready_result && input.modifiers.ctrl && input.key_pressed(egui::Key::Enter) {
            return ShortcutCommand::Replace;
        }
        if has_ready_result
            && input.modifiers.ctrl
            && input.modifiers.shift
            && input.key_pressed(egui::Key::C)
        {
            return ShortcutCommand::Copy;
        }
        if is_settings_open || is_typing || is_loading {
            return ShortcutCommand::None;
        }
        for (key, preset) in PRESET_KEY_BINDINGS {
            if input.key_pressed(key) {
                return ShortcutCommand::Preset(preset);
            }
        }
        if input.key_pressed(egui::Key::Slash) {
            return ShortcutCommand::FocusCustomInput;
        }
        ShortcutCommand::None
    })
}

/// Renders the Chromebook-style preset row (`1..5`) and freeform instruction bar.
pub fn render_preset_bar(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    active_action: Option<&RewriteAction>,
    custom_instruction: &mut String,
    is_loading: bool,
    should_focus_custom_input: bool,
) -> Option<RewriteAction> {
    let mut triggered_action: Option<RewriteAction> = None;

    ui.horizontal(|row_ui| {
        let available_width = row_ui.available_width();
        let spacing_x = row_ui.spacing().item_spacing.x;
        let preset_count = RewriteAction::PRESETS.len() as f32;
        let per_button_width = ((available_width - spacing_x * (preset_count - 1.0)) / preset_count)
            .max(80.0);

        for preset in RewriteAction::PRESETS {
            let digit = preset.shortcut_digit().unwrap_or(0);
            let label = format!("{digit}  {}", preset.label());
            let is_selected = active_action == Some(&preset);
            let response = row_ui.add_enabled_ui(!is_loading, |btn_ui| {
                add_secondary_button(
                    btn_ui,
                    palette,
                    &label,
                    vec2(per_button_width, PRESET_BUTTON_MIN_HEIGHT_PX),
                    is_selected,
                )
            });
            if response.inner.clicked() {
                triggered_action = Some(preset);
            }
        }
    });

    ui.add_space(4.0);

    ui.horizontal(|custom_row| {
        let input_width = (custom_row.available_width()
            - RUN_BUTTON_WIDTH_PX
            - custom_row.spacing().item_spacing.x)
            .max(160.0);

        let text_response = custom_row.add_sized(
            vec2(input_width, PRESET_BUTTON_MIN_HEIGHT_PX),
            egui::TextEdit::singleline(custom_instruction)
                .hint_text(CUSTOM_PROMPT_HINT)
                .interactive(!is_loading),
        );

        if should_focus_custom_input {
            text_response.request_focus();
        }

        let is_enter_pressed =
            text_response.lost_focus() && custom_row.input(|input| input.key_pressed(egui::Key::Enter));
        let can_run_custom = !is_loading && !custom_instruction.trim().is_empty();

        let run_clicked = custom_row
            .add_enabled_ui(can_run_custom, |btn_ui| {
                add_secondary_button(
                    btn_ui,
                    palette,
                    "Run",
                    vec2(RUN_BUTTON_WIDTH_PX, PRESET_BUTTON_MIN_HEIGHT_PX),
                    matches!(active_action, Some(RewriteAction::Custom(_))),
                )
            })
            .inner
            .clicked();

        if can_run_custom && (run_clicked || is_enter_pressed) {
            triggered_action = Some(RewriteAction::Custom(custom_instruction.trim().to_string()));
        }
    });

    triggered_action
}
