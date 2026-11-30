use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;

use eframe::{NativeOptions, egui};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

use quickwrite::config::{AppSettings, AppTheme, SettingsStore};
use quickwrite::models::RewriteAction;
use quickwrite::platform::{
    PasteInjector, PendingPasteAction, SelectionSource, SingleInstanceGuard, build_captured_text,
    capture_initial_selection, capture_screen_region_png, detect_target_paste_shortcut,
    execute_pending_paste, focus_existing_window_by_app_id, send_desktop_notification,
    write_clipboard,
};
use quickwrite::providers::extract_text_from_png_hybrid;
use quickwrite::ui::{AppLaunchOptions, QuickWriteApp, initialize_fonts_and_theme};

const WINDOW_TITLE: &str = "QuickWrite";
const WAYLAND_APP_ID: &str = "quickwrite";
const DEFAULT_WINDOW_WIDTH_PX: f32 = 680.0;
const DEFAULT_WINDOW_HEIGHT_PX: f32 = 540.0;
const MIN_WINDOW_WIDTH_PX: f32 = 560.0;
const MIN_WINDOW_HEIGHT_PX: f32 = 440.0;

struct CliArguments {
    demo_text: Option<String>,
    demo_clipboard: Option<String>,
    demo_result: Option<String>,
    theme_override: Option<AppTheme>,
    initial_preset: Option<RewriteAction>,
    show_diff: bool,
    open_settings: bool,
    ocr_region: bool,
    ocr_file: Option<PathBuf>,
    screenshot_out: Option<PathBuf>,
}

fn initialize_tracing() {
    let env_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("quickwrite=info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .try_init();
}

fn parse_cli_arguments() -> Result<CliArguments, String> {
    let mut args = std::env::args().skip(1);
    let mut parsed = CliArguments {
        demo_text: None,
        demo_clipboard: None,
        demo_result: None,
        theme_override: None,
        initial_preset: None,
        show_diff: false,
        open_settings: false,
        ocr_region: false,
        ocr_file: None,
        screenshot_out: None,
    };

    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--help" | "-h" => return Err(usage_text()),
            "--show-diff" => parsed.show_diff = true,
            "--open-settings" => parsed.open_settings = true,
            "--ocr" => parsed.ocr_region = true,
            "--ocr-file" => {
                parsed.ocr_file = Some(PathBuf::from(take_flag_value(&mut args, "--ocr-file")?));
            }
            "--demo-text" => parsed.demo_text = Some(take_flag_value(&mut args, "--demo-text")?),
            "--demo-clipboard" => {
                parsed.demo_clipboard = Some(take_flag_value(&mut args, "--demo-clipboard")?)
            }
            "--demo-result" => {
                parsed.demo_result = Some(take_flag_value(&mut args, "--demo-result")?)
            }
            "--theme" => {
                let raw = take_flag_value(&mut args, "--theme")?;
                parsed.theme_override = Some(
                    AppTheme::from_slug(&raw)
                        .ok_or_else(|| format!("Unknown theme '{raw}'. Use mocha, nature, or hearth."))?,
                );
            }
            "--preset" => {
                let raw = take_flag_value(&mut args, "--preset")?;
                parsed.initial_preset = Some(RewriteAction::from_preset_slug(&raw).ok_or_else(|| {
                    format!("Unknown preset '{raw}'. Use rephrase, formal, extend, shorten, or proofread.")
                })?);
            }
            "--screenshot-out" => {
                parsed.screenshot_out =
                    Some(PathBuf::from(take_flag_value(&mut args, "--screenshot-out")?));
            }
            unknown_flag => return Err(format!("Unknown argument '{unknown_flag}'.\n\n{}", usage_text())),
        }
    }

    Ok(parsed)
}

fn take_flag_value(args: &mut impl Iterator<Item = String>, flag_name: &str) -> Result<String, String> {
    args.next()
        .ok_or_else(|| format!("Missing value for {flag_name}.\n\n{}", usage_text()))
}

fn usage_text() -> String {
    "Usage: quickwrite [OPTIONS]\n  \
--ocr                                                Capture screen region and copy extracted text\n  \
--ocr-file <PATH>                                    Extract text from PNG file and copy to clipboard\n  \
--preset <rephrase|formal|extend|shorten|proofread>  Trigger preset immediately\n  \
--theme <mocha|nature|hearth>                        Override active theme\n  \
--demo-text <TEXT>                                   Pre-fill selection input\n  \
--demo-clipboard <TEXT>                              Pre-fill clipboard option\n  \
--demo-result <TEXT>                                 Pre-fill result preview\n  \
--show-diff                                          Start in word-diff view\n  \
--open-settings                                      Open directly on Settings view\n  \
--screenshot-out <PATH>                              Capture window PNG and exit"
        .to_string()
}

fn run_ocr_mode(ocr_file_path: Option<&PathBuf>) -> ExitCode {
    let settings = match SettingsStore::new_default() {
        Ok(store) => store.load().unwrap_or_default(),
        Err(_) => AppSettings::default(),
    };

    let png_bytes = match ocr_file_path {
        Some(path) => match fs::read(path) {
            Ok(bytes) => bytes,
            Err(io_error) => {
                let msg = format!("Cannot read OCR image {}: {io_error}", path.display());
                error!("{msg}");
                send_desktop_notification("QuickWrite OCR failed", &msg, true);
                return ExitCode::FAILURE;
            }
        },
        None => match capture_screen_region_png() {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return ExitCode::SUCCESS,
            Err(capture_error) => {
                let msg = capture_error.to_string();
                error!("{msg}");
                send_desktop_notification("QuickWrite OCR failed", &msg, true);
                return ExitCode::FAILURE;
            }
        },
    };

    match extract_text_from_png_hybrid(&settings, &png_bytes) {
        Ok(result) => {
            if let Err(clipboard_error) = write_clipboard(&result.extracted_text) {
                let msg = clipboard_error.to_string();
                error!("{msg}");
                send_desktop_notification("QuickWrite OCR failed", &msg, true);
                return ExitCode::FAILURE;
            }
            let char_count = result.extracted_text.chars().count();
            let line_count = result.extracted_text.lines().count();
            let summary = if result.did_fallback_from_gemini {
                format!(
                    "Copied {char_count} chars ({line_count} lines) via {} fallback",
                    result.backend.display_label()
                )
            } else {
                format!(
                    "Copied {char_count} chars ({line_count} lines) via {}",
                    result.backend.display_label()
                )
            };
            info!("{summary}");
            send_desktop_notification("QuickWrite OCR copied to clipboard", &summary, false);
            ExitCode::SUCCESS
        }
        Err(ocr_error) => {
            let msg = ocr_error.to_string();
            error!("{msg}");
            send_desktop_notification("QuickWrite OCR failed", &msg, true);
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    initialize_tracing();
    let cli_args = match parse_cli_arguments() {
        Ok(args) => args,
        Err(message) => {
            println!("{message}");
            return ExitCode::SUCCESS;
        }
    };

    if cli_args.ocr_region || cli_args.ocr_file.is_some() {
        return run_ocr_mode(cli_args.ocr_file.as_ref());
    }

    let is_interactive = cli_args.screenshot_out.is_none();
    let single_instance_guard = if is_interactive {
        if focus_existing_window_by_app_id(WAYLAND_APP_ID) {
            info!("QuickWrite already open; focused existing window.");
            return ExitCode::SUCCESS;
        }
        match SingleInstanceGuard::try_acquire() {
            Some(guard) => Some(guard),
            None => {
                let _ = focus_existing_window_by_app_id(WAYLAND_APP_ID);
                info!("QuickWrite instance already starting; exiting duplicate.");
                return ExitCode::SUCCESS;
            }
        }
    } else {
        None
    };

    let target_context = detect_target_paste_shortcut();
    let initial_capture = if cli_args.demo_text.is_some() || cli_args.demo_clipboard.is_some() {
        let has_only_demo_text =
            cli_args.demo_text.is_some() && cli_args.demo_clipboard.is_none();
        let mut demo_capture = build_captured_text(cli_args.demo_text, cli_args.demo_clipboard);
        if has_only_demo_text && !demo_capture.text.is_empty() {
            demo_capture.source = SelectionSource::Demo;
        }
        demo_capture
    } else {
        capture_initial_selection()
    };

    let injector_handle = if is_interactive {
        Some(thread::spawn(PasteInjector::initialize))
    } else {
        None
    };

    let settings_store = match SettingsStore::new_default() {
        Ok(store) => store,
        Err(config_error) => {
            error!("Cannot resolve configuration directory: {config_error}");
            return ExitCode::FAILURE;
        }
    };

    let mut settings: AppSettings = match settings_store.load() {
        Ok(loaded) => loaded,
        Err(load_error) => {
            warn!("Failed loading settings, falling back to defaults: {load_error}");
            AppSettings::default()
        }
    };
    if let Some(theme_override) = cli_args.theme_override {
        settings.theme = theme_override;
    }

    let pending_paste_slot: Arc<Mutex<Option<PendingPasteAction>>> = Arc::new(Mutex::new(None));
    let slot_for_ui = Arc::clone(&pending_paste_slot);
    let startup_theme = settings.theme;

    let native_options = NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_app_id(WAYLAND_APP_ID)
            .with_inner_size([DEFAULT_WINDOW_WIDTH_PX, DEFAULT_WINDOW_HEIGHT_PX])
            .with_min_inner_size([MIN_WINDOW_WIDTH_PX, MIN_WINDOW_HEIGHT_PX])
            .with_decorations(true)
            .with_resizable(true),
        ..Default::default()
    };

    let launch_options = AppLaunchOptions {
        initial_capture,
        target_context,
        settings,
        settings_store,
        initial_preset: cli_args.initial_preset,
        initial_demo_result: cli_args.demo_result,
        initial_show_diff: cli_args.show_diff,
        initial_open_settings: cli_args.open_settings,
        screenshot_output_path: cli_args.screenshot_out,
        pending_paste_slot: slot_for_ui,
    };

    if let Err(eframe_error) = eframe::run_native(
        WINDOW_TITLE,
        native_options,
        Box::new(move |creation_ctx| {
            initialize_fonts_and_theme(&creation_ctx.egui_ctx, startup_theme);
            Ok(Box::new(QuickWriteApp::new(creation_ctx, launch_options)))
        }),
    ) {
        error!("QuickWrite UI failed: {eframe_error}");
        return ExitCode::FAILURE;
    }

    drop(single_instance_guard);

    let queued_paste = pending_paste_slot
        .lock()
        .ok()
        .and_then(|mut guard| guard.take());

    if let Some(paste_action) = queued_paste {
        let prewarmed = injector_handle.and_then(|handle| handle.join().ok());
        if let Err(paste_error) = execute_pending_paste(paste_action, prewarmed) {
            error!("Replace copy/paste failed: {paste_error}");
            return ExitCode::FAILURE;
        }
    }

    ExitCode::SUCCESS
}
