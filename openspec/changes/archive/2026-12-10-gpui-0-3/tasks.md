# Tasks

## 1. Shared contracts: toolchain, dependencies, rules

- [x] 1.1 Move `rust-toolchain.toml` from 1.99.1 to 1.100.0. Done when `rustc --version` in the repo reports 1.100.0.
- [x] 1.2 Bump `gpui` to 0.3.0 in `Cargo.toml` and `ui/Cargo.toml` (normal and dev entries). Add `gpui_platform = "0.3.0"` to `brindle`'s dependencies and to `brindle-ui`'s `[dev-dependencies]` (D1, D4). Done when `cargo metadata` resolves.
- [x] 1.3 Reseed `Cargo.lock` from the `gpui` 0.3.0 crate's own lockfile, then add Brindle's dependencies with `cargo update -p` for each, with no broad `cargo update` (D6). Done when `cargo build --locked` resolves and `xattr` builds.
- [x] 1.4 Add `[patch.crates-io]` to the root `Cargo.toml`: `calloop` and `khronos-egl` from the `zed-industries` forks at the `rev`s in the gpui README, with a comment naming the README and the bug each fixes (D3). Done when `cargo tree -i calloop --target all` shows the git source, and Cargo reports no unused patch.
- [x] 1.5 Amend `docs/architecture/ports-and-adapters.md` `R2`/`R3` and its enforcement list. R3 gets the closed patch list and its end condition; R2 gets `gpui_platform` as `brindle-ui`'s dev-only dependency. Update the `ui` row's wording in `.agents/rules/` if it repeats R2/R3 (D3, D4).
- [x] 1.6 Change `tests/architecture.rs` in the same commit as 1.5:
  - `no_dependency_is_patched_or_replaced` becomes "exactly `calloop` and `khronos-egl`, in the root manifest, each with a `rev`", with its reader test `a_patch_or_replacement_is_found` extended to a third patch and to a missing `rev`.
  - `ALLOWED`'s `ui` row admits `gpui_platform` in `[dev-dependencies]` only, with a test that rejects it under `[dependencies]`.
  - Done when `cargo test -p brindle --test architecture` passes.

## 2. Port `brindle-ui` to the 0.3.0 API

- [x] 2.1 Remove Brindle's `IntoElement` implementations that conflict with 0.3.0's blanket one (`ThemeScope`, `RemScope`, `Anchored`, `TextAreaElement`, the `theme_scope` test `Probe`, and the rest the compiler names).
- [x] 2.2 Pass the new `window`/`cx` arguments at the call sites that now take one (`prompt_input`, `alert`, `breadcrumb`, `chain_of_thought`, `code_block`, `confirmation`, `radio_group`, `sheet`, `suggestion`, `focus_scope`, `text_input`, `text_area`, `response`, and the others).
- [x] 2.3 Handle `ClickEvent::Touch` as a click in explicit arms (`checkbox` and any other exhaustive match). Fill `ScrollEvent::source` in `message_scroller`. Move `plan`'s `ElementId` children to `Arc`. Read the scroll offset as a `Point`. Fix `icon.rs`'s generic. Give `actions.rs`'s callback a `'static` key.
- [x] 2.4 Start `ui/examples/gallery.rs` with `gpui_platform::application()`.
- [x] 2.5 Done for this group: `cargo test -p brindle-ui` passes, and `cargo build -p brindle-ui --examples` builds.

## 3. Port `brindle` to the 0.3.0 API

- [x] 3.1 Start the app with `gpui_platform::application()` in `src/main.rs`, and the headless settings run with `gpui_platform::headless()` in `src/settings.rs`, adding no platform `cfg` (D1). Done when `platform_cfgs_stay_in_their_seams` passes.
- [x] 3.2 Fix the remaining compile errors in `src/` by the same mechanical rules as group 2. Done when `cargo build` succeeds with no Brindle warnings.
- [x] 3.3 Port the GPUI test windows (view and `Workspace` tests using `TestAppContext`) to the 0.3.0 test API. Done when `cargo test --workspace` passes.
- [x] 3.4 Run `cargo clippy --locked --workspace --all-targets -- -D warnings` on 1.100.0 and fix any new lints at their sites, with no new allows (D5).

## 4. End-to-end, platforms, and performance

- [x] 4.1 Run the e2e suite on Linux headless: `systemd-run --user --scope scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e`. Done when every case passes, including the pixel-sampling ones, rendered through wgpu on lavapipe.
- [x] 4.2 Add an e2e case for the spec's "Linux without Vulkan" scenario. It launches with `VK_ICD_FILENAMES` naming no driver, so wgpu falls back to GL on Mesa, then checks through `--dump-screen-after` that the window opens and the grid draws. Add the Mesa EGL package to `scripts/with-xvfb`'s needs and to CI's e2e job if it is missing. Done when the case passes locally and in CI.
- [x] 4.3 Hand the Windows build and Windows e2e cases to the brindle Windows session (ConPTY, DPI, and quit paths on `gpui_platform_windows` and D3D11). Done when that session reports them green.
- [x] 4.4 Run the perf suite (`cargo build --release`, then `BRINDLE_PERF=1 cargo test --test perf`) and record the numbers against 0.2.2's in the PR description. A regression over the suite's own thresholds blocks the change.

## 5. Docs

- [x] 5.1 Update the docs that name the renderer or the old version:
  - README: "Vulkan renderer on Linux" becomes Vulkan with GL fallback, plus any runtime-library note EGL needs.
  - AGENTS.md: GPUI 0.3.0 and its repo, the source paths for API questions, the `Cargo.lock` seeding note, the opt-level reason, and the dependency-warning note re-checked against the new build output (D7).
  - The `Cargo.toml` opt-level comment.
  - `docs/code-map.md`, wherever it names `Application::new` or Blade.
  - Done when `grep -rn -i 'blade\|0\.2\.2' README.md AGENTS.md docs Cargo.toml` finds only history.
- [x] 5.2 Manual check for `docs/manual-checks/README.md`: on the user's real Wayland desktop through `scripts/run-throwaway.sh`, typing, IME composition (IBus ctrl-shift-u e9 space → é), scrolling, and resizing feel unchanged.

## Workflow follow-up

- Archive the change in the implementation PR (`docs(openspec): archive gpui-0-3`), syncing the `terminal-rendering` delta.
- PR title: `build(deps): move to gpui 0.3.0 and Rust 1.100`.
