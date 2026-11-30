#!/usr/bin/env bash
set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INSTALL_BIN_DIR="${HOME}/.local/bin"
INSTALL_BIN_PATH="${INSTALL_BIN_DIR}/quickwrite"
NIRI_CONFIG_PATH="${HOME}/.config/niri/config.kdl"

BEGIN_MARKER="// BEGIN QUICKWRITE"
END_MARKER="// END QUICKWRITE"

configure_niri=false
for arg in "$@"; do
    case "${arg}" in
        --configure-niri)
            configure_niri=true
            ;;
        --help|-h)
            echo "Usage: $0 [--configure-niri]"
            exit 0
            ;;
        *)
            echo "Unknown option: ${arg}" >&2
            exit 1
            ;;
    esac
done

echo "Building QuickWrite release binary..."
cargo build --release --manifest-path "${PROJECT_ROOT}/Cargo.toml"

mkdir -p "${INSTALL_BIN_DIR}"
install -m 0755 "${PROJECT_ROOT}/target/release/quickwrite" "${INSTALL_BIN_PATH}"
echo "Installed ${INSTALL_BIN_PATH}"

if [[ "${configure_niri}" == false ]]; then
    exit 0
fi

if [[ ! -f "${NIRI_CONFIG_PATH}" ]]; then
    echo "Niri config not found at ${NIRI_CONFIG_PATH}" >&2
    exit 1
fi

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

if ! niri validate; then
    echo "niri validate failed; restoring ${backup_path}" >&2
    cp "${backup_path}" "${NIRI_CONFIG_PATH}"
    exit 1
fi

echo "Updated ${NIRI_CONFIG_PATH} (backup at ${backup_path}) and validated with niri validate."
