use std::env;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::platform::PasteShortcut;

const NIRI_SOCKET_ENV_VAR: &str = "NIRI_SOCKET";
const NIRI_IPC_TIMEOUT_MS: u64 = 500;
const MAX_NIRI_RESPONSE_BYTES: u64 = 256 * 1024;

const TERMINAL_APP_ID_MARKERS: [&str; 12] = [
    "ghostty",
    "alacritty",
    "kitty",
    "wezterm",
    "foot",
    "konsole",
    "gnome-terminal",
    "tilix",
    "rio",
    "st-256color",
    "xterm",
    "urxvt",
];

/// Focused window metadata captured before QuickWrite takes focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetWindowContext {
    pub app_id: Option<String>,
    pub paste_shortcut: PasteShortcut,
}

/// Queries Niri IPC synchronously at startup so terminals receive `Ctrl+Shift+V`.
pub fn detect_target_paste_shortcut() -> TargetWindowContext {
    let app_id = query_focused_window_app_id();
    let paste_shortcut = match app_id.as_deref() {
        Some(id_text) if is_terminal_app_id(id_text) => PasteShortcut::CtrlShiftV,
        _ => PasteShortcut::CtrlV,
    };
    TargetWindowContext {
        app_id,
        paste_shortcut,
    }
}

/// Returns true when the Wayland `app_id` identifies a terminal expecting `Ctrl+Shift+V`.
pub fn is_terminal_app_id(app_id: &str) -> bool {
    let lowered = app_id.trim().to_ascii_lowercase();
    if lowered.is_empty() {
        return false;
    }
    TERMINAL_APP_ID_MARKERS
        .iter()
        .any(|marker| lowered == *marker || lowered.ends_with(&format!(".{marker}")))
}

/// Focuses an existing window matching `target_app_id` in Niri; returns `true` when found and focused.
pub fn focus_existing_window_by_app_id(target_app_id: &str) -> bool {
    let Some(window_id) = find_window_id_by_app_id(target_app_id) else {
        return false;
    };

    let focus_payload = format!("{{\"Action\":{{\"FocusWindow\":{{\"id\":{window_id}}}}}}}\n");
    if let Some(reply) = send_niri_ipc_request(&focus_payload)
        && reply.contains("\"Ok\"")
    {
        return true;
    }

    Command::new("niri")
        .args(["msg", "action", "focus-window", "--id", &window_id.to_string()])
        .status()
        .is_ok_and(|exit_status| exit_status.success())
}

/// Queries live Niri windows via IPC and returns the first window ID matching `target_app_id`.
pub fn find_window_id_by_app_id(target_app_id: &str) -> Option<u64> {
    let raw_windows = send_niri_ipc_request("\"Windows\"\n")?;
    parse_window_id_for_app_id(&raw_windows, target_app_id)
}

/// Parses Niri `"Windows"` JSON response and extracts the numeric window ID for `target_app_id`.
pub fn parse_window_id_for_app_id(raw_json: &str, target_app_id: &str) -> Option<u64> {
    let expected_id = target_app_id.trim();
    if expected_id.is_empty() {
        return None;
    }
    let parsed: Value = serde_json::from_str(raw_json).ok()?;
    let windows = parsed.get("Ok")?.get("Windows")?.as_array()?;
    for window_entry in windows {
        let Some(candidate_app_id) = window_entry.get("app_id").and_then(Value::as_str) else {
            continue;
        };
        if candidate_app_id.trim().eq_ignore_ascii_case(expected_id)
            && let Some(window_id) = window_entry.get("id").and_then(Value::as_u64)
        {
            return Some(window_id);
        }
    }
    None
}

fn send_niri_ipc_request(request_line: &str) -> Option<String> {
    let socket_path = env::var(NIRI_SOCKET_ENV_VAR).ok()?;
    let trimmed_path = socket_path.trim();
    if trimmed_path.is_empty() {
        return None;
    }

    let timeout = Duration::from_millis(NIRI_IPC_TIMEOUT_MS);
    let mut stream = UnixStream::connect(trimmed_path).ok()?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    stream.write_all(request_line.as_bytes()).ok()?;
    let _ = stream.shutdown(std::net::Shutdown::Write);

    let mut raw_response = String::new();
    stream
        .take(MAX_NIRI_RESPONSE_BYTES)
        .read_to_string(&mut raw_response)
        .ok()?;
    Some(raw_response)
}

fn query_focused_window_app_id() -> Option<String> {
    let raw_response = send_niri_ipc_request("\"FocusedWindow\"\n")?;
    parse_focused_window_app_id(&raw_response)
}

fn parse_focused_window_app_id(raw_json: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(raw_json).ok()?;
    let app_id = parsed
        .get("Ok")?
        .get("FocusedWindow")?
        .get("app_id")?
        .as_str()?;
    let trimmed = app_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_string())
}
