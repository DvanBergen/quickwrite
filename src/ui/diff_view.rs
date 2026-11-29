use egui::text::LayoutJob;
use egui::{FontId, Stroke, TextFormat};

use crate::models::{DiffKind, compute_word_diff};
use crate::ui::theme::{FONT_SIZE_BODY_PX, QuickWritePalette};

/// Formats word-level diff segments into an inline rich-text `LayoutJob`.
pub fn build_diff_layout_job(
    original_text: &str,
    rewritten_text: &str,
    palette: &QuickWritePalette,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let body_font = FontId::proportional(FONT_SIZE_BODY_PX);
    let separator_format = TextFormat {
        font_id: body_font.clone(),
        color: palette.text_primary,
        ..Default::default()
    };

    let mut previous_kind: Option<DiffKind> = None;
    let mut previous_ended_whitespace = false;

    for segment in compute_word_diff(original_text, rewritten_text) {
        let starts_with_whitespace = segment
            .text
            .chars()
            .next()
            .is_some_and(char::is_whitespace);
        let is_replacement_transition = matches!(
            (previous_kind, segment.kind),
            (Some(DiffKind::Removed), DiffKind::Added)
                | (Some(DiffKind::Added), DiffKind::Removed)
        );
        if is_replacement_transition && !previous_ended_whitespace && !starts_with_whitespace {
            job.append(" ", 0.0, separator_format.clone());
        }

        let format = match segment.kind {
            DiffKind::Unchanged => TextFormat {
                font_id: body_font.clone(),
                color: palette.text_primary,
                ..Default::default()
            },
            DiffKind::Removed => TextFormat {
                font_id: body_font.clone(),
                color: palette.status_danger_ink,
                background: palette.status_danger_tint,
                strikethrough: Stroke::new(1.0, palette.status_danger_ink),
                ..Default::default()
            },
            DiffKind::Added => TextFormat {
                font_id: body_font.clone(),
                color: palette.status_success_ink,
                background: palette.status_success_tint,
                ..Default::default()
            },
        };
        job.append(&segment.text, 0.0, format);
        previous_kind = Some(segment.kind);
        previous_ended_whitespace = segment
            .text
            .chars()
            .last()
            .is_some_and(char::is_whitespace);
    }

    job
}
