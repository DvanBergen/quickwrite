use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, KeyCode as EvdevKeyCode, KeyEvent};
use tracing::warn;

use crate::platform::{PlatformError, write_clipboard};

const VIRTUAL_KEYBOARD_NAME: &str = "QuickWrite Virtual Keyboard";
const KEY_STATE_PRESSED: i32 = 1;
const KEY_STATE_RELEASED: i32 = 0;
const KEY_PRESS_SETTLE_MS: u64 = 15;
const CLIPBOARD_RESTORE_DELAY_MS: u64 = 160;

/// Target application paste keychord selected from Niri window inspection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteShortcut {
    CtrlV,
    CtrlShiftV,
}

impl PasteShortcut {
    pub fn display_label(self) -> &'static str {
        match self {
            Self::CtrlV => "Ctrl+V",
            Self::CtrlShiftV => "Ctrl+Shift+V",
        }
    }
}

/// Active backend discovered for injecting synthetic paste shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteBackendKind {
    Wtype,
    Uinput,
    ClipboardOnly,
}

/// Action queued when the user clicks Replace and deferred until the overlay closes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPasteAction {
    pub rewritten_text: String,
    pub previous_clipboard: Option<String>,
    pub shortcut: PasteShortcut,
    pub paste_delay_ms: u64,
    pub should_auto_paste: bool,
    pub should_restore_clipboard: bool,
}

/// Holds either `wtype` capability or a pre-registered `evdev` `/dev/uinput` device.
pub struct PasteInjector {
    virtual_device: Option<VirtualDevice>,
    backend_kind: PasteBackendKind,
}

impl PasteInjector {
    /// Initializes paste injection while the UI renders so udev registration completes early.
    pub fn initialize() -> Self {
        if is_wtype_available() {
            return Self {
                virtual_device: None,
                backend_kind: PasteBackendKind::Wtype,
            };
        }

        match build_virtual_keyboard() {
            Ok(device) => Self {
                virtual_device: Some(device),
                backend_kind: PasteBackendKind::Uinput,
            },
            Err(init_error) => {
                warn!("Virtual paste keyboard unavailable (falling back to Copy): {init_error}");
                Self {
                    virtual_device: None,
                    backend_kind: PasteBackendKind::ClipboardOnly,
                }
            }
        }
    }

    pub fn backend_kind(&self) -> PasteBackendKind {
        self.backend_kind
    }

    /// Emits `Ctrl+V` or `Ctrl+Shift+V` to whichever window currently holds Wayland focus.
    pub fn send_paste_shortcut(&mut self, shortcut: PasteShortcut) -> Result<(), PlatformError> {
        match self.backend_kind {
            PasteBackendKind::Wtype => emit_paste_via_wtype(shortcut),
            PasteBackendKind::Uinput => {
                let Some(device) = self.virtual_device.as_mut() else {
                    return Err(PlatformError::PasteInjectionFailed(
                        "uinput virtual device was not initialized.".to_string(),
                    ));
                };
                emit_paste_via_uinput(device, shortcut)
            }
            PasteBackendKind::ClipboardOnly => Err(PlatformError::PasteInjectionFailed(
                "Neither `wtype` nor `/dev/uinput` is accessible; text remains on clipboard.".to_string(),
            )),
        }
    }
}

impl Drop for PasteInjector {
    fn drop(&mut self) {
        if let Some(device) = self.virtual_device.as_mut() {
            let release_events = [
                *KeyEvent::new(EvdevKeyCode::KEY_V, KEY_STATE_RELEASED),
                *KeyEvent::new(EvdevKeyCode::KEY_LEFTSHIFT, KEY_STATE_RELEASED),
                *KeyEvent::new(EvdevKeyCode::KEY_LEFTCTRL, KEY_STATE_RELEASED),
            ];
            let _ = device.emit(&release_events);
        }
    }
}

/// Runs the queued copy + post-close focus delay + synthetic paste + optional clipboard restore.
pub fn execute_pending_paste(
    action: PendingPasteAction,
    prewarmed_injector: Option<PasteInjector>,
) -> Result<(), PlatformError> {
    write_clipboard(&action.rewritten_text)?;
    if !action.should_auto_paste {
        return Ok(());
    }

    let mut injector = prewarmed_injector.unwrap_or_else(PasteInjector::initialize);
    if injector.backend_kind() == PasteBackendKind::ClipboardOnly {
        return Ok(());
    }

    thread::sleep(Duration::from_millis(action.paste_delay_ms));
    injector.send_paste_shortcut(action.shortcut)?;

    if action.should_restore_clipboard
        && let Some(original_clipboard) = action.previous_clipboard
    {
        thread::sleep(Duration::from_millis(CLIPBOARD_RESTORE_DELAY_MS));
        let _ = write_clipboard(&original_clipboard);
    }

    Ok(())
}

fn is_wtype_available() -> bool {
    Command::new("wtype")
        .arg("-h")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn build_virtual_keyboard() -> Result<VirtualDevice, String> {
    let mut keys = AttributeSet::<EvdevKeyCode>::new();
    keys.insert(EvdevKeyCode::KEY_LEFTCTRL);
    keys.insert(EvdevKeyCode::KEY_LEFTSHIFT);
    keys.insert(EvdevKeyCode::KEY_V);

    let builder = VirtualDevice::builder().map_err(|io_error| io_error.to_string())?;
    builder
        .name(VIRTUAL_KEYBOARD_NAME)
        .with_keys(&keys)
        .map_err(|io_error| io_error.to_string())?
        .build()
        .map_err(|io_error| io_error.to_string())
}

fn emit_paste_via_wtype(shortcut: PasteShortcut) -> Result<(), PlatformError> {
    let mut command = Command::new("wtype");
    command.arg("-M").arg("ctrl");
    if shortcut == PasteShortcut::CtrlShiftV {
        command.arg("-M").arg("shift");
    }
    command.arg("-k").arg("v");
    if shortcut == PasteShortcut::CtrlShiftV {
        command.arg("-m").arg("shift");
    }
    command
        .arg("-m")
        .arg("ctrl")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let output = command
        .output()
        .map_err(|io_error| PlatformError::PasteInjectionFailed(io_error.to_string()))?;
    if !output.status.success() {
        let stderr_text = String::from_utf8_lossy(&output.stderr);
        return Err(PlatformError::PasteInjectionFailed(format!(
            "wtype exited with {}: {}",
            output.status,
            stderr_text.trim()
        )));
    }
    Ok(())
}

fn emit_paste_via_uinput(
    device: &mut VirtualDevice,
    shortcut: PasteShortcut,
) -> Result<(), PlatformError> {
    let mut press_events = vec![*KeyEvent::new(EvdevKeyCode::KEY_LEFTCTRL, KEY_STATE_PRESSED)];
    if shortcut == PasteShortcut::CtrlShiftV {
        press_events.push(*KeyEvent::new(
            EvdevKeyCode::KEY_LEFTSHIFT,
            KEY_STATE_PRESSED,
        ));
    }
    device
        .emit(&press_events)
        .map_err(|io_error| PlatformError::PasteInjectionFailed(io_error.to_string()))?;

    thread::sleep(Duration::from_millis(KEY_PRESS_SETTLE_MS));

    let v_press = [*KeyEvent::new(EvdevKeyCode::KEY_V, KEY_STATE_PRESSED)];
    device
        .emit(&v_press)
        .map_err(|io_error| PlatformError::PasteInjectionFailed(io_error.to_string()))?;

    thread::sleep(Duration::from_millis(KEY_PRESS_SETTLE_MS));

    let mut release_events = vec![*KeyEvent::new(EvdevKeyCode::KEY_V, KEY_STATE_RELEASED)];
    if shortcut == PasteShortcut::CtrlShiftV {
        release_events.push(*KeyEvent::new(
            EvdevKeyCode::KEY_LEFTSHIFT,
            KEY_STATE_RELEASED,
        ));
    }
    release_events.push(*KeyEvent::new(EvdevKeyCode::KEY_LEFTCTRL, KEY_STATE_RELEASED));

    device
        .emit(&release_events)
        .map_err(|io_error| PlatformError::PasteInjectionFailed(io_error.to_string()))?;
    Ok(())
}
