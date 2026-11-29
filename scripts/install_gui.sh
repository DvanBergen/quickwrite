#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [[ -x "${SCRIPT_DIR}/install.sh" ]]; then
    INSTALLER_PATH="${SCRIPT_DIR}/install.sh"
elif [[ -x "${SCRIPT_DIR}/../install.sh" ]]; then
    INSTALLER_PATH="$(cd "${SCRIPT_DIR}/.." && pwd)/install.sh"
else
    echo "Could not locate install.sh beside this launcher." >&2
    exit 1
fi

if [[ -t 0 && -t 1 ]]; then
    "${INSTALLER_PATH}" "$@"
    exit 0
fi

quoted_args=""
if [[ $# -gt 0 ]]; then
    printf -v quoted_args ' %q' "$@"
fi
printf -v quoted_installer '%q' "${INSTALLER_PATH}"
run_command="${quoted_installer}${quoted_args}; status=\$?; echo ''; read -r -p 'Press Enter to close...' _; exit \${status}"

if command -v ghostty >/dev/null 2>&1; then
    exec ghostty -e bash -lc "${run_command}"
elif command -v kitty >/dev/null 2>&1; then
    exec kitty bash -lc "${run_command}"
elif command -v alacritty >/dev/null 2>&1; then
    exec alacritty -e bash -lc "${run_command}"
elif command -v foot >/dev/null 2>&1; then
    exec foot bash -lc "${run_command}"
elif command -v wezterm >/dev/null 2>&1; then
    exec wezterm start -- bash -lc "${run_command}"
elif command -v konsole >/dev/null 2>&1; then
    exec konsole -e bash -lc "${run_command}"
elif command -v gnome-terminal >/dev/null 2>&1; then
    exec gnome-terminal -- bash -lc "${run_command}"
elif command -v xterm >/dev/null 2>&1; then
    exec xterm -e bash -lc "${run_command}"
else
    echo "No supported terminal emulator found. Run ${INSTALLER_PATH} directly from a terminal." >&2
    exit 1
fi
