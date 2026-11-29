# QuickWrite Architecture

> Tested on Arch Linux and CachyOS with Niri (Wayland) only.

## Layer Structure

- `src/models/`: Pure domain logic without filesystem or network I/O (`rewrite.rs` prompt assembly, validation, and sanitization; `diff.rs` bounded word-level LCS diff).
- `src/config/`: Private `0600` JSON persistence at `$XDG_CONFIG_HOME/quickwrite/config.json`, redacted `Debug` output for credentials, and loopback SSRF validation for Ollama endpoints.
- `src/providers/`: Polymorphic `RewriteProvider` trait implemented by `GeminiProvider` (`x-goog-api-key` header plus `/v1beta/models` live discovery) and `OllamaProvider` (`/api/chat` + `/api/tags`), orchestrated by `HybridRewriteRouter`.
- `src/platform/`: Dual Wayland Primary Selection and regular clipboard capture (`wl-paste`, `wl-copy`), Niri `FocusedWindow` / `Windows` / `FocusWindow` IPC helpers, single-instance lock (`single_instance.rs`), and `PasteInjector` using `wtype` or pre-warmed `evdev` `/dev/uinput`.
- `src/ui/`: Native `egui 0.37` overlay with fixed top header (`header_bar.rs` with macOS `(x)` close button), fixed bottom footer (`footer_bar.rs` with live model selector), preview and source switcher (`preview_panel.rs`), word-diff rendering (`diff_view.rs`), settings coordinator (`settings_coordinator.rs`, `settings_panel.rs`), background worker (`worker.rs`), canonical themes (`theme.rs`), and PNG screenshot capture (`screenshot.rs`).
