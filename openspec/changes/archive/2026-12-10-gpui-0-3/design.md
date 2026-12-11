# Design

## Context

Brindle builds on `gpui` 0.2.2 from crates.io, whose platform layer and Blade renderer sit inside the `gpui` crate. In 0.3.0, published from `zed-industries/gpui`, `gpui` holds the framework only. Each platform is its own crate (`gpui_platform_linux`, `gpui_platform_windows`, and so on), and `gpui_platform` picks the current one (`application()`, `headless()`, `current_platform()`). Linux renders through `gpui_renderer_wgpu` (wgpu 31, `VULKAN | GL` backends). Windows renders through `gpui_renderer_d3d11`, which is on by default.

A trial `cargo check --workspace --all-targets` against 0.3.0, in a scratch worktree on Rust 1.100.0, gives these results:

- On Rust 1.99.1, `gpui-macros` 0.3.0 fails to compile. It calls `str::trim_prefix`, which 1.99 lacks, and the gpui repo pins 1.100.0.
- On 1.100.0, `brindle-ui` alone has 46 errors (52 counting its test target). The check stops there, so `brindle`'s count is still unknown. The errors fall into these API changes:
  - About 30 methods take a new argument, mostly one that now also takes `cx` or `window`: focus, element-state and `on_click`-style calls in `prompt_input`, `alert`, `confirmation`, `sheet`, and others.
  - `IntoElement` now has a blanket implementation, which conflicts with Brindle's own implementations on custom elements (11 sites: `ThemeScope`, `RemScope`, `Anchored`, `TextAreaElement`, and others).
  - `ClickEvent` gains a `Touch` variant, which exhaustive matches must handle.
  - `ScrollEvent` gains a `source` field.
  - `ElementId` children move from `Box` to `Arc`.
  - A scroll offset is now a `Point` rather than a `Size`.
  - A type in `icon.rs` lost its generic parameter.
  - An action callback in `actions.rs` now has a `'static` bound.
- License: every new `gpui_*` crate is Apache-2.0. Brindle's MIT OR Apache-2.0 is unaffected.

## Goals / Non-Goals

**Goals:**
- Brindle builds, tests, and runs on gpui 0.3.0 on Linux and Windows 11, with every existing spec still met.
- The gpui README's `calloop` and `khronos-egl` patches are in force, and the architecture rules and their test say so.

**Non-Goals:**
- Adopting new 0.3.0 features: AccessKit, touch handling beyond treating a touch click as a click, the windowing-mode switch, or hot reload.
- Turning on gpui's `screen-capture` or `inspector` features.
- The macOS port. `gpui_platform` makes it easier, but it stays with `port-to-macos`.

## Decisions

### D1. Start the app through `gpui_platform`, with no new `cfg`
`gpui_platform::application()` and `gpui_platform::headless()` replace `Application::new()` (`src/main.rs`, `ui/examples/gallery.rs`) and `Application::headless()` (`src/settings.rs`). `gpui_platform` does the platform selection itself, so Brindle gains no `cfg` (`ports R4`).

The alternative was `Application::with_platform(gpui_platform_linux::…)` per platform. That would add a platform `cfg` to `main.rs` for no gain.

### D2. Port to the 0.3.0 API mechanically, `brindle-ui` first
These are compile-driven changes with no change in behaviour.

- **`IntoElement` conflicts:** delete Brindle's own `IntoElement` implementation where the new blanket one covers the type.
- **`ClickEvent::Touch`:** handle it in the same arm as a mouse click, written as an explicit variant arm, not `_ =>` (`railway R3` covers Brindle's own enums only, but an explicit arm keeps the next variant a compile error).
- **New `cx` or `window` arguments:** pass what the caller already holds.

Order: `brindle-ui` (it depends on `gpui` alone), then `brindle`, then tests and examples. `brindle-ui`'s gallery example compiles in the `brindle-ui` step.

### D3. Patches: allow exactly the two README entries, in the root manifest
`ports R3` forbids any `[patch]`, and `no_dependency_is_patched_or_replaced` enforces that. The rule changes to allow a closed list:

- `calloop` and `khronos-egl`, in the root `Cargo.toml`'s `[patch.crates-io]` only.
- Each from the `zed-industries` fork named in the gpui README, pinned with `rev`.

The test changes from "no patch" to "exactly these patches, each with a `rev`". Each patch is removed when gpui's README drops it, or when a crates.io release gpui can use contains the fix. The rule says so.

Alternatives:
- Vendoring the forks was rejected, as it was for the dependency warnings.
- Leaving the patches out would keep the starvation and panic bugs.
- Patching only on Linux is impossible, because Cargo patches aren't per target. Neither crate is compiled on Windows, so the patches are inert there.

### D4. `brindle-ui` may name `gpui_platform` as a dev-dependency
The gallery example (`ui/examples/gallery.rs`) needs a platform to open a window, and `ports R2`/`R3` limit `brindle-ui` to `gpui` and `log`, counting dev-dependencies.

- The `ui` row of `ALLOWED` gains `gpui_platform`, for `[dev-dependencies]` only.
- The test checks that `gpui_platform` never appears in `[dependencies]`.
- `R2` reads: "`gpui` alone, and `gpui_platform` for its examples".

Moving the gallery into `brindle` was the alternative. It was rejected because the gallery is `brindle-ui`'s own showcase.

### D5. Toolchain to 1.100.0
`rust-toolchain.toml` moves from 1.99.1 to 1.100.0, the version the gpui repo pins. CI reads the same file. Clippy on 1.100 may add lints; fix them in the change, not with allows.

### D6. Reseed `Cargo.lock` from gpui 0.3.0's lockfile
This repeats how 0.2.2 was adopted:

- Start from the `Cargo.lock` shipped in the `gpui` 0.3.0 crate, then let Cargo add Brindle's own dependencies with the smallest resolution (`cargo update -p` for each new crate, never a broad `cargo update`).
- Afterwards, check that the `libc` and `xattr` combination still builds.
- Update AGENTS.md's `Cargo.lock` note to name 0.3.0.

### D7. Build profile and the dependency-warning note
- **`opt-level = 2` for dependencies:** keep it, because wgpu and the text stack are also slow when unoptimized. Re-word the reason in `Cargo.toml` and AGENTS.md: it no longer names Blade.
- **The "one build warning" note in AGENTS.md:** re-check it after the bump. `stacksafe` 1.0 may drop `proc-macro-error2`, and `oo7` is no longer a direct `gpui` dependency. The note is rewritten to match the warnings that remain, or removed.

### Layers
- Everything here is shell or build configuration, so no pure code changes (`fcis`).
- No wire, config key or state file changes, so `process R4`–`R6` don't apply.
- No new types or outcome enums.
- The one new failure mode is that neither Vulkan nor GL is available on Linux. GPUI reports it at startup as before. It is no different in kind from 0.2.2's "no Vulkan" failure.

### Design system
Nothing a person sees changes: the same components draw the same chrome. No design table is needed.

## Risks / Trade-offs

- **[`brindle`'s error count is still unknown]:** the trial check stopped at `brindle-ui`. → Port `brindle-ui` first, then re-run the check before estimating the app's work. The tasks don't assume a size.
- **[The wgpu renderer may draw text or colours slightly differently]:** for example, the gamma and contrast settings in `GPUI_FONTS_*`. → The pixel-sampling e2e cases and `ui_tokens_are_legible_for_every_builtin` catch regressions. The perf suite is re-run and its baseline noted.
- **[Headless CI under lavapipe through wgpu]:** wgpu may pick Mesa's GL backend over lavapipe, or the reverse. → Run the e2e suite under `scripts/with-xvfb` locally and in CI. Pin the choice through `scripts/with-xvfb`'s ICD setup if the two disagree.
- **[Git dependencies]:** CI and release builds fetch the forks from GitHub. → Pin with `rev`. Cargo caches git dependencies like crates. A Dependabot run doesn't move `rev`.
- **[Windows]:** the platform crate changed under Brindle's ConPTY, DPI and quit paths (`docs/reference/windows.md`). → The Windows e2e cases run on the Windows peer before merge.
- **[1.100 clippy lints]:** possible new warnings. → Fixed in the change.

## Migration Plan

This is one PR. Rollback is a revert of the squash commit, which restores 0.2.2, the 1.99.1 pin and the old lockfile together. Users see no change in configuration or state.

## Implementation notes

Found while applying the change, beyond D1–D7:

- **Platform features:** `gpui_platform` depends on `gpui_platform_linux` with its default features off, so Brindle and the gallery turn on `wayland` and `x11`. Without them Linux has no windows and a no-op text system, which only the headless font test noticed.
- **Fontconfig:** gpui 0.3.0's font-kit links fontconfig at build time. Brindle names `yeslogic-fontconfig-sys` with `dlopen` to keep it a run-time library, as 0.2.2 did.
- **Asynchronous windows:** `App::open_window` returns a task. Startup and the gallery await it before they use the window.
- **Keys without an app:** `Keystroke::parse` takes `&'static str`, and parsing a runtime string needs the OS. `actions::host_os()` reads `std::env::consts::OS`, so no platform `cfg` is added (`ports R4`).
- **Rust 1.100's test layout:** a unit test's executable moved from `target/<profile>/deps` to `target/<profile>/build/<package>/<hash>/out`. The lookups of the built helpers, their dep-info, `target/tmp` and the remote agent's copies beside the exe follow both layouts.
- **Lockfile:** reseeded from the gpui repository's v0.3.0 lockfile (`xattr` has left the graph, so D6's `libc` concern no longer applies), with `chrono`, `home`, `signal-hook` and `unicase` kept at Brindle's versions and `wayland-protocols` moved to gpui's 0.32.
- **Behaviour changes seen in tests:** a window's root now stretches to the window, `SharedString` stores short strings inline, and a test press hovers from its position. Each test that relied on the old behaviour says so where it changed.
- **The dependency warning (D7):** `proc-macro-error2` has left the graph and `num-bigint-dig` is 0.9.1, so AGENTS.md's note is removed.
- **Lifted limits:** several `brindle-ui` gaps that cited a gpui 0.2.2 limit are lifted in 0.3.0 (accessibility, nested deferred draws, the text measure, the tooltip delay, the pointer hook's blocker). The docs now say so. Adopting any of them is a change of its own.
- **Subpixel text on Linux:** gpui 0.3.0 draws text with subpixel antialiasing on Linux, where 0.2.2 drew greyscale. It follows the RGB or BGR order from `Xft.rgba` or the Wayland output, but ignores fontconfig's `rgba=none`, a display that reports no layout, and HiDPI. The user chose to keep gpui's default and revisit it if it causes trouble. The e2e pixel checks that relied on greyscale edges now test filled cells (`expect_no_fill`) and text colour (`expect_ink`) instead.
- **Issue #215, fixed here:** a launch's or typed early prompt handed over while the agent starts could reach the core after the agent asked for a login, and the core's "needs a login" refusal made it a draft, against `agent-zones`' "A launch's first prompt". gpui 0.3's timing made `remote-agent-login-terminal` hit this race every time. The client now treats that refusal as it treats an older core's "isn't ready": the prompt is held through the login, shown as queued, and handed again once the agent is ready. If the zone can't run the login, it becomes the draft, as it would at the start. The core is unchanged.
- **X11 latency (task 4.4):** gpui 0.2.2's Blade renderer presented with Mailbox, falling back to FIFO-relaxed or Immediate. gpui 0.3.0's X11 window leaves wgpu's present mode unset, so it gets FIFO and waits for vblank, while Wayland asks for Mailbox. Under Xvfb, `latency-shell`'s p50 key-to-paint went from 0.7 ms to 9.1 ms, and its p50 key-to-frame from 8.7 ms to 24.5 ms. Streaming, attach, tool and start times stay within 2%. Brindle can't choose the present mode. The user accepted the X11 degradation, with no patch and no upstream issue. Throughput wasn't measured on either version: vtebench doesn't build inside Brindle's workspace, which was already true before this change.
