<p align="center">
  <img src="assets/icons/lumagrade_128.png" width="96" height="96" alt="Lumagrade Icon" />
</p>

<h1 align="center">Lumagrade</h1>

<p align="center">
  Open-source, offline GPU-accelerated color grading studio for Linux and Windows.<br />
  Built with Rust, egui, and a 16-bit linear float <code>wgpu</code> + WGSL pipeline.
</p>

<p align="center">
  <a href="https://github.com/ArizalMuluk/lumagrade/actions/workflows/ci.yml">
    <img src="https://github.com/ArizalMuluk/lumagrade/actions/workflows/ci.yml/badge.svg" alt="CI" />
  </a>
  <a href="https://github.com/ArizalMuluk/lumagrade/releases">
    <img src="https://img.shields.io/github/v/release/ArizalMuluk/lumagrade?include_prereleases&color=E8963A" alt="Release" />
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/license-GPL--3.0-4CC38A" alt="License: GPL-3.0" />
  </a>
  <img src="https://img.shields.io/badge/platform-Linux%20%7C%20Windows-232325" alt="Platforms" />
</p>

<p align="center">
  <img src="assets/screenshots/lumagrade_color_wheels.png" alt="Lumagrade Color Page with 4-Way Color Wheels, Split Wipe, Serial Node Graph, and RGB Parade" width="100%" />
</p>

<p align="center">
  <em>Color Page workspace showing 4-Way Primaries Color Wheels (Lift / Gamma / Gain / Offset), Split Wipe comparison, 4-Node Serial Graph, and live 10-bit RGB Parade.</em>
</p>

---

## Overview

Lumagrade is a lightweight, fully offline desktop color grading application inspired by professional DI color suites. It runs natively on Linux and Windows with zero cloud dependencies, zero telemetry, and a real-time 16-bit linear float GPU grading pipeline (`Rgba16Float`) verified for parity between the WGSL shader and CPU reference math.

> **Early Development (`v0.2.0`)**: Lumagrade is actively being built step by step. Bug reports, ideas, and pull requests are welcome.

## Features

- **16-bit Linear Float GPU Engine (`wgpu` + WGSL)**
  - Supports 8-bit and 16-bit images (PNG, JPEG, TIFF, WebP, BMP) decoded into linear `f16` textures.
  - Non-blocking background threads for image import (drag & drop / File Open) and full-resolution offscreen GPU export so the viewport stays responsive.
  - Exact 1:1 parity between live viewport grading, exported images, and the CPU reference pipeline (covered by automated headless GPU tests).
- **Color Page Workspace**
  - **Primaries Deck**: Temperature, Tint, Exposure (`-5.0` to `+5.0 EV`), Contrast, Highlights, Shadows, Whites, Blacks, Vibrance, and Saturation.
  - **4-Way Color Wheels**: Lift, Gamma, Gain, and Offset with luminance-preserving 2D chroma trackballs (`Shift + drag` for fine 0.25x precision), rotary Master Luminance wheels, and monospace `Y / R / G / B` readouts.
  - **Interactive 4-Node Serial Graph**: `01 White balance -> 02 Tone & light -> 03 Color wheels -> 04 Color & presence` with per-node GPU bypass (`Ctrl+D` or click the node number badge).
  - **Live Scopes**: Real-time 10-bit calibrated RGB Parade waveform and RGB/Luma Histogram, plus Clip Info.
  - **Gallery Stills & JSON Presets**: Built-in starter looks (including `Teal & Orange`, `Cinematic Warm`, `Cool Moody`, `Film Matte`, `High Contrast B&W`), Grab Still (`Ctrl+G`), and portable `.json` preset import/export.
  - **Viewport Tools**: Smooth cursor-centered zoom and pan, hold-`\` Original bypass, draggable Split Wipe comparison, and live RGB/Luma Eyedropper.
  - **Full Undo / Redo**: Drag-grouped history (`Ctrl+Z` / `Ctrl+Shift+Z`) with interactive Grade History timeline.
- **Video-Ready Architecture**
  - The `MediaSource` / `Frame` abstraction in `src/media/mod.rs` decouples media decoding from the GPU grading engine to support future video decoding without rewriting the shader or UI.

### Primaries Deck Preview

<p align="center">
  <img src="assets/screenshots/lumagrade_primaries.png" alt="Lumagrade Primaries Deck with White Balance, Tonal Range, Color Presence, and RGB Parade" width="100%" />
</p>

## Installation

### Linux (Prebuilt Binary + Desktop Icon)

Downloads the latest Linux release, installs application icons, and registers a desktop launcher in your Application Menu:

```bash
curl -fsSL https://raw.githubusercontent.com/ArizalMuluk/lumagrade/main/install.sh | bash
```

Uninstall on Linux:

```bash
curl -fsSL https://raw.githubusercontent.com/ArizalMuluk/lumagrade/main/uninstall.sh | bash
```

### Windows (PowerShell + Start Menu & Desktop Shortcut)

Downloads `lumagrade.exe`, adds it to your User `PATH`, and creates Start Menu and Desktop shortcuts:

```powershell
irm https://raw.githubusercontent.com/ArizalMuluk/lumagrade/main/install.ps1 | iex
```

Uninstall on Windows:

```powershell
irm https://raw.githubusercontent.com/ArizalMuluk/lumagrade/main/uninstall.ps1 | iex
```

## Build from Source

Requires the [Rust toolchain](https://rustup.rs/) (stable). On Linux, also install GTK3 development headers for native file dialogs (`libgtk-3-dev` and `pkg-config` on Debian/Ubuntu).

```bash
git clone https://github.com/ArizalMuluk/lumagrade.git
cd lumagrade
cargo run --release
```

To install your local build with desktop shortcuts and icons:

```bash
# Linux
./install.sh --from-source
```

```powershell
# Windows (PowerShell)
.\install.ps1 -FromSource
```

Run checks and tests (including headless GPU WGSL vs CPU parity tests):

```bash
cargo check --all-targets
cargo test
```

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl + O` | Import image |
| `Ctrl + S` | Export full-resolution graded image |
| `Ctrl + Z` | Undo |
| `Ctrl + Y` / `Ctrl + Shift + Z` | Redo |
| `Ctrl + D` | Toggle bypass on selected serial node |
| `Ctrl + G` | Grab current look to Gallery Stills |
| `\` (hold) | Preview Original (bypass all grading) |
| `0` | Zoom fit to screen |
| `1` | Zoom 100% (1:1) |
| `Shift + drag` (Color Wheel) | Fine precision mode (0.25x) |
| Double-click slider / wheel | Reset control to neutral |
| Double-click viewer | Toggle Fit / 100% zoom |

## Roadmap

Planned features under exploration:

- Tone Curves (RGB / Luma spline curves)
- Vectorscope and HSL Qualifier (secondary color isolation)
- 3D LUT (`.cube`) import and export
- Video timeline and decoding support

See [CHANGELOG.md](CHANGELOG.md) for the full release history.

## Contributing

Contributions are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request.

## License

Copyright (c) 2026 ArizalMuluk and Lumagrade contributors.

Lumagrade is free and open-source software licensed under the **GNU General Public License v3.0 (GPL-3.0-or-later)**. You are free to use Lumagrade for personal or commercial grading projects, study it, and contribute improvements. Any modified or redistributed versions of Lumagrade must remain open-source under the same license and retain original copyright attribution.
