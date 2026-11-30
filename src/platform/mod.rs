pub mod niri;
pub mod ocr_capture;
pub mod paste_injector;
pub mod single_instance;

use std::io::{Read, Write};
use std::process::{Command, Stdio};

use thiserror::Error;

use crate::models::{MAX_INPUT_TEXT_BYTES, normalize_source_text};

pub use niri::{
    TargetWindowContext, detect_target_paste_shortcut, focus_existing_window_by_app_id,
    is_terminal_app_id, parse_window_id_for_app_id,
};
pub use ocr_capture::{capture_screen_region_png, send_desktop_notification};
pub use paste_injector::{
    PasteBackendKind, PasteInjector, PasteShortcut, PendingPasteAction, execute_pending_paste,
};
pub use single_instance::SingleInstanceGuard;

/// Where the initial text buffer originated when QuickWrite launched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionSource {
    PrimarySelection,
    Clipboard,
    Empty,
    Demo,
}

impl SelectionSource {
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::PrimarySelection => "From selection",
            Self::Clipboard => "From clipboard",
            Self::Empty => "Manual input",
            Self::Demo => "Preview mode",
        }
    }
}

/// Captured initial selection and clipboard buffers for optional source switching and paste restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedText {
    pub text: String,
    pub source: SelectionSource,
    pub selection_text: Option<String>,
    pub clipboard_text: Option<String>,
    pub previous_clipboard: Option<String>,
}

/// Platform integration failures (Wayland clipboard, Niri IPC, or paste injection).
#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("Clipboard helper `wl-copy` failed: {0}")]
    ClipboardWriteFailed(String),
    #[error("Clipboard helper `wl-paste` failed: {0}")]
    ClipboardReadFailed(String),
    #[error("Paste injection failed: {0}")]
    PasteInjectionFailed(String),
    #[error("Screenshot capture failed: {0}")]
    ScreenshotFailed(String),
}

/// Builds a dual-buffer `CapturedText` from optional Primary Selection and Clipboard strings.
pub fn build_captured_text(
    raw_primary: Option<String>,
    raw_clipboard: Option<String>,
) -> CapturedText {
    let selection_text = raw_primary.as_deref().and_then(|raw| normalize_source_text(raw).ok());
    let clipboard_text = raw_clipboard
        .as_deref()
        .and_then(|raw| normalize_source_text(raw).ok());

    if let Some(selected) = selection_text.as_ref() {
        return CapturedText {
            text: selected.clone(),
            source: SelectionSource::PrimarySelection,
            selection_text,
            clipboard_text,
            previous_clipboard: raw_clipboard,
        };
    }

    if let Some(copied) = clipboard_text.as_ref() {
        return CapturedText {
            text: copied.clone(),
            source: SelectionSource::Clipboard,
            selection_text,
            clipboard_text,
            previous_clipboard: raw_clipboard,
        };
    }

    CapturedText {
        text: String::new(),
        source: SelectionSource::Empty,
        selection_text: None,
        clipboard_text: None,
        previous_clipboard: raw_clipboard,
    }
}

/// Captures highlighted Wayland Primary Selection alongside regular clipboard (`Ctrl+C`).
pub fn capture_initial_selection() -> CapturedText {
    let regular_clipboard = read_wayland_selection(false);
    let primary_selection = read_wayland_selection(true);
    build_captured_text(primary_selection, regular_clipboard)
}

/// Writes UTF-8 text into the Wayland clipboard via `wl-copy`.
pub fn write_clipboard(text: &str) -> Result<(), PlatformError> {
    let mut child = Command::new("wl-copy")
        .args(["--type", "text/plain;charset=utf-8"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|io_error| PlatformError::ClipboardWriteFailed(io_error.to_string()))?;

    if let Some(mut stdin_pipe) = child.stdin.take() {
        stdin_pipe
            .write_all(text.as_bytes())
            .map_err(|io_error| PlatformError::ClipboardWriteFailed(io_error.to_string()))?;
    }

    let status = child
        .wait()
        .map_err(|io_error| PlatformError::ClipboardWriteFailed(io_error.to_string()))?;
    if !status.success() {
        return Err(PlatformError::ClipboardWriteFailed(format!(
            "wl-copy exited with status {status}"
        )));
    }
    Ok(())
}

fn read_wayland_selection(use_primary: bool) -> Option<String> {
    let mut command = Command::new("wl-paste");
    if use_primary {
        command.arg("--primary");
    }
    command
        .arg("--no-newline")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let mut child = command.spawn().ok()?;
    let mut captured_bytes = Vec::new();
    if let Some(stdout_pipe) = child.stdout.take() {
        let mut bounded_reader = stdout_pipe.take((MAX_INPUT_TEXT_BYTES + 1) as u64);
        let _ = bounded_reader.read_to_end(&mut captured_bytes);
    }

    let status = child.wait().ok()?;
    if !status.success() || captured_bytes.is_empty() {
        return None;
    }
    String::from_utf8(captured_bytes).ok()
}
