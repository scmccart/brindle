# AGENTS.md

Guidance for coding agents working in this repository. Keep edits disciplined, and read the path-scoped layer rules under `.agents/rules/` before touching a crate or a directory they cover.

Brindle is a GPU-accelerated terminal emulator for Linux and Windows 11, in Rust. It is built on GPUI 0.3.0 (Zed's toolkit, from github.com/zed-industries/gpui and crates.io) and `alacritty_terminal` 0.26, with tabs, split zones, profiles, agent zones and remote sessions (`brindle-remote`). tmux is an ordinary program to it. See README.md for user-facing behaviour and keybindings.

## Build and test

Build dependencies are the system packages listed in README.md. Wayland, fontconfig, Vulkan and EGL are dlopen'd at runtime, so they have no `-dev` packages. Rust is pinned to 1.100.0 (`rust-toolchain.toml`), which GPUI 0.3.0 needs; from 1.100, cargo puts a unit test's executable in `target/<profile>/build/<package>/<hash>/out`, not `deps`.

```sh
cargo build                                                 # deps built at opt-level 2 (wgpu and the text stack are too slow unoptimized)
cargo build --release                                       # stripped, thin LTO
cargo test --workspace                                      # all unit tests, the remote agent's and the architecture test (no GUI)
cargo test -p brindle --test architecture                   # the architecture test alone
cargo clippy --locked --workspace --all-targets -- -D warnings  # what CI's clippy job runs
cargo test -p brindle terminal::keys                        # one module
cargo test -p brindle ui_tokens_are_legible_for_every_builtin   # one test
cargo test -p brindle-remote-agent --bin brindle-fake-acp-agent # the scripted test ACP agent's parser
```

- **`Cargo.lock` was seeded from the gpui repository's v0.3.0 lockfile.** Do not regenerate it, and avoid broad `cargo update`: keep transitive versions at gpui's, and add a new dependency with `cargo update -p` for it alone. The two `[patch.crates-io]` entries (`calloop`, `khronos-egl`) are the Linux fixes gpui's README lists, pinned to its revs; each goes when the README drops it (`ports R3`).
- **gpui's crates:** `gpui` is the framework, and `gpui_platform` picks the platform (`application()`, `headless()`); its `wayland` and `x11` features must stay on, or Linux has no windows and no fonts. Linux renders through `gpui_renderer_wgpu` (Vulkan, else OpenGL ES), Windows through `gpui_renderer_d3d11`. `yeslogic-fontconfig-sys` is named only to turn on `dlopen`.
- The GPUI and alacritty sources to read for API questions are in `~/.cargo/registry/src/index.crates.io-*/gpui-0.3.0` (and its `gpui_platform*` and `gpui_renderer_*` crates beside it) and `.../alacritty_terminal-0.26.0`.
- Zed's `terminal`/`terminal_view` crates are GPL-3.0. Use them only to learn the API shape and never copy code from them: Brindle is MIT OR Apache-2.0.
- `.gitattributes` keeps every text file LF, because `include_str!` embeds assets and shell scripts. Re-run `scripts/render-icons.sh` after changing `assets/brindle.svg` or the tray's glyphs in `assets/tray/`.
- **Opt-in suites** (`harness = false`, skipped by plain `cargo test`):
  - the e2e GUI suite, `BRINDLE_E2E=1 cargo test --test e2e`, run headless on Linux under `scripts/with-xvfb`: [`docs/reference/e2e.md`](docs/reference/e2e.md);
  - the performance suite, `BRINDLE_PERF=1 cargo test --test perf`, after `cargo build --release`: [`docs/reference/perf.md`](docs/reference/perf.md);
  - the comparison of divided commands with real shells, `BRINDLE_REAL_SHELLS=1 cargo test -p brindle-rules --test real_shells`, which starts bash, dash, zsh, and pwsh, and says at the end which it compared and which are missing;
  - the Docker and SSH transport test, `BRINDLE_REMOTE_DOCKER_TEST=1 cargo test -p brindle --locked server::transport`: [`docs/reference/e2e.md`](docs/reference/e2e.md), "Docker transport test".
- `brindle-fake-acp-agent` is a test binary that nothing packages: [`docs/reference/e2e.md`](docs/reference/e2e.md), "The fake ACP agent".

## Verifying GUI behaviour

- **Never inject synthetic input (XTest, xdotool)** on the user's desktop: it goes to their focused window, not Brindle. Opening a window can also steal focus while the user is typing, so ask before GUI runs on Linux `:0` or a Windows desktop unless they've said they're away. Runs under `scripts/with-xvfb` open no windows on the desktop and need no asking.
- Use Brindle's debug hooks instead (`--send`, `--action`, `--key`, the pointer steps `--hover`, `--click`, `--double-click`, `--press` and `--release` on a cell or a named element `@NAME`, `--wait-for`, `--wait-for-dump`, `--dump-screen-after`, `--dump-when`, `BRINDLE_NOTIFY_LOG`): [`docs/reference/debug-hooks.md`](docs/reference/debug-hooks.md) has every option and the full dump format.
- A GUI check that should repeat is never a one-off script: it is a view or `Workspace` test in a GPUI test window when such a window can show the behaviour (focus, keys, menus, palettes, the model behind what is drawn), and an e2e case when only the launched app shows it (`testing R13`). What no test or case can reach (real keys, a real pointer, IME, other applications) goes on the manual list, [`docs/manual-checks/README.md`](docs/manual-checks/README.md), handed to the user with `scripts/run-throwaway.sh` or `.ps1`.

## Windows

The Windows build, its e2e cases and the pitfalls found on the way (pacing main-thread wakes, quit work outside `Drop`, DPI-unaware probes, `Path` on Windows paths, `--send` and backslashes) are in [`docs/reference/windows.md`](docs/reference/windows.md). Read it before changing Windows code or a Windows case.

## Commits and PRs

Commits follow Conventional Commits, checked by commitlint (`commitlint.config.mjs`):
- Subject is `type(scope)!: subject`. Types: `feat`, `fix`, `docs`, `test`, `ci`, `build`, `refactor`, `perf`, `style`, `chore`, `revert`.
- Scopes are lower-case and name the area: `e2e`, `settings`, `shell-integration`, `deps`.
- The subject starts lowercase, except for an acronym (`docs: README, …`), so not with "Windows" or "PowerShell". Headers are at most 100 characters.
- `!` marks a breaking change (a changed key, config or default).
- OpenSpec propose, archive and check-off commits are `docs(openspec): …`. Merges keep `Merge …`, which the linter skips.
- `git config core.hooksPath scripts/hooks` runs `scripts/lint-commits --edit` as a `commit-msg` hook. `scripts/lint-commits` alone checks the commits not on `origin/main`; `scripts/lint-commits BASE` checks `BASE..HEAD`; `scripts/lint-commits --title TITLE` checks a PR title.
- A wrapped body line that starts with `word: ` (such as `id-token: write`) reads as a trailer, and commitlint rejects it (`footer-leading-blank`). Reword it so the line doesn't start that way.
- Fix a pushed commit with a new commit, not an amend: force-pushes are not allowed, and the squash merge discards the branch's commits anyway.
- After `gh pr create`, wait for the checks with `scripts/pr-wait <n>` (in the background) and report them; the task isn't done while they run. It stops at the first failed check or the moment GitHub marks the PR conflicting, so a fix starts without waiting for the rest of CI; `--merge` squash-merges on green, for when the user has handed merging over.
- Wait for anything else with Monitor and an until-loop. The harness blocks `sleep N; <command>`.
- With several PRs open, land code PRs one at a time: merge `origin/main` into the next one only after the previous lands, then push, so each CI run tests what will merge. Docs-only PRs (which CI's `paths-ignore` skips) can go in parallel. When a stacked branch's base is squash-merged, move it with `git rebase --onto origin/main <old base tip>`. Name an unrelated failure's test and message, and rerun it only with the user's go-ahead. The user merges.
- PRs are squash-merged, so the PR title becomes the commit on `main` with ` (#NN)` appended. Titles follow the same rules, and are at most 93 characters to leave room for the suffix. The squash commit's body is empty (the repository's squash default is the PR title alone), so the title is what release-please sees: mark a breaking change there with `!`.
- `scripts/lint-commits` runs commitlint through `npx` (Node ≥ 22.12), with `COMMITLINT_VERSION` pinned in the script and moved by hand. To vet a bump, run `scripts/lint-commits 7157fba` (the root commit) over the whole history.

CI, release-please and Dependabot are described in [`docs/reference/ci.md`](docs/reference/ci.md).

## Architecture rules

`docs/architecture/` holds the normative rules, which review cites by short name and number (`fcis R2`, `process R5`). Its `README.md` has the dependency rule, a "read by layer" table and the exceptions in force. Read the **Rules** section of the docs for the layer you are changing before any non-trivial change. The "Architecture" section below describes how the code works today; those docs say what a change must keep true.

Dependency rule: `brindle` (`src/`) and `brindle-remote-agent` (`remote-agent/`) → `brindle-ui`, `brindle-term-core`, `brindle-remote-protocol`, `brindle-transcript`, `brindle-rules` (which alone names `jaq-core`, for its parser), `brindle-pictures` (which alone names `image`; the helper takes it on Linux only, never names `brindle-ui`, and alone names `agent-client-protocol-schema`, in `src/acp/` only). The two binaries never reference each other, the shared crates never reference each other, and each crate below the app has a closed dependency list (`ports R1`–`R3`). `tests/architecture.rs` checks this and a few source rules as part of plain `cargo test`. When it fails, change the code, or change the rule in its doc and the test in the same commit; never loosen the test alone.

- `functional-core-imperative-shell.md` (`fcis`): decisions are pure functions and GPUI-free models; entities, threads and loops only gather, call and apply.
- `railway-oriented-programming.md` (`railway`): expected failures are values, shown on the tab or endpoint that failed; decoders never panic.
- `illegal-states-unrepresentable.md` (`types`): closed enums, stable identities, units kept apart, parsing at the boundary.
- `ports-and-adapters.md` (`ports`): the crate boundaries, and one seam per platform concern.
- `process-architecture.md` (`process`): holder and core, versioned protocols, readiness loops, upgrades, the UI thread.
- `testing-architecture.md` (`testing`): which layer a test belongs in, hermetic runs, how flakes are fixed.
- `design-system.md` (`design`): everything a person sees follows the pinned shadcn/ui reference (`ui/README.md`, "Reference"); views compose `brindle-ui` components and set no styling; a part with no counterpart is a gap the user answers before it is built.

The rules broken most often:
- A decision written inside a view, a thread or a loop handler, or pure code that reads the clock or the environment (`fcis R1`–`R3`). Put it in a pure function or model that takes `now` and the values as arguments, with unit tests in the same file.
- A `cfg(windows)`, `cfg(unix)` or `cfg(target_os)` outside the seam that owns the concern, or a platform type in the server core or holder (`ports R4`, `R5`). `tests/architecture.rs` (`platform_cfgs_stay_in_their_seams`) rejects such a `cfg` in production code outside the seams and the files on `docs/architecture/README.md`'s `ports R4` row; test code may pair platforms.
- An upward module reference across bands (`ports R15`: checked by `app_modules_stay_in_their_bands` and `helper_modules_stay_in_their_bands` in `tests/architecture.rs`) or a wire message envelope outside `src/server/client` (`types R9`: checked by `only_the_server_client_names_wire_envelopes`).
- A wire change that isn't additive, or a new message without a new negotiated version and transcript tests (`process R4`–`R6`).
- A `_ =>` arm on one of Brindle's own enums, or a panic on bytes from outside the process (`railway R3`, `R5`).
- Work on the UI thread, or IO in `render` or `prepaint` (`process R13`, `R14`); quit-time cleanup in a `Drop` rather than `Workspace::quit` (`process R16`).
- A sleep, retry or longer timeout to make a test pass, or a GUI check as a one-off script (`testing R9`, `R13`). `tests/architecture.rs` rejects `std::thread::sleep` in `remote-agent/tests/**` (outside `support/wait.rs`) and `tests/e2e/cases/**`, and a process-wide `set_var` or `remove_var` in any test (`testing R7`, `ports R10`); a sleep in a `src/` unit test is review's.

`.agents/rules/` holds a short path-scoped reminder per layer or area. Each file's frontmatter carries the keys the tools that read it expect (`paths`, and `trigger`, `globs` and `description`); keep the two path lists equal. A fact this file repeats changes there in the same commit. `openspec/config.yaml` carries the design and task rules that follow from these docs. Check a diff or a design against them with an architecture review before merging.

## Architecture

Data flows **terminal server session → `Terminal` (model) → `TerminalView` (input) → `TerminalElement` (paint)**, with `Workspace` owning the tabs of one window.

`docs/c4/` holds the C4 diagrams (context, containers, components, deployment, dynamic). `docs/code-map.md` describes how each area works today: read its entry before changing that area, and update it in the same change. Its entries, in order: `terminal/` (backends, program status, links, parsing and shell integration, the notice line, Windows programs, the event channel and pacing), `server/` and the relay, the terminal server (directories, pipes and access, detached starts, per-build copies, the platform layer, holder, ConPTY, core, protocols, checkpoints and replay, upgrades, management, relay, tests), Brindle's client (reattach, sessions palette), `terminal_view.rs`/`terminal_element.rs`, grid geometry, `workspace.rs` (models, zones, tab strip), `instance.rs`, `settings.rs` (config line, transient notices, the settings dialog and its sections), `theme.rs`, `find_bar.rs`, `notify/`, `desktop.rs`, `actions.rs`, `picker.rs`, `brindle-rules`, `brindle-ui` and `text_input.rs`.

GPUI 0.3.0 doesn't cache views by default (`Entity::cached` is opt-in), so any `cx.notify()` re-renders the whole window. Keep I/O, allocation-heavy work and lock contention out of `render` and `prepaint`.

## Reference

- [`docs/reference/debug-hooks.md`](docs/reference/debug-hooks.md): the debug options and the `--dump-screen-after` format.
- [`docs/reference/e2e.md`](docs/reference/e2e.md): the e2e harness, its variables and remote cases, the fake ACP agent and the Docker transport test.
- [`docs/reference/perf.md`](docs/reference/perf.md): the performance suite's cases and runs.
- [`docs/reference/ci.md`](docs/reference/ci.md): every CI job, the release workflow, pins and Dependabot.
- [`docs/reference/windows.md`](docs/reference/windows.md): building and testing on Windows, and its pitfalls.
- [`docs/manual-checks/README.md`](docs/manual-checks/README.md): the checks only a person can make, and the throwaway scripts.

## Specs

Behaviour is specified with OpenSpec:
- Main specs: `openspec/specs/<capability>/spec.md`.
- History and design rationale: `openspec/changes/archive/`.

Read the relevant spec before changing behaviour, and propose spec changes through an OpenSpec change with the `openspec` CLI.
