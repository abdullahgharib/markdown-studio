#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -lt 3 ] || [ "$#" -gt 4 ]; then
  echo "Usage: $0 <version> <binary_path> <output_deb_path> [arch]" >&2
  exit 1
fi

VERSION="${1#v}"
BINARY_PATH="$2"
OUTPUT_DEB="$3"
ARCH="${4:-amd64}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"

DESKTOP_FILE="${SCRIPT_DIR}/markdown-studio.desktop"
ICON_FILE="${SCRIPT_DIR}/markdown-studio.png"
LICENSE_FILE="${REPO_ROOT}/LICENSE"

if [ ! -f "${BINARY_PATH}" ]; then
  echo "Error: binary not found at ${BINARY_PATH}" >&2
  exit 1
fi
if [ ! -f "${DESKTOP_FILE}" ]; then
  echo "Error: desktop file not found at ${DESKTOP_FILE}" >&2
  exit 1
fi
if [ ! -f "${ICON_FILE}" ]; then
  echo "Error: icon file not found at ${ICON_FILE}" >&2
  exit 1
fi
if [ ! -f "${LICENSE_FILE}" ]; then
  echo "Error: LICENSE file not found at ${LICENSE_FILE}" >&2
  exit 1
fi

STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "${STAGE_DIR}"' EXIT

mkdir -p \
  "${STAGE_DIR}/DEBIAN" \
  "${STAGE_DIR}/usr/bin" \
  "${STAGE_DIR}/usr/share/applications" \
  "${STAGE_DIR}/usr/share/icons/hicolor/256x256/apps" \
  "${STAGE_DIR}/usr/share/doc/markdown-studio"

install -m 0755 "${BINARY_PATH}" "${STAGE_DIR}/usr/bin/markdown-studio"
ln -s "markdown-studio" "${STAGE_DIR}/usr/bin/markdown_studio"
install -m 0644 "${DESKTOP_FILE}" "${STAGE_DIR}/usr/share/applications/markdown-studio.desktop"
install -m 0644 "${ICON_FILE}" "${STAGE_DIR}/usr/share/icons/hicolor/256x256/apps/markdown-studio.png"
install -m 0644 "${LICENSE_FILE}" "${STAGE_DIR}/usr/share/doc/markdown-studio/copyright"

INSTALLED_SIZE="$(du -sk "${STAGE_DIR}/usr" | awk '{print $1}')"

cat > "${STAGE_DIR}/DEBIAN/control" <<EOF
Package: markdown-studio
Version: ${VERSION}
Section: editors
Priority: optional
Architecture: ${ARCH}
Maintainer: Abdullah Gharib <abdullahgharib@users.noreply.github.com>
Homepage: https://github.com/abdullahgharib/markdown-studio
Depends: libc6 (>= 2.35), libgtk-3-0, libxcb-render0, libxcb-shape0, libxcb-xfixes0, libxkbcommon0, libssl3, libatk1.0-0, libgdk-pixbuf-2.0-0, libpango-1.0-0, libcairo2, libgl1, libx11-6
Installed-Size: ${INSTALLED_SIZE}
Description: Ultra-fast native desktop Markdown reader and WYSIWYG studio editor
 Markdown Studio is a single-binary native Rust desktop Markdown reader,
 WYSIWYG studio editor, and document exporter featuring 2D LaTeX math,
 native Mermaid diagrams, Excel-like table formulas, BiDi/RTL support,
 and zero-dependency PDF/DOCX/HTML5/JSON exports.
EOF

mkdir -p "$(dirname "${OUTPUT_DEB}")"
dpkg-deb --build --root-owner-group "${STAGE_DIR}" "${OUTPUT_DEB}"
echo "Built Debian package: ${OUTPUT_DEB}"
