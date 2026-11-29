use std::fs;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Painter,
    Rect, RichText, Stroke, Style, TextStyle, ThemePreference, Ui, Vec2, Visuals, pos2, vec2,
};

use crate::config::AppTheme;

const MAX_FONT_FILE_BYTES: u64 = 16 * 1024 * 1024;
const SANS_REGULAR_FONT_KEY: &str = "quickwrite_sans_regular";
const SANS_SEMIBOLD_FONT_KEY: &str = "quickwrite_sans_semibold";
const SANS_BOLD_FONT_KEY: &str = "quickwrite_sans_bold";
const MONO_REGULAR_FONT_KEY: &str = "quickwrite_mono_regular";

const FONT_FAMILY_SEMIBOLD_NAME: &str = "quickwrite_semibold";
const FONT_FAMILY_BOLD_NAME: &str = "quickwrite_bold";

pub const CORNER_RADIUS_SM_PX: u8 = 4;
pub const CORNER_RADIUS_MD_PX: u8 = 8;
pub const STROKE_WIDTH_PX: f32 = 1.0;

pub const FONT_SIZE_SMALL_PX: f32 = 12.0;
pub const FONT_SIZE_BODY_PX: f32 = 14.0;
pub const FONT_SIZE_BUTTON_PX: f32 = 13.5;
pub const FONT_SIZE_MONOSPACE_PX: f32 = 13.0;
pub const FONT_SIZE_HEADING_PX: f32 = 17.0;

const SANS_REGULAR_CANDIDATE_PATHS: [&str; 6] = [
    "/usr/share/fonts/TTF/FiraSans-Regular.ttf",
    "/usr/share/fonts/TTF/FiraSans-Book.ttf",
    "/usr/share/fonts/truetype/fira/FiraSans-Regular.ttf",
    "/usr/share/fonts/fira/FiraSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
];

const SANS_SEMIBOLD_CANDIDATE_PATHS: [&str; 5] = [
    "/usr/share/fonts/TTF/FiraSans-SemiBold.ttf",
    "/usr/share/fonts/TTF/FiraSans-Medium.ttf",
    "/usr/share/fonts/TTF/FiraSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
];

const SANS_BOLD_CANDIDATE_PATHS: [&str; 5] = [
    "/usr/share/fonts/TTF/FiraSans-Bold.ttf",
    "/usr/share/fonts/TTF/FiraSans-SemiBold.ttf",
    "/usr/share/fonts/TTF/FiraSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
];

const MONO_REGULAR_CANDIDATE_PATHS: [&str; 5] = [
    "/usr/share/fonts/TTF/Hack-Regular.ttf",
    "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf",
    "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
];

/// Complete color palette for one canonical QuickWrite theme.
#[derive(Debug, Clone, Copy)]
pub struct QuickWritePalette {
    pub is_dark: bool,
    pub bg_canvas: Color32,
    pub surface_panel: Color32,
    pub surface_elevated: Color32,
    pub surface_hover: Color32,
    pub surface_input: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub accent_primary: Color32,
    pub accent_hover: Color32,
    pub accent_tint: Color32,
    pub accent_ink: Color32,
    pub status_success_tint: Color32,
    pub status_success_ink: Color32,
    pub status_warning_tint: Color32,
    pub status_warning_ink: Color32,
    pub status_danger_border: Color32,
    pub status_danger_tint: Color32,
    pub status_danger_ink: Color32,
    pub card_top_highlight: Color32,
}

pub const MOCHA_DARK_PALETTE: QuickWritePalette = QuickWritePalette {
    is_dark: true,
    bg_canvas: Color32::from_rgb(0x17, 0x11, 0x0D),
    surface_panel: Color32::from_rgb(0x1F, 0x17, 0x12),
    surface_elevated: Color32::from_rgb(0x2A, 0x1F, 0x18),
    surface_hover: Color32::from_rgb(0x36, 0x29, 0x1F),
    surface_input: Color32::from_rgb(0x13, 0x0E, 0x0A),
    border_subtle: Color32::from_rgb(0x3E, 0x2F, 0x25),
    border_strong: Color32::from_rgb(0x7A, 0x62, 0x50),
    text_primary: Color32::from_rgb(0xF4, 0xEA, 0xDD),
    text_muted: Color32::from_rgb(0xC2, 0xB0, 0x9C),
    accent_primary: Color32::from_rgb(0xE3, 0xA8, 0x57),
    accent_hover: Color32::from_rgb(0xED, 0xBA, 0x73),
    accent_tint: Color32::from_rgb(0x3B, 0x2A, 0x16),
    accent_ink: Color32::from_rgb(0x1E, 0x13, 0x09),
    status_success_tint: Color32::from_rgb(0x1F, 0x2A, 0x18),
    status_success_ink: Color32::from_rgb(0x9D, 0xCC, 0x7B),
    status_warning_tint: Color32::from_rgb(0x3D, 0x24, 0x14),
    status_warning_ink: Color32::from_rgb(0xF0, 0xA6, 0x5A),
    status_danger_border: Color32::from_rgb(0xD2, 0x59, 0x6A),
    status_danger_tint: Color32::from_rgb(0x3E, 0x1A, 0x1D),
    status_danger_ink: Color32::from_rgb(0xF2, 0x7F, 0x8A),
    card_top_highlight: Color32::from_rgba_premultiplied(20, 18, 16, 20),
};

pub const NATURE_LIGHT_PALETTE: QuickWritePalette = QuickWritePalette {
    is_dark: false,
    bg_canvas: Color32::from_rgb(0xED, 0xF2, 0xE8),
    surface_panel: Color32::from_rgb(0xF6, 0xF9, 0xF2),
    surface_elevated: Color32::from_rgb(0xFC, 0xFE, 0xF9),
    surface_hover: Color32::from_rgb(0xE2, 0xEB, 0xDB),
    surface_input: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    border_subtle: Color32::from_rgb(0xD2, 0xDE, 0xC9),
    border_strong: Color32::from_rgb(0x80, 0x96, 0x7A),
    text_primary: Color32::from_rgb(0x17, 0x29, 0x1D),
    text_muted: Color32::from_rgb(0x4A, 0x5F, 0x50),
    accent_primary: Color32::from_rgb(0x13, 0x70, 0x4F),
    accent_hover: Color32::from_rgb(0x0E, 0x5C, 0x40),
    accent_tint: Color32::from_rgb(0xDA, 0xEE, 0xE2),
    accent_ink: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    status_success_tint: Color32::from_rgb(0xE0, 0xF1, 0xDA),
    status_success_ink: Color32::from_rgb(0x1F, 0x6B, 0x29),
    status_warning_tint: Color32::from_rgb(0xFA, 0xEB, 0xD2),
    status_warning_ink: Color32::from_rgb(0x96, 0x56, 0x06),
    status_danger_border: Color32::from_rgb(0xC2, 0x45, 0x3C),
    status_danger_tint: Color32::from_rgb(0xFB, 0xE5, 0xE1),
    status_danger_ink: Color32::from_rgb(0xA3, 0x26, 0x1F),
    card_top_highlight: Color32::from_rgba_premultiplied(210, 210, 210, 210),
};

pub const RUSTIC_DARK_PALETTE: QuickWritePalette = QuickWritePalette {
    is_dark: true,
    bg_canvas: Color32::from_rgb(0x17, 0x13, 0x12),
    surface_panel: Color32::from_rgb(0x20, 0x1A, 0x18),
    surface_elevated: Color32::from_rgb(0x27, 0x1F, 0x1D),
    surface_hover: Color32::from_rgb(0x2E, 0x24, 0x21),
    surface_input: Color32::from_rgb(0x14, 0x10, 0x0F),
    border_subtle: Color32::from_rgb(0x42, 0x35, 0x31),
    border_strong: Color32::from_rgb(0x7C, 0x65, 0x5D),
    text_primary: Color32::from_rgb(0xF4, 0xEC, 0xE8),
    text_muted: Color32::from_rgb(0xBA, 0xA9, 0xA1),
    accent_primary: Color32::from_rgb(0xE0, 0x6B, 0x3E),
    accent_hover: Color32::from_rgb(0xEC, 0x7E, 0x54),
    accent_tint: Color32::from_rgb(0x33, 0x1D, 0x15),
    accent_ink: Color32::from_rgb(0x16, 0x0D, 0x0A),
    status_success_tint: Color32::from_rgb(0x1D, 0x28, 0x18),
    status_success_ink: Color32::from_rgb(0x9E, 0xCF, 0x80),
    status_warning_tint: Color32::from_rgb(0x38, 0x24, 0x12),
    status_warning_ink: Color32::from_rgb(0xF0, 0xA6, 0x4A),
    status_danger_border: Color32::from_rgb(0xD9, 0x59, 0x62),
    status_danger_tint: Color32::from_rgb(0x3B, 0x19, 0x1B),
    status_danger_ink: Color32::from_rgb(0xF5, 0x84, 0x8C),
    card_top_highlight: Color32::from_rgba_premultiplied(20, 18, 17, 20),
};

/// Returns the static color palette corresponding to `theme`.
pub fn palette_for(theme: AppTheme) -> &'static QuickWritePalette {
    match theme {
        AppTheme::MochaDark => &MOCHA_DARK_PALETTE,
        AppTheme::NatureLight => &NATURE_LIGHT_PALETTE,
        AppTheme::RusticDark => &RUSTIC_DARK_PALETTE,
    }
}

pub fn font_family_semibold() -> FontFamily {
    static FAMILY_NAME: OnceLock<Arc<str>> = OnceLock::new();
    let name_arc = FAMILY_NAME.get_or_init(|| Arc::from(FONT_FAMILY_SEMIBOLD_NAME));
    FontFamily::Name(Arc::clone(name_arc))
}

pub fn font_family_bold() -> FontFamily {
    static FAMILY_NAME: OnceLock<Arc<str>> = OnceLock::new();
    let name_arc = FAMILY_NAME.get_or_init(|| Arc::from(FONT_FAMILY_BOLD_NAME));
    FontFamily::Name(Arc::clone(name_arc))
}

pub fn rich_semibold(text: impl Into<String>, size_px: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size_px, font_family_semibold()))
        .color(color)
}

pub fn rich_bold(text: impl Into<String>, size_px: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size_px, font_family_bold()))
        .color(color)
}

/// Loads system sans/mono fonts once and applies the active theme palette to `egui`.
pub fn initialize_fonts_and_theme(egui_context: &egui::Context, initial_theme: AppTheme) {
    load_system_fonts(egui_context);
    apply_theme(egui_context, initial_theme);
}

/// Applies the canonical palette instantaneously across all styles and visuals.
pub fn apply_theme(egui_context: &egui::Context, theme: AppTheme) {
    let palette = palette_for(theme);
    let style = build_style(palette);
    if palette.is_dark {
        egui_context.set_style_of(egui::Theme::Dark, style);
        egui_context.set_theme(ThemePreference::Dark);
    } else {
        egui_context.set_style_of(egui::Theme::Light, style);
        egui_context.set_theme(ThemePreference::Light);
    }
}

/// Builds a quiet card frame with `1px` hairline border and `8px` concentric rounding.
pub fn build_card_frame(palette: &QuickWritePalette, is_elevated: bool) -> Frame {
    let fill_color = if is_elevated {
        palette.surface_elevated
    } else {
        palette.surface_panel
    };
    Frame::NONE
        .fill(fill_color)
        .stroke(Stroke::new(STROKE_WIDTH_PX, palette.border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_MD_PX))
        .inner_margin(Margin::symmetric(12, 10))
}

/// Paints a `1px` inset top highlight matching dark and light tactile card surfaces.
pub fn paint_card_top_highlight(painter: &Painter, card_rect: Rect, palette: &QuickWritePalette) {
    let inset_px = f32::from(CORNER_RADIUS_MD_PX);
    let highlight_y_px = card_rect.top() + STROKE_WIDTH_PX;
    painter.line_segment(
        [
            pos2(card_rect.left() + inset_px, highlight_y_px),
            pos2(card_rect.right() - inset_px, highlight_y_px),
        ],
        Stroke::new(STROKE_WIDTH_PX, palette.card_top_highlight),
    );
}

/// Renders one sharp `10%`-budget accent CTA button when enabled, or a quiet muted button.
pub fn add_primary_cta(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    label_text: &str,
    min_size_px: Vec2,
    is_enabled: bool,
) -> egui::Response {
    if !is_enabled {
        let disabled_button = egui::Button::new(rich_semibold(
            label_text,
            FONT_SIZE_BUTTON_PX,
            palette.text_muted,
        ))
        .fill(palette.surface_elevated)
        .stroke(Stroke::new(STROKE_WIDTH_PX, palette.border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .min_size(min_size_px);
        return ui.add_enabled(false, disabled_button);
    }

    ui.scope(|scoped_ui| {
        let ink_stroke = Stroke::new(STROKE_WIDTH_PX, palette.accent_ink);
        let widgets = &mut scoped_ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = palette.accent_primary;
        widgets.inactive.bg_stroke = Stroke::new(STROKE_WIDTH_PX, palette.accent_primary);
        widgets.inactive.fg_stroke = ink_stroke;
        widgets.hovered.weak_bg_fill = palette.accent_hover;
        widgets.hovered.bg_stroke = Stroke::new(STROKE_WIDTH_PX, palette.accent_hover);
        widgets.hovered.fg_stroke = ink_stroke;
        widgets.active.weak_bg_fill = palette.accent_hover;
        widgets.active.bg_stroke = Stroke::new(STROKE_WIDTH_PX, palette.accent_primary);
        widgets.active.fg_stroke = ink_stroke;

        scoped_ui.add(
            egui::Button::new(rich_semibold(
                label_text,
                FONT_SIZE_BUTTON_PX,
                palette.accent_ink,
            ))
            .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
            .min_size(min_size_px),
        )
    })
    .inner
}

/// Renders a secondary quiet button respecting the `60/30/10` surface budget.
pub fn add_secondary_button(
    ui: &mut Ui,
    palette: &QuickWritePalette,
    label_text: &str,
    min_size_px: Vec2,
    is_active: bool,
) -> egui::Response {
    let (fill_color, border_color, text_color) = if is_active {
        (
            palette.accent_tint,
            palette.accent_primary,
            palette.text_primary,
        )
    } else {
        (
            palette.surface_elevated,
            palette.border_subtle,
            palette.text_primary,
        )
    };

    ui.add(
        egui::Button::new(rich_semibold(label_text, FONT_SIZE_BUTTON_PX, text_color))
            .fill(fill_color)
            .stroke(Stroke::new(STROKE_WIDTH_PX, border_color))
            .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
            .min_size(min_size_px),
    )
}

fn build_style(palette: &QuickWritePalette) -> Style {
    let mut style = Style::default();
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(FONT_SIZE_SMALL_PX, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(FONT_SIZE_BODY_PX, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(FONT_SIZE_BUTTON_PX, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(FONT_SIZE_HEADING_PX, font_family_bold()),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(FONT_SIZE_MONOSPACE_PX, FontFamily::Monospace),
    );

    style.spacing.item_spacing = vec2(8.0, 6.0);
    style.spacing.button_padding = vec2(10.0, 5.0);
    style.spacing.window_margin = Margin::same(12);
    style.spacing.interact_size = vec2(32.0, 28.0);
    style.visuals = build_visuals(palette);
    style
}

fn build_visuals(palette: &QuickWritePalette) -> Visuals {
    let mut visuals = if palette.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.dark_mode = palette.is_dark;
    visuals.panel_fill = palette.bg_canvas;
    visuals.window_fill = palette.surface_panel;
    visuals.window_stroke = Stroke::new(STROKE_WIDTH_PX, palette.border_strong);
    visuals.window_corner_radius = CornerRadius::same(CORNER_RADIUS_MD_PX);
    visuals.extreme_bg_color = palette.surface_input;
    visuals.text_edit_bg_color = Some(palette.surface_input);
    visuals.faint_bg_color = palette.surface_elevated;
    visuals.code_bg_color = palette.surface_input;
    visuals.override_text_color = Some(palette.text_primary);
    visuals.weak_text_color = Some(palette.text_muted);
    visuals.hyperlink_color = palette.accent_primary;
    visuals.warn_fg_color = palette.status_warning_ink;
    visuals.error_fg_color = palette.status_danger_ink;
    visuals.selection.bg_fill = palette.accent_tint;
    visuals.selection.stroke = Stroke::new(STROKE_WIDTH_PX, palette.accent_primary);
    visuals.text_cursor.stroke = Stroke::new(2.0, palette.accent_primary);

    let corner_small = CornerRadius::same(CORNER_RADIUS_SM_PX);
    let primary_ink = Stroke::new(STROKE_WIDTH_PX, palette.text_primary);
    let widget_states = [
        (
            &mut visuals.widgets.noninteractive,
            palette.surface_panel,
            palette.border_subtle,
        ),
        (
            &mut visuals.widgets.inactive,
            palette.surface_elevated,
            palette.border_subtle,
        ),
        (
            &mut visuals.widgets.hovered,
            palette.surface_hover,
            palette.border_strong,
        ),
        (
            &mut visuals.widgets.active,
            palette.accent_tint,
            palette.accent_primary,
        ),
        (
            &mut visuals.widgets.open,
            palette.surface_hover,
            palette.accent_primary,
        ),
    ];
    for (widget_visuals, fill_color, border_color) in widget_states {
        widget_visuals.bg_fill = fill_color;
        widget_visuals.weak_bg_fill = fill_color;
        widget_visuals.bg_stroke = Stroke::new(STROKE_WIDTH_PX, border_color);
        widget_visuals.fg_stroke = primary_ink;
        widget_visuals.corner_radius = corner_small;
    }
    visuals.widgets.hovered.expansion = 0.0;
    visuals.widgets.active.expansion = 0.0;
    visuals
}

fn load_system_fonts(egui_context: &egui::Context) {
    let mut definitions = FontDefinitions::default();
    let has_regular = register_font_face(
        &mut definitions,
        SANS_REGULAR_FONT_KEY,
        &SANS_REGULAR_CANDIDATE_PATHS,
    );
    let has_semibold = register_font_face(
        &mut definitions,
        SANS_SEMIBOLD_FONT_KEY,
        &SANS_SEMIBOLD_CANDIDATE_PATHS,
    );
    let has_bold = register_font_face(
        &mut definitions,
        SANS_BOLD_FONT_KEY,
        &SANS_BOLD_CANDIDATE_PATHS,
    );
    let has_mono = register_font_face(
        &mut definitions,
        MONO_REGULAR_FONT_KEY,
        &MONO_REGULAR_CANDIDATE_PATHS,
    );

    if has_regular
        && let Some(proportional) = definitions.families.get_mut(&FontFamily::Proportional)
    {
        proportional.insert(0, SANS_REGULAR_FONT_KEY.to_string());
    }
    if has_mono
        && let Some(monospace) = definitions.families.get_mut(&FontFamily::Monospace)
    {
        monospace.insert(0, MONO_REGULAR_FONT_KEY.to_string());
    }

    let proportional_fallbacks = definitions
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let mut semibold_chain = proportional_fallbacks.clone();
    if has_semibold {
        semibold_chain.insert(0, SANS_SEMIBOLD_FONT_KEY.to_string());
    }
    definitions
        .families
        .insert(font_family_semibold(), semibold_chain);

    let mut bold_chain = proportional_fallbacks;
    if has_semibold {
        bold_chain.insert(0, SANS_SEMIBOLD_FONT_KEY.to_string());
    }
    if has_bold {
        bold_chain.insert(0, SANS_BOLD_FONT_KEY.to_string());
    }
    definitions.families.insert(font_family_bold(), bold_chain);

    egui_context.set_fonts(definitions);
}

fn register_font_face(
    definitions: &mut FontDefinitions,
    font_key: &str,
    candidate_paths: &[&str],
) -> bool {
    for raw_path in candidate_paths {
        let font_path = Path::new(raw_path);
        let Ok(metadata) = fs::metadata(font_path) else {
            continue;
        };
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_FONT_FILE_BYTES {
            continue;
        }
        if let Ok(font_bytes) = fs::read(font_path) {
            definitions
                .font_data
                .insert(font_key.to_string(), Arc::new(FontData::from_owned(font_bytes)));
            return true;
        }
    }
    false
}
