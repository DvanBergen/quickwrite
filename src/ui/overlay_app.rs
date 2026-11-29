use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::config::{AppSettings, SettingsStore};
use crate::models::{
    ProviderOrigin, RewriteAction, RewriteRequest, normalize_source_text, validate_rewrite_action,
};
use crate::platform::{
    CapturedText, PendingPasteAction, SelectionSource, TargetWindowContext, write_clipboard,
};
use crate::ui::footer_bar::{FooterRenderState, render_footer_panel};
use crate::ui::header_bar::{HeaderAction, cycle_theme, render_header_panel};
use crate::ui::preset_bar::{ShortcutCommand, read_overlay_shortcut, render_preset_bar};
use crate::ui::preview_panel::{
    PreviewAction, PreviewRenderState, PreviewViewMode, render_preview_workspace,
};
use crate::ui::screenshot::ScreenshotCapturer;
use crate::ui::settings_coordinator::SettingsCoordinator;
use crate::ui::theme::{apply_theme, palette_for};
use crate::ui::worker::{ActiveModelTarget, RewriteWorkerHandle, WorkerCommand, WorkerEvent};

/// Startup configuration passed into `QuickWriteApp`.
pub struct AppLaunchOptions {
    pub initial_capture: CapturedText,
    pub target_context: TargetWindowContext,
    pub settings: AppSettings,
    pub settings_store: SettingsStore,
    pub initial_preset: Option<RewriteAction>,
    pub initial_demo_result: Option<String>,
    pub initial_show_diff: bool,
    pub initial_open_settings: bool,
    pub screenshot_output_path: Option<PathBuf>,
    pub pending_paste_slot: Arc<Mutex<Option<PendingPasteAction>>>,
}

/// Floating Chromebook-style AI rewrite window built in native Rust + `egui`.
pub struct QuickWriteApp {
    source_text: String,
    selection_source: SelectionSource,
    selection_buffer: Option<String>,
    clipboard_buffer: Option<String>,
    previous_clipboard: Option<String>,
    target_context: TargetWindowContext,

    settings_state: SettingsCoordinator,

    active_action: Option<RewriteAction>,
    custom_instruction: String,
    result_text: String,
    view_mode: PreviewViewMode,
    is_source_expanded: bool,
    error_message: Option<String>,
    last_origin: Option<ProviderOrigin>,
    last_latency_ms: Option<u64>,
    did_fallback: bool,

    is_loading: bool,
    active_request_id: u64,
    request_started_at: Option<Instant>,
    header_toast: Option<String>,

    screenshot_capturer: Option<ScreenshotCapturer>,
    should_focus_source_once: bool,
    should_focus_custom_once: bool,

    pending_paste_slot: Arc<Mutex<Option<PendingPasteAction>>>,
    worker: RewriteWorkerHandle,
}

impl QuickWriteApp {
    pub fn new(creation_ctx: &eframe::CreationContext<'_>, options: AppLaunchOptions) -> Self {
        let worker = RewriteWorkerHandle::spawn(creation_ctx.egui_ctx.clone());
        let has_demo_result = options.initial_demo_result.is_some();
        let is_empty_source = options.initial_capture.text.trim().is_empty();
        let initial_view_mode = if options.initial_show_diff {
            PreviewViewMode::Diff
        } else {
            PreviewViewMode::Clean
        };

        let is_interactive_launch = options.screenshot_output_path.is_none();
        let mut app = Self {
            source_text: options.initial_capture.text,
            selection_source: options.initial_capture.source,
            selection_buffer: options.initial_capture.selection_text,
            clipboard_buffer: options.initial_capture.clipboard_text,
            previous_clipboard: options.initial_capture.previous_clipboard,
            target_context: options.target_context,
            settings_state: SettingsCoordinator::new(
                options.settings,
                options.settings_store,
                options.initial_open_settings,
            ),
            active_action: None,
            custom_instruction: String::new(),
            result_text: options.initial_demo_result.unwrap_or_default(),
            view_mode: initial_view_mode,
            is_source_expanded: is_empty_source || !has_demo_result,
            error_message: None,
            last_origin: if has_demo_result {
                Some(ProviderOrigin::Demo)
            } else {
                None
            },
            last_latency_ms: if has_demo_result { Some(240) } else { None },
            did_fallback: false,
            is_loading: false,
            active_request_id: 0,
            request_started_at: None,
            header_toast: None,
            screenshot_capturer: ScreenshotCapturer::from_optional_path(
                options.screenshot_output_path,
            ),
            should_focus_source_once: is_empty_source,
            should_focus_custom_once: false,
            pending_paste_slot: options.pending_paste_slot,
            worker,
        };

        if is_interactive_launch {
            app.settings_state.model_catalog.auto_scan_if_needed(
                &app.worker,
                &app.settings_state.settings,
                app.settings_state.is_open,
                &creation_ctx.egui_ctx,
            );
        }

        if !has_demo_result && let Some(initial_action) = options.initial_preset {
            app.start_rewrite(initial_action, &creation_ctx.egui_ctx);
        }

        app
    }

    fn start_rewrite(&mut self, action: RewriteAction, egui_context: &egui::Context) {
        if let Err(validation_error) = validate_rewrite_action(&action) {
            self.error_message = Some(validation_error.to_string());
            return;
        }
        let normalized_source = match normalize_source_text(&self.source_text) {
            Ok(text) => text,
            Err(validation_error) => {
                self.error_message = Some(validation_error.to_string());
                self.is_source_expanded = true;
                self.should_focus_source_once = true;
                return;
            }
        };

        self.active_request_id = self.active_request_id.saturating_add(1);
        let request_id = self.active_request_id;
        self.active_action = Some(action.clone());
        self.is_loading = true;
        self.request_started_at = Some(Instant::now());
        self.error_message = None;
        self.header_toast = None;

        let command = WorkerCommand::Rewrite {
            request_id,
            settings: self.settings_state.settings.clone(),
            request: RewriteRequest {
                source_text: normalized_source,
                action,
            },
        };
        if !self.worker.try_send(command) {
            self.is_loading = false;
            self.error_message = Some("Rewrite queue is busy. Try again.".to_string());
            return;
        }
        egui_context.request_repaint();
    }

    fn poll_worker_events(&mut self) {
        while let Some(event) = self.worker.try_recv() {
            match event {
                WorkerEvent::RewriteCompleted { request_id, result } => {
                    if request_id != self.active_request_id || !self.is_loading {
                        continue;
                    }
                    self.is_loading = false;
                    self.request_started_at = None;
                    match result {
                        Ok(output) => {
                            self.result_text = output.rewritten_text;
                            self.last_origin = Some(output.origin);
                            self.last_latency_ms = Some(output.latency_ms);
                            self.did_fallback = output.did_fallback_from_gemini;
                            self.is_source_expanded = false;
                            self.error_message = None;
                        }
                        Err(provider_error) => {
                            self.error_message = Some(provider_error.to_string());
                        }
                    }
                }
                WorkerEvent::GeminiModelsDiscovered(scan_result) => {
                    self.settings_state
                        .model_catalog
                        .apply_gemini_result(scan_result);
                }
                WorkerEvent::OllamaModelsDiscovered(scan_result) => {
                    self.settings_state
                        .model_catalog
                        .apply_ollama_result(scan_result);
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, egui_context: &egui::Context) {
        let has_ready_result = !self.result_text.trim().is_empty() && !self.is_loading;
        let command = read_overlay_shortcut(
            egui_context,
            self.settings_state.is_open,
            has_ready_result,
            self.is_loading,
        );

        match command {
            ShortcutCommand::None => {}
            ShortcutCommand::Escape if self.settings_state.is_open => {
                self.settings_state.close(egui_context);
            }
            ShortcutCommand::Escape => egui_context.send_viewport_cmd(egui::ViewportCommand::Close),
            ShortcutCommand::Replace => self.commit_replace(egui_context),
            ShortcutCommand::Copy => self.copy_result_only(),
            ShortcutCommand::FocusCustomInput => self.should_focus_custom_once = true,
            ShortcutCommand::Preset(preset_action) => self.start_rewrite(preset_action, egui_context),
        }
    }

    fn commit_replace(&mut self, egui_context: &egui::Context) {
        let trimmed = self.result_text.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let pending_action = PendingPasteAction {
            rewritten_text: trimmed,
            previous_clipboard: self.previous_clipboard.clone(),
            shortcut: self.target_context.paste_shortcut,
            paste_delay_ms: self.settings_state.settings.paste_delay_ms,
            should_auto_paste: self.settings_state.settings.should_auto_paste,
            should_restore_clipboard: self.settings_state.settings.should_restore_clipboard,
        };
        if let Ok(mut guard) = self.pending_paste_slot.lock() {
            *guard = Some(pending_action);
        }
        egui_context.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn copy_result_only(&mut self) {
        let trimmed = self.result_text.trim();
        if trimmed.is_empty() {
            return;
        }
        match write_clipboard(trimmed) {
            Ok(()) => self.header_toast = Some("Copied to clipboard".to_string()),
            Err(copy_error) => self.error_message = Some(copy_error.to_string()),
        }
    }

    fn switch_source(&mut self, next_source: SelectionSource) {
        if next_source == self.selection_source {
            return;
        }
        let current_snapshot = non_empty_trimmed_option(&self.source_text);
        match self.selection_source {
            SelectionSource::PrimarySelection => self.selection_buffer = current_snapshot,
            SelectionSource::Clipboard => self.clipboard_buffer = current_snapshot,
            SelectionSource::Empty | SelectionSource::Demo => {}
        }

        let target_text = match next_source {
            SelectionSource::PrimarySelection => self.selection_buffer.clone(),
            SelectionSource::Clipboard => self.clipboard_buffer.clone(),
            SelectionSource::Empty | SelectionSource::Demo => None,
        };
        let Some(loaded_text) = target_text else {
            return;
        };
        self.source_text = loaded_text;
        self.selection_source = next_source;
        self.error_message = None;
        self.header_toast = None;
    }

    fn handle_preview_action(
        &mut self,
        action: PreviewAction,
        model_target: ActiveModelTarget,
        ctx: &egui::Context,
    ) {
        match action {
            PreviewAction::None => {}
            PreviewAction::CancelRequest => {
                self.active_request_id = self.active_request_id.saturating_add(1);
                self.is_loading = false;
                self.request_started_at = None;
            }
            PreviewAction::OpenSettings => {
                self.settings_state
                    .open(&self.worker, self.screenshot_capturer.is_none(), ctx);
            }
            PreviewAction::Retry => {
                if let Some(active_action) = self.active_action.clone() {
                    self.start_rewrite(active_action, ctx);
                }
            }
            PreviewAction::Copy => self.copy_result_only(),
            PreviewAction::Replace => self.commit_replace(ctx),
            PreviewAction::SwitchSource(next_source) => self.switch_source(next_source),
            PreviewAction::SelectModel(next_model_id) => {
                match self
                    .settings_state
                    .select_active_model(&next_model_id, model_target)
                {
                    Ok(()) => self.header_toast = Some("Model saved".to_string()),
                    Err(save_error) => self.error_message = Some(save_error),
                }
            }
        }
    }
}

impl eframe::App for QuickWriteApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_worker_events();
        self.handle_shortcuts(&ctx);

        if self.is_loading {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        let palette = palette_for(self.settings_state.active_theme());
        let is_interactive = self.screenshot_capturer.is_none();

        let header_action = render_header_panel(
            ui,
            palette,
            &self.target_context,
            self.settings_state.settings.theme,
            self.settings_state.is_open,
            self.header_toast.as_deref(),
        );
        match header_action {
            HeaderAction::None => {}
            HeaderAction::CloseWindow => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            HeaderAction::ToggleSettings => {
                if self.settings_state.is_open {
                    self.settings_state.close(&ctx);
                } else {
                    self.settings_state.open(&self.worker, is_interactive, &ctx);
                }
            }
            HeaderAction::CycleTheme => {
                let next_theme = cycle_theme(self.settings_state.settings.theme);
                self.settings_state.settings.theme = next_theme;
                self.settings_state.draft_settings.theme = next_theme;
                apply_theme(&ctx, next_theme);
                let _ = self
                    .settings_state
                    .settings_store
                    .save(&self.settings_state.settings);
            }
        }

        let mut footer_action = PreviewAction::None;
        let model_target = if !self.settings_state.is_open {
            let (target, active_model_id, selectable_model_ids, is_scanning_models) =
                self.settings_state.active_footer_model_state();
            let has_ready_result = !self.result_text.trim().is_empty() && !self.is_loading;
            footer_action = render_footer_panel(
                ui,
                palette,
                &FooterRenderState {
                    has_ready_result,
                    is_loading: self.is_loading,
                    can_retry: self.active_action.is_some(),
                    paste_shortcut: self.target_context.paste_shortcut,
                    should_auto_paste: self.settings_state.settings.should_auto_paste,
                    origin: self.last_origin.as_ref(),
                    latency_ms: self.last_latency_ms,
                    did_fallback: self.did_fallback,
                    active_model_id,
                    selectable_model_ids: &selectable_model_ids,
                    is_scanning_models,
                },
            );
            Some(target)
        } else {
            None
        };

        let mut central_action = PreviewAction::None;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(palette.bg_canvas)
                    .inner_margin(egui::Margin {
                        left: 12,
                        right: 12,
                        top: 2,
                        bottom: 6,
                    }),
            )
            .show(ui, |panel_ui| {
                if self.settings_state.is_open {
                    self.settings_state.render_and_handle(
                        panel_ui,
                        palette,
                        &self.worker,
                        is_interactive,
                        &ctx,
                    );
                    return;
                }

                let triggered_action = render_preset_bar(
                    panel_ui,
                    palette,
                    self.active_action.as_ref(),
                    &mut self.custom_instruction,
                    self.is_loading,
                    self.should_focus_custom_once,
                );
                self.should_focus_custom_once = false;
                if let Some(requested_action) = triggered_action {
                    self.start_rewrite(requested_action, &ctx);
                }

                panel_ui.add_space(6.0);

                let elapsed_ms = self
                    .request_started_at
                    .map(|started| u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX))
                    .unwrap_or(0);
                let active_status = build_loading_status_label(self.active_action.as_ref());

                central_action = render_preview_workspace(
                    panel_ui,
                    palette,
                    PreviewRenderState {
                        source_text: &mut self.source_text,
                        selection_source: self.selection_source,
                        selection_preview: self.selection_buffer.as_deref(),
                        clipboard_preview: self.clipboard_buffer.as_deref(),
                        is_source_expanded: &mut self.is_source_expanded,
                        result_text: &mut self.result_text,
                        view_mode: &mut self.view_mode,
                        is_loading: self.is_loading,
                        elapsed_ms,
                        active_status_label: &active_status,
                        error_message: self.error_message.as_deref(),
                        did_fallback: self.did_fallback,
                        should_focus_source: self.should_focus_source_once,
                    },
                );
                self.should_focus_source_once = false;
            });

        if let Some(target) = model_target {
            let pending_action = if central_action != PreviewAction::None {
                central_action
            } else {
                footer_action
            };
            self.handle_preview_action(pending_action, target, &ctx);
        }

        if let Some(capturer) = self.screenshot_capturer.as_mut()
            && capturer.advance_and_check_close(&ctx)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

fn non_empty_trimmed_option(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn build_loading_status_label(action: Option<&RewriteAction>) -> String {
    match action {
        Some(active) => format!("Applying {}", active.label()),
        None => "Rewriting text".to_string(),
    }
}
