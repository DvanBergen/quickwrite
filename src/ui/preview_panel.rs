use egui::{RichText, ScrollArea, Stroke, Ui, vec2};

use crate::platform::SelectionSource;
use crate::ui::diff_view::build_diff_layout_job;
use crate::ui::theme::{
    CORNER_RADIUS_SM_PX, FONT_SIZE_BODY_PX, FONT_SIZE_SMALL_PX, QuickWritePalette,
    add_secondary_button, build_card_frame, paint_card_top_highlight, rich_bold, rich_semibold,
};

const SEGMENT_BUTTON_WIDTH_PX: f32 = 56.0;
const SEGMENT_BUTTON_HEIGHT_PX: f32 = 24.0;
const SOURCE_EDIT_COMPACT_HEIGHT_PX: f32 = 68.0;
const SOURCE_EDIT_EMPTY_HEIGHT_PX: f32 = 84.0;
const MAX_SWITCHER_SNIPPET_CHARS: usize = 26;
const MAX_SWITCHER_TOOLTIP_CHARS: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewViewMode {
    #[default]
    Clean,
    Diff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewAction {
    None,
    CancelRequest,
    OpenSettings,
    Retry,
    Copy,
    Replace,
    SelectModel(String),
    SwitchSource(SelectionSource),
}

pub struct PreviewRenderState<'state> {
    pub source_text: &'state mut String,
    pub selection_source: SelectionSource,
    pub selection_preview: Option<&'state str>,
    pub clipboard_preview: Option<&'state str>,
    pub is_source_expanded: &'state mut bool,
    pub result_text: &'state mut String,
    pub view_mode: &'state mut PreviewViewMode,
    pub is_loading: bool,
    pub elapsed_ms: u64,
    pub active_status_label: &'state str,
    pub error_message: Option<&'state str>,
    pub did_fallback: bool,
    pub should_focus_source: bool,
}

/// Renders the Original source card (with Selection/Clipboard toggle) and Result/Diff card.
pub fn render_preview_workspace(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    mut state: PreviewRenderState<'_>,
) -> PreviewAction {
    let mut action = PreviewAction::None;

    if let Some(source_action) = render_original_card(ui, palette, &mut state) {
        action = source_action;
    }

    ui.add_space(6.0);

    let result_card_height_px = (ui.available_height() - 2.0).max(96.0);
    let result_card_response = build_card_frame(palette, false).show(ui, |card_ui| {
        card_ui.set_min_height((result_card_height_px - 20.0).max(76.0));
        card_ui.horizontal(|header_ui| {
            header_ui.label(rich_bold("Result", FONT_SIZE_BODY_PX, palette.text_primary));
            if state.did_fallback {
                header_ui.label(
                    RichText::new("Offline Ollama fallback")
                        .size(FONT_SIZE_SMALL_PX)
                        .color(palette.status_warning_ink),
                );
            }
            header_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |right_ui| {
                let has_diff_content = !state.result_text.trim().is_empty() && !state.is_loading;
                right_ui.add_enabled_ui(has_diff_content, |toggle_ui| {
                    if add_secondary_button(
                        toggle_ui,
                        palette,
                        "Diff",
                        vec2(SEGMENT_BUTTON_WIDTH_PX, SEGMENT_BUTTON_HEIGHT_PX),
                        *state.view_mode == PreviewViewMode::Diff,
                    )
                    .clicked()
                    {
                        *state.view_mode = PreviewViewMode::Diff;
                    }
                    if add_secondary_button(
                        toggle_ui,
                        palette,
                        "Clean",
                        vec2(SEGMENT_BUTTON_WIDTH_PX, SEGMENT_BUTTON_HEIGHT_PX),
                        *state.view_mode == PreviewViewMode::Clean,
                    )
                    .clicked()
                    {
                        *state.view_mode = PreviewViewMode::Clean;
                    }
                });
            });
        });

        card_ui.add_space(4.0);
        let body_height_px = (result_card_height_px - 58.0).max(48.0);
        if let Some(body_action) = render_result_body(card_ui, palette, &mut state, body_height_px) {
            action = body_action;
        }
    });
    paint_card_top_highlight(ui.painter(), result_card_response.response.rect, palette);

    action
}

fn render_original_card(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    state: &mut PreviewRenderState<'_>,
) -> Option<PreviewAction> {
    let mut action: Option<PreviewAction> = None;
    let word_count = state.source_text.split_whitespace().count();
    let has_result = !state.result_text.trim().is_empty();

    let card_response = build_card_frame(palette, false).show(ui, |card_ui| {
        card_ui.horizontal(|header_ui| {
            header_ui.label(rich_semibold(
                "Original",
                FONT_SIZE_BODY_PX,
                palette.text_primary,
            ));
            header_ui.label(
                RichText::new(format!(
                    "{word_count} words ({})",
                    state.selection_source.badge_label()
                ))
                .size(FONT_SIZE_SMALL_PX)
                .color(palette.text_muted),
            );
            header_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |right_ui| {
                let toggle_label = if *state.is_source_expanded {
                    "Collapse"
                } else {
                    "Edit"
                };
                if add_secondary_button(
                    right_ui,
                    palette,
                    toggle_label,
                    vec2(64.0, SEGMENT_BUTTON_HEIGHT_PX),
                    false,
                )
                .clicked()
                {
                    *state.is_source_expanded = !*state.is_source_expanded;
                }
            });
        });

        let selection_candidate = if state.selection_source == SelectionSource::PrimarySelection
            && !state.source_text.trim().is_empty()
        {
            Some(state.source_text.as_str())
        } else {
            state.selection_preview
        };
        let clipboard_candidate = if state.selection_source == SelectionSource::Clipboard
            && !state.source_text.trim().is_empty()
        {
            Some(state.source_text.as_str())
        } else {
            state.clipboard_preview
        };
        if selection_candidate.is_some() || clipboard_candidate.is_some() {
            card_ui.add_space(4.0);
            card_ui.horizontal(|switch_ui| {
                let half_width_px = ((switch_ui.available_width() - 6.0) * 0.5).max(120.0);
                if let Some(selection_action) = render_source_toggle_button(
                    switch_ui,
                    palette,
                    "Selection",
                    selection_candidate,
                    SelectionSource::PrimarySelection,
                    state.selection_source,
                    half_width_px,
                ) {
                    action = Some(selection_action);
                }
                if let Some(clipboard_action) = render_source_toggle_button(
                    switch_ui,
                    palette,
                    "Clipboard",
                    clipboard_candidate,
                    SelectionSource::Clipboard,
                    state.selection_source,
                    half_width_px,
                ) {
                    action = Some(clipboard_action);
                }
            });
        }

        if *state.is_source_expanded {
            card_ui.add_space(4.0);
            let editor_height = if has_result {
                SOURCE_EDIT_COMPACT_HEIGHT_PX
            } else {
                SOURCE_EDIT_EMPTY_HEIGHT_PX
            };
            ScrollArea::vertical()
                .id_salt("original_text_scroll")
                .max_height(editor_height)
                .show(card_ui, |scroll_ui| {
                    let edit_response = scroll_ui.add_sized(
                        vec2(scroll_ui.available_width(), editor_height),
                        egui::TextEdit::multiline(state.source_text).hint_text(
                            "Highlight text before opening QuickWrite, or type/paste text here...",
                        ),
                    );
                    if state.should_focus_source {
                        edit_response.request_focus();
                    }
                });
        } else {
            let preview_snippet = compact_snippet(state.source_text, 96);
            card_ui.label(
                RichText::new(if preview_snippet.is_empty() {
                    "Empty source text".to_string()
                } else {
                    preview_snippet
                })
                .size(FONT_SIZE_SMALL_PX)
                .color(palette.text_muted),
            );
        }
    });
    paint_card_top_highlight(ui.painter(), card_response.response.rect, palette);
    action
}

fn render_source_toggle_button(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    prefix: &str,
    preview_text: Option<&str>,
    target_source: SelectionSource,
    active_source: SelectionSource,
    width_px: f32,
) -> Option<PreviewAction> {
    let is_available = preview_text.is_some();
    let is_selected = is_available && active_source == target_source;
    let label = match preview_text {
        Some(raw) => format!("{prefix}: {}", compact_snippet(raw, MAX_SWITCHER_SNIPPET_CHARS)),
        None => format!("{prefix}: (empty)"),
    };
    let tooltip = match preview_text {
        Some(raw) => format!(
            "Load {prefix}: {}",
            compact_snippet(raw, MAX_SWITCHER_TOOLTIP_CHARS)
        ),
        None => format!("No text captured from {prefix}"),
    };
    let clicked = ui
        .add_enabled_ui(is_available, |btn_ui| {
            add_secondary_button(
                btn_ui,
                palette,
                &label,
                vec2(width_px, SEGMENT_BUTTON_HEIGHT_PX),
                is_selected,
            )
            .on_hover_text(tooltip)
        })
        .inner
        .clicked();
    if clicked {
        Some(PreviewAction::SwitchSource(target_source))
    } else {
        None
    }
}

fn render_result_body(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    state: &mut PreviewRenderState<'_>,
    body_height_px: f32,
) -> Option<PreviewAction> {
    if state.is_loading {
        let mut clicked_cancel = false;
        ui.allocate_ui(vec2(ui.available_width(), body_height_px), |center_ui| {
            center_ui.add_space(18.0);
            center_ui.horizontal(|row_ui| {
                row_ui.spinner();
                row_ui.add_space(6.0);
                let elapsed_seconds = state.elapsed_ms as f64 / 1_000.0;
                row_ui.label(
                    RichText::new(format!(
                        "{} ({elapsed_seconds:.1} s)",
                        state.active_status_label
                    ))
                    .size(FONT_SIZE_BODY_PX)
                    .color(palette.text_primary),
                );
            });
            center_ui.add_space(8.0);
            if add_secondary_button(center_ui, palette, "Cancel", vec2(84.0, 28.0), false).clicked()
            {
                clicked_cancel = true;
            }
        });
        return if clicked_cancel {
            Some(PreviewAction::CancelRequest)
        } else {
            None
        };
    }

    if let Some(error_text) = state.error_message {
        let mut open_settings_clicked = false;
        egui::Frame::NONE
            .fill(palette.status_danger_tint)
            .stroke(Stroke::new(1.0, palette.status_danger_border))
            .corner_radius(egui::CornerRadius::same(CORNER_RADIUS_SM_PX))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |err_ui| {
                err_ui.set_min_width(err_ui.available_width());
                err_ui.label(
                    RichText::new(error_text)
                        .size(FONT_SIZE_BODY_PX)
                        .color(palette.status_danger_ink),
                );
                err_ui.add_space(8.0);
                if add_secondary_button(err_ui, palette, "Open Settings", vec2(116.0, 28.0), false)
                    .clicked()
                {
                    open_settings_clicked = true;
                }
            });
        return if open_settings_clicked {
            Some(PreviewAction::OpenSettings)
        } else {
            None
        };
    }

    if state.result_text.trim().is_empty() {
        ui.allocate_ui(vec2(ui.available_width(), body_height_px), |empty_ui| {
            empty_ui.add_space(16.0);
            empty_ui.label(
                RichText::new("Select a preset (1-5) or enter an instruction to generate a rewrite.")
                    .size(FONT_SIZE_BODY_PX)
                    .color(palette.text_muted),
            );
        });
        return None;
    }

    if *state.view_mode == PreviewViewMode::Diff {
        egui::Frame::NONE
            .fill(palette.surface_input)
            .stroke(Stroke::new(1.0, palette.border_subtle))
            .corner_radius(egui::CornerRadius::same(CORNER_RADIUS_SM_PX))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |frame_ui| {
                let inner_height = (body_height_px - 18.0).max(64.0);
                frame_ui.set_min_height(inner_height);
                frame_ui.set_min_width(frame_ui.available_width());
                ScrollArea::vertical()
                    .id_salt("result_diff_scroll")
                    .max_height(inner_height)
                    .show(frame_ui, |scroll_ui| {
                        let diff_job =
                            build_diff_layout_job(state.source_text, state.result_text, palette);
                        scroll_ui.add(egui::Label::new(diff_job).selectable(true).wrap());
                    });
            });
        return None;
    }

    ScrollArea::vertical()
        .id_salt("result_preview_scroll")
        .max_height(body_height_px)
        .show(ui, |scroll_ui| {
            scroll_ui.add_sized(
                vec2(scroll_ui.available_width(), body_height_px),
                egui::TextEdit::multiline(state.result_text),
            );
        });
    None
}

fn compact_snippet(raw_text: &str, max_chars: usize) -> String {
    let single_line: String = raw_text
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ");
    if single_line.chars().count() <= max_chars {
        return single_line;
    }
    let prefix_chars = max_chars.saturating_sub(3);
    let truncated: String = single_line.chars().take(prefix_chars).collect();
    format!("{truncated}...")
}
