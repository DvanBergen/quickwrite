#!/usr/bin/env bash
set -euo pipefail

REPO_SLUG="DvanBergen/quickwrite"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
INSTALL_BIN_DIR="${HOME}/.local/bin"
INSTALL_BIN_PATH="${INSTALL_BIN_DIR}/quickwrite"
DESKTOP_DIR="${HOME}/.local/share/applications"
DESKTOP_FILE_PATH="${DESKTOP_DIR}/quickwrite.desktop"
NIRI_CONFIG_PATH="${HOME}/.config/niri/config.kdl"
BEGIN_MARKER="// BEGIN QUICKWRITE"
END_MARKER="// END QUICKWRITE"

install_from_source=false
configure_niri=true
assume_yes=false
uninstall_mode=false

usage() {
    cat <<'EOF'
QuickWrite Installer (Tested on Arch Linux / CachyOS + Niri Wayland only)

Usage: install.sh [OPTIONS]
  --from-source   Build from local Cargo sources instead of downloading a release binary
  --no-niri       Skip updating ~/.config/niri/config.kdl
  --yes, -y       Accept prompts automatically
  --uninstall     Remove installed binary, desktop file, and Niri config block
  --help, -h      Show this help message
EOF
}

for arg in "$@"; do
    case "${arg}" in
        --from-source)
            install_from_source=true
            ;;
        --no-niri)
            configure_niri=false
            ;;
        --yes|-y)
            assume_yes=true
            ;;
        --uninstall)
            uninstall_mode=true
            ;;
        --help|-h)
            usage
            exit 0
            ;;
        *)
            echo "Unknown option: ${arg}" >&2
            usage >&2
            exit 1
            ;;
    esac
done

confirm_prompt() {
    local prompt_text="$1"
    if [[ "${assume_yes}" == true ]]; then
        return 0
    fi
    if [[ ! -t 0 ]]; then
        return 0
    fi
    local reply=""
    read -r -p "${prompt_text} [Y/n] " reply
    case "${reply}" in
        ""|[Yy]|[Yy][Ee][Ss])
            return 0
            ;;
        *)
            return 1
            ;;
    esac
}

remove_niri_block() {
    if [[ ! -f "${NIRI_CONFIG_PATH}" ]]; then
        return 0
    fi
    if ! grep -qF "${BEGIN_MARKER}" "${NIRI_CONFIG_PATH}"; then
        return 0
    fi

    local timestamp
    timestamp="$(date +%Y%m%d-%H%M%S)"
    local backup_path="${NIRI_CONFIG_PATH}.bak.${timestamp}"
    cp "${NIRI_CONFIG_PATH}" "${backup_path}"

    python3 - "${NIRI_CONFIG_PATH}" "${BEGIN_MARKER}" "${END_MARKER}" <<'EOF'
import sys
from pathlib import Path

config_path = Path(sys.argv[1])
begin_marker = sys.argv[2]
end_marker = sys.argv[3]

content = config_path.read_text(encoding="utf-8")
start_idx = content.find(begin_marker)
end_idx = content.find(end_marker)
if start_idx != -1 and end_idx != -1 and end_idx > start_idx:
    end_tail = end_idx + len(end_marker)
    updated = content[:start_idx].rstrip() + "\n" + content[end_tail:].lstrip()
    config_path.write_text(updated, encoding="utf-8")
EOF

    if command -v niri >/dev/null 2>&1; then
        if ! niri validate; then
            echo "niri validate failed; restoring ${backup_path}" >&2
            cp "${backup_path}" "${NIRI_CONFIG_PATH}"
            exit 1
        fi
    fi
    echo "Removed QuickWrite block from ${NIRI_CONFIG_PATH} (backup at ${backup_path})."
}

if [[ "${uninstall_mode}" == true ]]; then
    rm -f "${INSTALL_BIN_PATH}" "${DESKTOP_FILE_PATH}"
    remove_niri_block
    echo "QuickWrite binary and desktop launcher removed."
    echo "Saved settings in ${HOME}/.config/quickwrite/config.json were kept intentionally."
    exit 0
fi

echo "====================================================================="
echo "QuickWrite Easy Installer"
echo "Compatibility notice: tested on Arch Linux / CachyOS (Niri Wayland) only."
echo "====================================================================="

missing_runtime_pkgs=()
command -v wl-paste >/dev/null 2>&1 || missing_runtime_pkgs+=("wl-clipboard")
command -v wl-copy >/dev/null 2>&1 || missing_runtime_pkgs+=("wl-clipboard")
command -v wtype >/dev/null 2>&1 || missing_runtime_pkgs+=("wtype")

if [[ ${#missing_runtime_pkgs[@]} -gt 0 ]]; then
    unique_pkgs=()
    for pkg in "${missing_runtime_pkgs[@]}"; do
        if [[ ! " ${unique_pkgs[*]} " =~ " ${pkg} " ]]; then
            unique_pkgs+=("${pkg}")
        fi
    done

    if command -v pacman >/dev/null 2>&1; then
        echo "Missing runtime packages: ${unique_pkgs[*]}"
        if confirm_prompt "Install missing packages with sudo pacman -S --needed ${unique_pkgs[*]}?"; then
            sudo pacman -S --needed "${unique_pkgs[@]}"
        else
            echo "Skipping pacman install. QuickWrite requires wl-clipboard and wtype at runtime."
        fi
    else
        echo "Notice: pacman was not detected. This installer is tested on Arch Linux / CachyOS only." >&2
        echo "Ensure wl-clipboard and wtype are installed on your system." >&2
    fi
fi

mkdir -p "${INSTALL_BIN_DIR}" "${DESKTOP_DIR}"

if [[ "${install_from_source}" == true ]]; then
    if [[ ! -f "${SCRIPT_DIR}/Cargo.toml" ]]; then
        echo "Cargo.toml not found next to install.sh; cannot build from source." >&2
        exit 1
    fi
    command -v cargo >/dev/null 2>&1 || {
        echo "cargo is required for --from-source." >&2
        exit 1
    }
    echo "Building QuickWrite release binary from source..."
    cargo build --release --manifest-path "${SCRIPT_DIR}/Cargo.toml"
    install -m 0755 "${SCRIPT_DIR}/target/release/quickwrite" "${INSTALL_BIN_PATH}"
elif [[ -x "${SCRIPT_DIR}/quickwrite" ]]; then
    echo "Installing bundled QuickWrite binary from ${SCRIPT_DIR}..."
    install -m 0755 "${SCRIPT_DIR}/quickwrite" "${INSTALL_BIN_PATH}"
else
    command -v curl >/dev/null 2>&1 || { echo "curl is required to download release assets." >&2; exit 1; }
    command -v python3 >/dev/null 2>&1 || { echo "python3 is required to parse release metadata." >&2; exit 1; }
    command -v sha256sum >/dev/null 2>&1 || { echo "sha256sum is required to verify download integrity." >&2; exit 1; }

    tmp_dir="$(mktemp -d)"
    trap 'rm -rf "${tmp_dir}"' EXIT

    echo "Querying latest QuickWrite release from GitHub (${REPO_SLUG})..."
    release_json="$(curl -fsSL "https://api.github.com/repos/${REPO_SLUG}/releases/latest")"
    release_tag="$(
        python3 - <<'EOF' <<< "${release_json}"
import json
import sys

payload = json.load(sys.stdin)
print(payload.get("tag_name", ""))
EOF
    )"

    if [[ -z "${release_tag}" ]]; then
        echo "Failed to resolve latest release tag from GitHub." >&2
        exit 1
    fi

    tarball_name="quickwrite-${release_tag}-linux-x86_64.tar.gz"
    base_dl_url="https://github.com/${REPO_SLUG}/releases/download/${release_tag}"
    echo "Downloading ${tarball_name} and SHA256SUMS.txt..."
    curl -fsSL "${base_dl_url}/${tarball_name}" -o "${tmp_dir}/${tarball_name}"
    curl -fsSL "${base_dl_url}/SHA256SUMS.txt" -o "${tmp_dir}/SHA256SUMS.txt"

    echo "Verifying SHA-256 checksum..."
    (cd "${tmp_dir}" && sha256sum -c SHA256SUMS.txt --ignore-missing)

    tar -xzf "${tmp_dir}/${tarball_name}" -C "${tmp_dir}"
    extracted_binary="${tmp_dir}/quickwrite-${release_tag}-linux-x86_64/quickwrite"
    if [[ ! -x "${extracted_binary}" ]]; then
        echo "Extracted archive did not contain quickwrite binary." >&2
        exit 1
    fi
    install -m 0755 "${extracted_binary}" "${INSTALL_BIN_PATH}"
fi

cat > "${DESKTOP_FILE_PATH}" <<EOF
[Desktop Entry]
Type=Application
Name=QuickWrite
Comment=Floating AI text-rewriting overlay for Wayland and Niri
Exec=${INSTALL_BIN_PATH}
Terminal=false
Categories=Utility;TextTools;
StartupWMClass=quickwrite
EOF
chmod 0644 "${DESKTOP_FILE_PATH}"

echo "Installed binary to ${INSTALL_BIN_PATH}"
echo "Installed desktop entry to ${DESKTOP_FILE_PATH}"

if [[ "${configure_niri}" == true && -f "${NIRI_CONFIG_PATH}" ]]; then
    if confirm_prompt "Configure Niri floating window rule and Mod+Alt+W shortcut in ${NIRI_CONFIG_PATH}?"; then
        timestamp="$(date +%Y%m%d-%H%M%S)"
        backup_path="${NIRI_CONFIG_PATH}.bak.${timestamp}"
        cp "${NIRI_CONFIG_PATH}" "${backup_path}"

        python3 - "${NIRI_CONFIG_PATH}" "${INSTALL_BIN_PATH}" "${BEGIN_MARKER}" "${END_MARKER}" <<'EOF'
import sys
from pathlib import Path

config_path = Path(sys.argv[1])
bin_path = sys.argv[2]
begin_marker = sys.argv[3]
end_marker = sys.argv[4]

block = f"""{begin_marker}
window-rule {{
    match app-id="^quickwrite$"
    open-floating true
    default-column-width {{ fixed 680; }}
    default-window-height {{ fixed 540; }}
}}

binds {{
    Mod+Alt+W hotkey-overlay-title="QuickWrite AI Rewrite" {{ spawn "{bin_path}"; }}
    Mod+Alt+O hotkey-overlay-title="QuickWrite Screenshot OCR" {{ spawn "{bin_path}" "--ocr"; }}
}}
{end_marker}"""

content = config_path.read_text(encoding="utf-8")
start_idx = content.find(begin_marker)
end_idx = content.find(end_marker)
if start_idx != -1 and end_idx != -1 and end_idx > start_idx:
    end_tail = end_idx + len(end_marker)
    updated = content[:start_idx].rstrip() + "\n\n" + block + "\n" + content[end_tail:].lstrip()
else:
    updated = content.rstrip() + "\n\n" + block + "\n"

config_path.write_text(updated, encoding="utf-8")
EOF

        if command -v niri >/dev/null 2>&1; then
            if ! niri validate; then
                echo "niri validate failed; restoring ${backup_path}" >&2
                cp "${backup_path}" "${NIRI_CONFIG_PATH}"
                exit 1
            fi
        fi
        echo "Updated ${NIRI_CONFIG_PATH} (backup at ${backup_path})."
    fi
elif [[ "${configure_niri}" == true ]]; then
    echo "Niri config not found at ${NIRI_CONFIG_PATH}; skipped keybind setup."
fi

echo ""
echo "Installation complete."
echo "Add ${HOME}/.local/bin to PATH if not already present, then press Mod+Alt+W or run: quickwrite"
