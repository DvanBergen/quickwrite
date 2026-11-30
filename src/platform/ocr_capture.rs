use std::io::{ErrorKind, Read, Write};
use std::process::{Command, Stdio};

use crate::platform::PlatformError;

const MAX_OCR_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const PNG_MAGIC_HEADER: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Captures a user-selected Wayland screen region as PNG bytes without saving or overwriting clipboard.
pub fn capture_screen_region_png() -> Result<Option<Vec<u8>>, PlatformError> {
    match try_capture_with_dms() {
        Ok(result) => Ok(result),
        Err(CaptureToolMissing) => try_capture_with_slurp_and_grim(),
        Err(CaptureExecutionError(message)) => Err(PlatformError::ScreenshotFailed(message)),
    }
}

/// Sends a concise desktop notification for OCR results or errors.
pub fn send_desktop_notification(summary: &str, body: &str, is_error: bool) {
    let mut command = Command::new("notify-send");
    command.args(["--app-name=QuickWrite", "--expire-time=3500"]);
    if is_error {
        command.arg("--urgency=critical");
    }
    command
        .arg(summary)
        .arg(body)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _ = command.spawn().map(|mut child| child.wait());
}

enum CaptureOutcome {
    ToolMissing,
    ExecutionError(String),
}

use CaptureOutcome::{ExecutionError as CaptureExecutionError, ToolMissing as CaptureToolMissing};

fn try_capture_with_dms() -> Result<Option<Vec<u8>>, CaptureOutcome> {
    let mut child = Command::new("dms")
        .args([
            "screenshot",
            "region",
            "--stdout",
            "--no-file",
            "--no-clipboard",
            "--no-notify",
            "--no-confirm",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|io_error| {
            if io_error.kind() == ErrorKind::NotFound {
                CaptureToolMissing
            } else {
                CaptureExecutionError(io_error.to_string())
            }
        })?;

    let captured_bytes = read_bounded_stdout(&mut child)?;
    let status = child
        .wait()
        .map_err(|io_error| CaptureExecutionError(io_error.to_string()))?;

    if captured_bytes.is_empty() {
        return Ok(None);
    }
    if !status.success() {
        return Err(CaptureExecutionError(format!(
            "dms screenshot exited with status {status}"
        )));
    }
    validate_png_bytes(captured_bytes)
        .map(Some)
        .map_err(CaptureExecutionError)
}

fn try_capture_with_slurp_and_grim() -> Result<Option<Vec<u8>>, PlatformError> {
    let slurp_output = Command::new("slurp")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|io_error| {
            PlatformError::ScreenshotFailed(format!(
                "Neither `dms` nor `slurp` is available for region selection ({io_error})."
            ))
        })?;

    if !slurp_output.status.success() {
        return Ok(None);
    }
    let geometry = String::from_utf8_lossy(&slurp_output.stdout).trim().to_string();
    if geometry.is_empty() {
        return Ok(None);
    }

    let mut grim_child = Command::new("grim")
        .args(["-g", &geometry, "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|io_error| {
            PlatformError::ScreenshotFailed(format!("Failed launching `grim`: {io_error}"))
        })?;

    let captured_bytes = read_bounded_stdout(&mut grim_child).map_err(|outcome| match outcome {
        CaptureToolMissing => PlatformError::ScreenshotFailed("`grim` not found.".to_string()),
        CaptureExecutionError(message) => PlatformError::ScreenshotFailed(message),
    })?;
    let status = grim_child
        .wait()
        .map_err(|io_error| PlatformError::ScreenshotFailed(io_error.to_string()))?;
    if !status.success() {
        return Err(PlatformError::ScreenshotFailed(format!(
            "grim exited with status {status}"
        )));
    }

    validate_png_bytes(captured_bytes)
        .map(Some)
        .map_err(PlatformError::ScreenshotFailed)
}

fn read_bounded_stdout(child: &mut std::process::Child) -> Result<Vec<u8>, CaptureOutcome> {
    let mut captured_bytes = Vec::new();
    if let Some(stdout_pipe) = child.stdout.take() {
        let mut bounded_reader = stdout_pipe.take((MAX_OCR_IMAGE_BYTES + 1) as u64);
        bounded_reader
            .read_to_end(&mut captured_bytes)
            .map_err(|io_error| CaptureExecutionError(io_error.to_string()))?;
    }
    if captured_bytes.len() > MAX_OCR_IMAGE_BYTES {
        return Err(CaptureExecutionError(
            "Captured screenshot exceeded the 8 MiB size limit.".to_string(),
        ));
    }
    Ok(captured_bytes)
}

fn validate_png_bytes(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if bytes.starts_with(&PNG_MAGIC_HEADER) {
        return Ok(bytes);
    }
    Err("Captured region did not return valid PNG image data.".to_string())
}

/// Writes bytes into a child process stdin and reads bounded UTF-8 stdout cleanly.
pub(crate) fn run_piped_command(
    program: &str,
    args: &[&str],
    stdin_bytes: &[u8],
    max_stdout_bytes: usize,
) -> Result<Vec<u8>, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|io_error| format!("Failed launching `{program}`: {io_error}"))?;

    if let Some(mut stdin_pipe) = child.stdin.take() {
        stdin_pipe
            .write_all(stdin_bytes)
            .map_err(|io_error| format!("Failed writing stdin to `{program}`: {io_error}"))?;
    }

    let mut stdout_bytes = Vec::new();
    if let Some(stdout_pipe) = child.stdout.take() {
        stdout_pipe
            .take((max_stdout_bytes + 1) as u64)
            .read_to_end(&mut stdout_bytes)
            .map_err(|io_error| format!("Failed reading `{program}` stdout: {io_error}"))?;
    }
    if stdout_bytes.len() > max_stdout_bytes {
        return Err(format!("`{program}` output exceeded {max_stdout_bytes} bytes."));
    }

    let output = child
        .wait_with_output()
        .map_err(|io_error| format!("Failed waiting for `{program}`: {io_error}"))?;
    if !output.status.success() {
        let stderr_text = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr_text.is_empty() {
            format!("`{program}` exited with status {}", output.status)
        } else {
            stderr_text
        });
    }

    Ok(stdout_bytes)
}
