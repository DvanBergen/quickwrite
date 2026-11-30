# QuickWrite

Fast floating AI text-rewriting overlay written in Rust (`egui` / `eframe`) for **Linux Wayland + Niri**.

> **Tested on Arch Linux / CachyOS (Niri Wayland) only.** Other Wayland compositors, X11 sessions, and Linux distributions are untested.

## Highlights

- **Screenshot OCR to Clipboard (`Mod+Alt+O`):** Select any screen region (via `dms screenshot` or `slurp` + `grim`), extract verbatim text/code/numbers using Gemini Vision with automatic local Tesseract fallback, and place the text straight onto your Wayland clipboard for `Ctrl+V`.
- **Single-instance focus (`Mod+Alt+W`):** Pressing `Mod+Alt+W` focuses the open QuickWrite window via Niri IPC instead of spawning duplicates.
- **Selection + Clipboard switcher:** Captures both Wayland Primary Selection (`wl-paste --primary`) and regular clipboard (`Ctrl+C`) on launch so you can switch between them inside the `Original` card.
- **Live model selector:** Queries your Gemini account's `/v1beta/models` endpoint (via `x-goog-api-key` header) and local Ollama (`/api/tags`), updating dropdowns in the footer bar and Settings.
- **Offline Ollama fallback:** Routes to Gemini (`gemini-3.5-flash-lite` default) and automatically falls back to local Ollama (`gemma3:12b` default) when offline in `Hybrid` mode.
- **Presets + Word Diff + Auto-Paste:** Five presets (`1 Rephrase`, `2 Formal`, `3 Extend`, `4 Shorten`, `5 Proofread`), custom instructions (`/`), word-level `Clean` / `Diff` view, macOS-style `(x)` close button, and terminal-aware paste (`Ctrl+V` or `Ctrl+Shift+V`).

## Quick Install (Arch Linux / CachyOS)

Run the guided installer script:

```bash
curl -fsSL https://raw.githubusercontent.com/DvanBergen/quickwrite/main/install.sh | bash
```

Or download the release archive (`quickwrite-v0.1.0-linux-x86_64.tar.gz`) from [GitHub Releases](https://github.com/DvanBergen/quickwrite/releases), extract it, and double-click `Install-QuickWrite.desktop`.

For full usage, Ollama boot preloading, and keybindings, read [HOW_TO_USE.md](HOW_TO_USE.md).

## Build and Test Locally

```bash
cargo test
cargo clippy --all-targets -- -D warnings
./install.sh --from-source
```
