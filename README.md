# Markdown Studio

**An ultra-fast, native desktop Markdown reader, WYSIWYG studio editor, and document exporter written in Rust.**

[![License: AGPL v3](https://img.shields.io/badge/License-AGPLv3-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2024-orange.svg)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey.svg)](#installation)
[![CI](https://github.com/abdullahgharib/markdown-studio/actions/workflows/ci.yml/badge.svg)](https://github.com/abdullahgharib/markdown-studio/actions/workflows/ci.yml)

**Current Version:** `0.8.11` (`markdown_studio`)

---

## Why Markdown Studio?

Most modern Markdown editors bundle a full Chromium browser via Electron, consume hundreds of megabytes of RAM, and lag on multi-megabyte documents—or rely on external toolchains (Pandoc, LaTeX, Node.js) for diagrams, math, and exports.

**Markdown Studio** compiles to a single native Rust binary (~21 MB on Windows) powered by `eframe`/`egui`, `ropey`, and `comrak`:

- **No Electron, No Browser Runtime** — instant cold startup, low memory footprint, and smooth 60–120 FPS rendering.
- **Built for Massive Files** — $O(\log n)$ `ropey::Rope` edits, $O(\log B)$ Fenwick-tree viewport virtualization, off-thread AST parsing ($\ge 32\text{ KB}$), and SIMD literal search via `memchr` let you open and edit 10 MB+ Markdown files smoothly.
- **Four Synchronized Modes with Natural Word/Notepad Editing** — switch seamlessly between **WYSIWYG (`Ctrl+1`)**, **Split (`Ctrl+2`)**, **Reader (`Ctrl+3`)**, and **Source (`Ctrl+4`)**, with **multi-line / cross-block selection (`Shift+Arrow`, mouse drag, and full-document `Ctrl+A`)** in WYSIWYG mode, full clipboard/delete/typing over selections, and **visual blank-line preservation** when pressing Enter multiple times.
- **Native 2D LaTeX Math & Scientific Calculator** — render fractions, roots, matrices, integrals, and aligned equations natively, or click `= Calculate` / `⚡ Auto-Calc` to evaluate expressions and variables in place.
- **Native 6-Type Mermaid Engine** — vector rendering for Flowchart, Sequence, State, Class, ER, and Pie diagrams with zero Node.js/browser dependencies.
- **Excel-Like Table Formulas** — interactive 8×8 table picker, Formula Bar (`SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `IF`, `A1:B3`, `ABOVE`/`LEFT`/`BELOW`/`RIGHT`), and lossless cached Markdown persistence (`<!-- =FORMULA -->`).
- **First-Class BiDi & Arabic / Persian / Urdu Support** — UAX #9 paragraph direction detection, contextual Arabic/Persian/Urdu shaping, RTL bracket mirroring, and bijective logical-to-visual cursor editing.
- **Rich Media, Lightbox & In-Place WYSIWYG Captions**: Native rendering for local and online (`http://`/`https://`) raster images (PNG, JPEG, WebP, TIFF), **animated GIFs**, and **crisp 2× SVG/SVGZ** graphics — click any image in **Reader Mode** (inline, inside tables, lists, or blockquotes) to open an enlarged **zoomable lightbox** (`50%–400%` / `Esc`), or click any image label in **WYSIWYG Mode** to edit captions in place (`Ctrl+Z` undoable) without switching to Source mode.
- **Zero-Dependency Exports** — export directly to **Vector PDF** (with clickable outline bookmarks, internal `#anchor`/footnote links, and configurable headers/footers), **Word (`.docx`)**, **Standalone HTML5**, **Structured JSON**, or print via OS spoolers.

---

## Screenshots

![Markdown Studio Demo](docs/screenshots/demo.gif)

| WYSIWYG Mode (Light) | Split Mode (Dark) | Reader Mode (Sepia) |
| :---: | :---: | :---: |
| ![WYSIWYG Light](docs/screenshots/wysiwyg-light.png) | ![Split Dark](docs/screenshots/split-dark.png) | ![Reader Sepia](docs/screenshots/reader-sepia.png) |

---

## Feature Highlights

### Workspace & Productivity
- **VS Code / Chrome-Style Multi-Tab Workspace**: Open multiple files, drag tabs to reorder, drag tabs out to spawn new windows, or drop tabs across running Markdown Studio windows (preserving unsaved edits).
- **Single-Instance File Forwarding**: Opening files from your OS file manager or CLI forwards them as new tabs in the active window (`--new-window` / `-n` opens a separate window).
- **File Explorer & Live Outline Sidebars**: Lazy cached directory tree with search and file-type filters (`All`, `MD`, `Text`, `Code`), plus a collapsible, searchable heading Outline with live scroll-spy.
- **Smart Rich-Text & Image Paste (`Ctrl+V`)**: Paste formatted content from websites, Word, Google Docs, or Excel/Sheets directly as clean GFM Markdown, or paste clipboard screenshots straight into `assets/` (`Ctrl+Shift+V` pastes verbatim plain text).
- **Context-Aware Right-Click Menus**: Full right-click menus with keyboard navigation (`Arrow` keys/`Enter`/`Esc`), nested `Formatting ▸` / `Headings ▸` submenus, and Light/Sepia/Dark theming across **Source/WYSIWYG/Split**, **Reader/Preview** (strictly read-only in Reader, supporting links, images, code/Math/Mermaid blocks, and Markdown/TSV table copy/recalc/edit), **Tab Bar**, and **File Explorer** (rename, confirmed delete, reveal, and path copy within workspace boundaries).
- **Crash-Safe Auto-Recovery & External Diff Detection**: Automatic session snapshots (`session.json` + streaming `recovery/` drafts) and clean auto-reload / visual diff modal when files change on disk.
- **Writing Goals & Reading Time**: Status bar word/character counts, estimated reading time, and configurable writing goal tracker.
- **Three Paper Themes & Unlimited System Font Preferences**: **Light** (*Classic Paper*), **Sepia** (*Warm Paper*), and **Dark** (*Midnight Studio*), crisp vector-rendered toolbar chrome icons, searchable pickers supporting **any installed OS font** (`.ttf`, `.otf`, `.ttc`, `.otc` via native OS font discovery) or built-in preset individually for Menu/UI, Source Editor, and Reader/WYSIWYG along with configurable font sizes (`Settings -> Appearance & Fonts`, `Ctrl+,`), page width and line spacing, `F11` Focus Mode, `Ctrl+Scroll`/Pinch zoom (`60%–200%`), and middle-click two-arrow auto-scroll.
- **Built-In GitHub Auto-Updater & Release Notes (`Settings -> Updates`)**: Automatically checks GitHub Releases on startup (toggleable), shows **"What's Changed"** release notes inside a dedicated Update dialog (`↑ vX.Y.Z` top-bar pill) and **Settings -> Updates**, lets you **Skip This Version**, and downloads & atomically installs the new release binary with an unsaved-changes safety check.
- **Full Configurable Link & Media Security Settings (`Settings -> Security`)**: Individually enable or disable every link category and resource policy — External Links (`http/https/mailto`), Local File Links, Remote Image Loading, and safe-by-default opt-in controls for Executable/Script Files, UNC Network Shares (`\\server\share`), NTFS Alternate Data Streams (`file.txt:stream`), `javascript:`, `vbscript:`, and `data:` URIs (with safety warnings and `Restore Safe Defaults`).

### Publishing & Export
- **Vector PDF**: Paginated PDFs with hierarchical `H1`–`H6` outline bookmarks, clickable URL/`#anchor`/footnote annotations, configurable `{title}`/`{page}`/`{pages}`/`{date}` headers and footers, embedded local images, and high-DPI rasterized Mermaid & 2D math figures.
- **Word (`.docx`)**: Native OpenXML packages with Word Navigation Pane headings, clickable anchors and footnotes, `Cambria Math` inline equations, embedded Mermaid/2D math PNGs, RTL `w:bidi` support, and styled code/table blocks.
- **HTML5 & JSON**: Self-contained responsive HTML5 with sticky outline navigation and base64 assets, plus structured AST/outline/stats JSON.

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+1` / `2` / `3` / `4` | Switch View Mode (WYSIWYG / Split / Reader / Source) |
| `F11` | Toggle distraction-free Focus Mode |
| `Ctrl+N` / `Ctrl+T` / `Ctrl+W` | New untitled tab / Close active tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Cycle next / previous tab |
| `Ctrl+O` / `Ctrl+S` / `Ctrl+Shift+S` | Open / Save / Save As |
| `Ctrl+P` | Print Settings dialog |
| `Ctrl+Z` / `Ctrl+Y` (`Ctrl+Shift+Z`) | Undo / Redo |
| `Ctrl+V` / `Ctrl+Shift+V` | Smart Rich-Text & Image Paste / Paste Plain Text |
| `Ctrl+B` / `Ctrl+I` / `Ctrl+U` / `Ctrl+K` | Bold / Italic / Underline / Insert Link |
| `Ctrl+F` / `Ctrl+H` / `F3` / `Shift+F3` | Find & Replace / Next & Previous match |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Zoom In / Zoom Out / Reset (100%) |
| `Ctrl+,` | Open Settings & Preferences (Appearance/Fonts, Security, OS Integration) |
| `Ctrl+Scroll` / Trackpad Pinch | Smooth Zoom (`60%–200%`) |
| `Middle-Click` / `Middle-Drag` | Two-arrow smooth auto-scroll |
| `Click` (Reader) / `Ctrl+Click` (Edit) | Open external URLs, relative `.md` files, `#anchor`, or `[^footnote]` |

---

## Installation

### Package Managers

#### Scoop (Windows)
```powershell
scoop bucket add markdown-studio https://github.com/abdullahgharib/markdown-studio
scoop install markdown-studio
```

#### Homebrew (macOS & Linux)
```bash
brew tap abdullahgharib/markdown-studio https://github.com/abdullahgharib/markdown-studio
brew install markdown-studio
```

#### APT (Debian / Ubuntu)
Install from the hosted GPG-signed APT repository:
```bash
curl -fsSL https://abdullahgharib.github.io/markdown-studio/public.gpg | sudo gpg --dearmor -o /usr/share/keyrings/markdown-studio-archive-keyring.gpg
echo "deb [arch=amd64 signed-by=/usr/share/keyrings/markdown-studio-archive-keyring.gpg] https://abdullahgharib.github.io/markdown-studio stable main" | sudo tee /etc/apt/sources.list.d/markdown-studio.list
sudo apt-get update && sudo apt-get install markdown-studio
```
*(Or download `markdown-studio_<version>_amd64.deb` directly from [GitHub Releases](../../releases) and run `sudo apt install ./markdown-studio_<version>_amd64.deb`.)*

#### Nix (Flakes & NixOS)
```bash
# Run directly without installing:
nix run github:abdullahgharib/markdown-studio

# Or install into your profile:
nix profile install github:abdullahgharib/markdown-studio
```
*(Non-flake `nix-build` is also supported via `default.nix` from a local clone.)*

### Prebuilt Binaries (Recommended)
Download the latest release for **Windows**, **Linux**, or **macOS** from [GitHub Releases](../../releases). Prebuilt Linux `x86_64` binaries are built against Ubuntu 22.04 (`GLIBC 2.35+`) for compatibility across Ubuntu 22.04/24.04/26.04, Debian 12+, Fedora, Arch, and other modern distributions.

### Build from Source

Prerequisites: [Rust toolchain](https://rustup.rs/) (stable, edition 2024).

#### Windows
```powershell
git clone https://github.com/abdullahgharib/markdown-studio.git
cd markdown-studio
cargo build --release
# Output: target\release\markdown_studio.exe
```
*(Optional: If Windows SDK `rc.exe` is installed, `build.rs` embeds the app icon and `VERSIONINFO` metadata automatically. You can also register Windows Explorer context menus via **Settings -> OS Integration** under `HKCU\Software\Classes` without admin rights.)*

#### Linux (Ubuntu / Debian)
Install the system libraries required by `eframe`/`egui` and `rfd`, then build:
```bash
sudo apt-get update
sudo apt-get install -y \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libxkbcommon-dev libssl-dev libgtk-3-dev libatk1.0-dev \
  libgdk-pixbuf-2.0-dev libpango1.0-dev libcairo2-dev fonts-dejavu-core fonts-liberation

cargo build --release
# Output: target/release/markdown_studio
```

#### macOS
Ensure Xcode Command Line Tools (`xcode-select --install`) are installed, then build:
```bash
cargo build --release
# Output: target/release/markdown_studio
```

---

## Documentation & Internals

- **[ARCHITECTURE.md](ARCHITECTURE.md)** — System architecture diagram, core performance invariants, module map, settings schema, environment variables, and Criterion benchmark results.
- **[changelog.md](changelog.md)** — Full version history.
- **[CONTRIBUTING.md](CONTRIBUTING.md)** — Development setup, testing commands, and pull request guidelines.

---

## Contributing

Contributions are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request, or use our [Bug Report](.github/ISSUE_TEMPLATE/bug_report.md) and [Feature Request](.github/ISSUE_TEMPLATE/feature_request.md) templates.

---

## License

Markdown Studio is free and open-source software licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)**. See [LICENSE](LICENSE) for the full license text.
