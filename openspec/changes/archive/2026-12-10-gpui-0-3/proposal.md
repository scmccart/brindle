# Proposal

## Why

GPUI now lives in its own repository (`zed-industries/gpui`), and its first release from there, 0.3.0 (2026-12-09), is the line that will get fixes. Brindle is pinned to 0.2.2 (2025-10-22), which is now frozen. 0.3.0 also brings Linux fixes a terminal needs, through two optional dependency patches the gpui README lists: one stops a flood of idle callbacks from starving input and repaints, and one turns an EGL driver quirk from a panic into an error.

## What Changes

- Move `brindle` and `brindle-ui` from `gpui` 0.2.2 to 0.3.0, and add `gpui_platform` 0.3.0, the crate that now supplies each operating system's platform (`gpui_platform::application()` and `headless()` replace `Application::new()` and `Application::headless()`).
- Port Brindle's code to the 0.3.0 API wherever the compiler requires it, with no change in behaviour.
- Linux rendering moves from GPUI's Blade/Vulkan renderer to its wgpu renderer. wgpu still prefers Vulkan, and falls back to OpenGL ES through EGL when no Vulkan device is available, where 0.2.2's Blade renderer, Vulkan-only on Linux, could not open a window. Windows keeps GPUI's Direct3D 11 renderer.
- Add the gpui README's `calloop` and `khronos-egl` entries to the workspace's `[patch.crates-io]`, each pinned to its fork's commit. Leave out `windows-capture` (screen capture, a feature Brindle doesn't enable) and `wasm_thread` (web only).
- Move the Rust pin in `rust-toolchain.toml` from 1.99.1 to 1.100.0, the toolchain gpui 0.3.0 is built and tested with (it uses `str::trim_prefix`, which 1.99 lacks).
- Reseed `Cargo.lock` from gpui 0.3.0's own lockfile, as was done for 0.2.2.
- Update the docs that name the old renderer or the 0.2.2 build notes (README, AGENTS.md, code map, the dependency-warning note).

## Capabilities

### New Capabilities
<!-- none -->

### Modified Capabilities
- `terminal-rendering`: the GPU rendering requirement names Vulkan on Linux, falling back to OpenGL ES when no Vulkan device is available.

## Impact

- Code: `src/main.rs` and `ui/examples/gallery.rs` (application start), `src/settings.rs` (headless app), and every module the 0.3.0 API changes touch, across `brindle`, `brindle-ui`, and the GPUI test windows in their tests.
- Dependencies: `gpui` 0.3.0, `gpui_platform` 0.3.0, and the platform and renderer crates it pulls in (`gpui_platform_linux`, `gpui_platform_windows`, `gpui_renderer_wgpu`, `gpui_renderer_d3d11`). Two git dependencies, from Zed's `calloop` and `khronos-egl` forks, which CI and packaging fetch over the network.
- Build: `Cargo.lock` reseeded; the `[profile.dev.package."*"] opt-level = 2` reason ("Blade is unusable unoptimized") is re-checked for wgpu.
- CI and e2e: the headless runs under `scripts/with-xvfb` render through wgpu on Mesa's lavapipe; the perf suite's numbers are re-baselined against the new renderer.
- No wire, config or state-file change, so no protocol version moves.
