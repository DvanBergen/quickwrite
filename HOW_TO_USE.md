# How to Use QuickWrite

**Platform Notice:** QuickWrite is tested on **Arch Linux** and **CachyOS** with **Niri (Wayland)** only. Other Wayland compositors and Linux distributions are untested.

## Requirements

- Arch Linux or CachyOS with Niri
- `wl-clipboard` (`wl-paste`, `wl-copy`)
- `wtype` (or `/dev/uinput` write permission for the `PasteInjector` fallback)
- One AI backend:
  - **Google Gemini** via a free or paid API key from Google AI Studio (`https://aistudio.google.com/`), or
  - **Local Ollama** (`ollama-cuda` for NVIDIA GPUs or `ollama` for CPU)

## Installation Options

### 1. Double-Click Release Bundle (GUI Terminal Prompt)

1. Download `quickwrite-v0.1.0-linux-x86_64.tar.gz` from the GitHub Releases page.
2. Extract the archive and double-click `Install-QuickWrite.desktop` inside your file manager (or run `./install.sh` in the extracted folder).
3. Accept the prompts to install missing `pacman` dependencies (`wl-clipboard`, `wtype`) and add the Niri window rule and `Mod+Alt+W` shortcut.

### 2. One-Line Terminal Installer

```bash
curl -fsSL https://raw.githubusercontent.com/DvanBergen/quickwrite/main/install.sh | bash
```

If you prefer automatic defaults without interactive prompts:

```bash
curl -fsSL https://raw.githubusercontent.com/DvanBergen/quickwrite/main/install.sh | bash -s -- --yes
```

### 3. Build from Source

```bash
git clone https://github.com/DvanBergen/quickwrite.git
cd quickwrite
./install.sh --from-source
```

## Daily Workflow

### Screenshot Text / OCR to Clipboard (`Mod+Alt+O`)

1. Press `Mod+Alt+O` and drag a box over any text, error message, code, or numbers on screen.
2. QuickWrite extracts the verbatim text via Gemini Vision (with automatic local Tesseract fallback when offline) and copies only the text to your Wayland clipboard.
3. Press `Ctrl+V` anywhere to paste the extracted text.

### Text Rewrite Overlay (`Mod+Alt+W`)

1. **Select or copy text** in any application.
   - Highlighted text goes into the Wayland Primary Selection.
   - Text copied with `Ctrl+C` stays in your clipboard.
2. **Open QuickWrite** with `Mod+Alt+W`.
   - If QuickWrite is already open, pressing `Mod+Alt+W` brings the existing window back into focus instead of opening a second instance.
3. **Choose input source if needed.**
   - Inside the `Original` card, QuickWrite shows side-by-side **Selection** and **Clipboard** buttons whenever captured text is available. Click either button to switch inputs.
4. **Pick a rewrite action:**
   - Press `1` (`Rephrase`), `2` (`Formal`), `3` (`Extend`), `4` (`Shorten`), or `5` (`Proofread`).
   - Or press `/` to jump to the custom instruction bar (for example, `Translate to Dutch cleanly`) and press `Enter`.
5. **Inspect and refine:**
   - Switch between **Clean** (editable output) and **Diff** (word-level additions and removals).
   - Change the active model anytime from the dropdown in the bottom-left footer bar.
6. **Paste back or copy:**
   - `Ctrl+Enter` or **Replace**: copies the result, closes QuickWrite, returns focus to your target window, and sends `Ctrl+V` (or `Ctrl+Shift+V` in detected terminals such as Ghostty, Alacritty, Kitty, WezTerm, or Foot).
   - `Ctrl+Shift+C` or **Copy**: copies the result to your clipboard without closing.
   - Top-left red **`(x)` button** or **`Esc`**: closes QuickWrite without pasting.

## Configuring Google Gemini (Live Model Selector)

1. Open **Settings** in QuickWrite.
2. Paste your API key into **API Key** (or export `GEMINI_API_KEY` in your shell) and click **Save Settings**.
3. QuickWrite queries Google's `/v1beta/models` endpoint via the `x-goog-api-key` header and populates the model dropdowns in both Settings and the footer bar with compatible text models available for your key.

Credentials are stored locally at `~/.config/quickwrite/config.json` with `0600` file permissions and redacted from logs.

## Configuring Local Offline Ollama + Boot Preload

Install and start Ollama on Arch Linux / CachyOS (example for NVIDIA GPUs):

```bash
sudo pacman -S ollama-cuda
sudo systemctl enable --now ollama
ollama pull gemma3:12b
```

For Dutch grammar and rewriting on local hardware:

- `openeurollm-dutch` (`ollama pull jobautomation/openeurollm-dutch`) or `gemma3:12b` provide strong Dutch phrasing.
- `qwen3:14b` or `qwen3:8b` work well as non-Google multilingual alternatives.

To keep the model loaded in VRAM across boot so Ollama avoids cold-start latency:

1. Run `sudo systemctl edit ollama.service` and add:

```ini
[Service]
Environment="OLLAMA_KEEP_ALIVE=-1"
```

2. Reload and restart Ollama:

```bash
sudo systemctl daemon-reload
sudo systemctl restart ollama
```

3. Run `sudo systemctl edit --force --full ollama-preload.service` and add (replace the model name if needed):

```ini
[Unit]
Description=Preload Ollama model into VRAM on boot
After=ollama.service
Requires=ollama.service

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/usr/bin/curl -s http://127.0.0.1:11434/api/generate -d '{"model": "gemma3:12b", "keep_alive": -1}'

[Install]
WantedBy=multi-user.target
```

4. Enable the preload hook and verify with `ollama ps`:

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now ollama-preload.service
ollama ps
```

If you need full GPU VRAM before launching a game, run `ollama stop <model-name>`.

## Troubleshooting

- **Replace does not paste automatically:** Check that `wtype` is installed (`which wtype`) or configure `uinput` permissions. As a quick fallback, disable **Auto-paste on Replace** in Settings so `Replace` copies and closes cleanly.
- **Shortcut `Mod+Alt+W` does nothing:** Check `~/.config/niri/config.kdl` contains the `// BEGIN QUICKWRITE` block and ensure `~/.local/bin` is on your `PATH`. Run `niri validate` to check compositor syntax.

## Uninstall

```bash
curl -fsSL https://raw.githubusercontent.com/DvanBergen/quickwrite/main/install.sh | bash -s -- --uninstall
```

Remove `~/.config/quickwrite` manually if you also want to delete saved settings and API keys.
