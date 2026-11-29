#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-v0.1.0}"
PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="${PROJECT_ROOT}/dist"
BUNDLE_NAME="quickwrite-${VERSION}-linux-x86_64"
STAGING_DIR="${DIST_DIR}/${BUNDLE_NAME}"
TARBALL_NAME="${BUNDLE_NAME}.tar.gz"

echo "Building QuickWrite release binary for ${VERSION}..."
cargo build --release --manifest-path "${PROJECT_ROOT}/Cargo.toml"

rm -rf "${STAGING_DIR}"
mkdir -p "${STAGING_DIR}"

install -m 0755 "${PROJECT_ROOT}/target/release/quickwrite" "${STAGING_DIR}/quickwrite"
install -m 0755 "${PROJECT_ROOT}/install.sh" "${STAGING_DIR}/install.sh"
install -m 0755 "${PROJECT_ROOT}/scripts/install_gui.sh" "${STAGING_DIR}/install_gui.sh"
cp "${PROJECT_ROOT}/README.md" "${STAGING_DIR}/README.md"
cp "${PROJECT_ROOT}/HOW_TO_USE.md" "${STAGING_DIR}/HOW_TO_USE.md"
cp "${PROJECT_ROOT}/LICENSE" "${STAGING_DIR}/LICENSE"

cat > "${STAGING_DIR}/Install-QuickWrite.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Install QuickWrite
Comment=Guided installer for QuickWrite (Arch Linux / CachyOS tested only)
Exec=sh -c 'exec "$(dirname "$1")/install_gui.sh"' _ %k
Terminal=false
Categories=System;Utility;
EOF
chmod 0755 "${STAGING_DIR}/Install-QuickWrite.desktop"

tar -czf "${DIST_DIR}/${TARBALL_NAME}" -C "${DIST_DIR}" "${BUNDLE_NAME}"
install -m 0755 "${PROJECT_ROOT}/install.sh" "${DIST_DIR}/install.sh"

(
    cd "${DIST_DIR}"
    sha256sum "${TARBALL_NAME}" "install.sh" > SHA256SUMS.txt
)

rm -rf "${STAGING_DIR}"

echo "Built release assets in ${DIST_DIR}:"
ls -lh "${DIST_DIR}/${TARBALL_NAME}" "${DIST_DIR}/install.sh" "${DIST_DIR}/SHA256SUMS.txt"
