# Contributing to Lumagrade

Thank you for your interest in contributing to **Lumagrade**! This project is developed openly and welcomes bug reports, UI refinements, math/shader improvements, and new color grading tools.

## Getting Started

1. Fork the repository on GitHub and clone your fork:
   ```bash
   git clone https://github.com/<your-username>/lumagrade.git
   cd lumagrade
   ```
2. On Linux, make sure `pkg-config` and `libgtk-3-dev` (or equivalent for your distro) are installed.
3. Build and run tests:
   ```bash
   cargo check --all-targets
   cargo test
   ```

## Guidelines

- **Keep GPU and CPU math in sync**: Any change to the color grading pipeline in `src/gpu/shader.wgsl` must match `apply_grade_cpu` in `src/grading/mod.rs`. Make sure `wgsl_gpu_pipeline_matches_cpu_reference` passes.
- **Keep the UI responsive**: Avoid blocking the UI thread with heavy file I/O, image encoding/decoding, or synchronous GPU readbacks.
- **Stay consistent with the UI style**: Lumagrade uses a neutral Graphite Dark palette, vector `UiIcon` line icons (no emojis in the app UI), sentence-case labels, and monospace tabular readouts.
- **Small, focused pull requests**: One feature or bug fix per PR makes review faster and easier.

## Submitting a Pull Request

1. Create a feature branch (`git checkout -b feat/your-feature`).
2. Make sure `cargo check --all-targets` builds with zero warnings and `cargo test` passes.
3. Update `CHANGELOG.md` if your PR introduces a user-facing feature or fix.
4. Open a Pull Request against `main` describing what changed and why.
