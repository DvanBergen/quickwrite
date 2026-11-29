use egui::{Color32, RichText, Stroke, Ui, pos2, vec2};

use crate::config::AppTheme;
use crate::platform::TargetWindowContext;
use crate::ui::theme::{
    FONT_SIZE_HEADING_PX, FONT_SIZE_SMALL_PX, QuickWritePalette, add_secondary_button, rich_bold,
};

const MAC_CLOSE_HIT_SIZE_PX: f32 = 22.0;
const MAC_CLOSE_CIRCLE_RADIUS_PX: f32 = 7.5;
const MAC_CLOSE_CROSS_HALF_SPAN_PX: f32 = 3.0;

const MAC_CLOSE_FILL_IDLE: Color32 = Color32::from_rgb(0xFF, 0x5F, 0x57);
const MAC_CLOSE_FILL_HOVER: Color32 = Color32::from_rgb(0xFF, 0x76, 0x6F);
const MAC_CLOSE_FILL_ACTIVE: Color32 = Color32::from_rgb(0xD9, 0x44, 0x3C);
const MAC_CLOSE_BORDER: Color32 = Color32::from_rgb(0xCF, 0x3E, 0x36);

/// User interaction returned by the top window header bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderAction {
    None,
    CloseWindow,
    ToggleSettings,
    CycleTheme,
}

/// Renders the fixed `egui::Panel::top` bar containing the macOS close dot, title, and Settings/Theme buttons.
pub fn render_header_panel(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    target_context: &TargetWindowContext,
    active_theme: AppTheme,
    is_settings_open: bool,
    toast: Option<&str>,
) -> HeaderAction {
    let mut action = HeaderAction::None;
    egui::Panel::top("quickwrite_header")
        .frame(
            egui::Frame::NONE
                .fill(palette.bg_canvas)
                .inner_margin(egui::Margin {
                    left: 12,
                    right: 12,
                    top: 10,
                    bottom: 6,
                }),
        )
        .show_separator_line(false)
        .show(ui, |header_ui| {
            action = render_header_bar(
                header_ui,
                palette,
                target_context,
                active_theme,
                is_settings_open,
                toast,
            );
        });
    action
}

/// Renders the macOS-style `(x)` close button, title, target hint, theme cycle, and Settings toggle.
pub fn render_header_bar(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    target_context: &TargetWindowContext,
    active_theme: AppTheme,
    is_settings_open: bool,
    toast: Option<&str>,
) -> HeaderAction {
    let mut action = HeaderAction::None;

    ui.horizontal(|header_ui| {
        if add_mac_close_button(header_ui).clicked() {
            action = HeaderAction::CloseWindow;
        }
        header_ui.add_space(4.0);
        header_ui.label(rich_bold(
            "QuickWrite",
            FONT_SIZE_HEADING_PX,
            palette.text_primary,
        ));

        let shortcut_label = target_context.paste_shortcut.display_label();
        let target_summary = match &target_context.app_id {
            Some(app_id) => format!("Target: {app_id} ({shortcut_label})"),
            None => format!("Paste: {shortcut_label}"),
        };
        header_ui.label(
            RichText::new(target_summary)
                .size(FONT_SIZE_SMALL_PX)
                .color(palette.text_muted),
        );

        header_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |right_ui| {
            let settings_label = if is_settings_open { "Close" } else { "Settings" };
            if add_secondary_button(
                right_ui,
                palette,
                settings_label,
                vec2(72.0, 26.0),
                is_settings_open,
            )
            .clicked()
            {
                action = HeaderAction::ToggleSettings;
            }
            if add_secondary_button(
                right_ui,
                palette,
                active_theme.label(),
                vec2(102.0, 26.0),
                false,
            )
            .on_hover_text("Switch color theme")
            .clicked()
            {
                action = HeaderAction::CycleTheme;
            }
            if let Some(toast_text) = toast {
                right_ui.label(
                    RichText::new(toast_text)
                        .size(FONT_SIZE_SMALL_PX)
                        .color(palette.status_success_ink),
                );
            }
        });
    });

    action
}

/// Returns the next canonical theme in rotation order.
pub fn cycle_theme(current: AppTheme) -> AppTheme {
    match current {
        AppTheme::MochaDark => AppTheme::NatureLight,
        AppTheme::NatureLight => AppTheme::RusticDark,
        AppTheme::RusticDark => AppTheme::MochaDark,
    }
}

fn add_mac_close_button(ui: &mut Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        vec2(MAC_CLOSE_HIT_SIZE_PX, MAC_CLOSE_HIT_SIZE_PX),
        egui::Sense::click(),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let is_active = response.is_pointer_button_down_on();
        let is_hovered = response.hovered();
        let circle_fill = if is_active {
            MAC_CLOSE_FILL_ACTIVE
        } else if is_hovered {
            MAC_CLOSE_FILL_HOVER
        } else {
            MAC_CLOSE_FILL_IDLE
        };
        let glyph_alpha = if is_hovered || is_active { 255 } else { 205 };
        let glyph_color = Color32::from_rgba_unmultiplied(0x4D, 0x0B, 0x07, glyph_alpha);

        let center = rect.center();
        let painter = ui.painter();
        painter.circle(
            center,
            MAC_CLOSE_CIRCLE_RADIUS_PX,
            circle_fill,
            Stroke::new(1.0, MAC_CLOSE_BORDER),
        );
        let glyph_stroke = Stroke::new(1.5, glyph_color);
        painter.line_segment(
            [
                pos2(
                    center.x - MAC_CLOSE_CROSS_HALF_SPAN_PX,
                    center.y - MAC_CLOSE_CROSS_HALF_SPAN_PX,
                ),
                pos2(
                    center.x + MAC_CLOSE_CROSS_HALF_SPAN_PX,
                    center.y + MAC_CLOSE_CROSS_HALF_SPAN_PX,
                ),
            ],
            glyph_stroke,
        );
        painter.line_segment(
            [
                pos2(
                    center.x - MAC_CLOSE_CROSS_HALF_SPAN_PX,
                    center.y + MAC_CLOSE_CROSS_HALF_SPAN_PX,
                ),
                pos2(
                    center.x + MAC_CLOSE_CROSS_HALF_SPAN_PX,
                    center.y - MAC_CLOSE_CROSS_HALF_SPAN_PX,
                ),
            ],
            glyph_stroke,
        );
    }

    response.on_hover_text("Close QuickWrite (Esc)")
}
