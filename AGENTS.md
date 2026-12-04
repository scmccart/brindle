# AGENTS.md

Guidance for coding agents working in this repository. Keep edits disciplined and check the layer rules under `.agents/rules/` before touching a crate.

Brindle is a GPU-accelerated terminal emulator for Linux and Windows 11 written in Rust on GPUI 0.2.2 and `alacritty_terminal` 0.26, with tabs, split zones, profiles, and remote sessions (`brindle-remote`). It is dual-licensed MIT OR Apache-2.0: read Zed's GPL-3.0 `terminal`/`terminal_view` crates only for GPUI API shape and never copy code from them. GPUI and alacritty sources live under `~/.cargo/registry/src/index.crates.io-*/`.

## Build and test

```sh
cargo build                                                 # deps at opt-level 2
cargo build --release                                       # stripped, thin LTO
cargo test --workspace                                      # unit tests + architecture suite (no GUI)
cargo test -p brindle --test architecture                   # architectural & layering guards
cargo clippy --locked --workspace --all-targets -- -D warnings  # CI clippy check
cargo test -p brindle terminal::keys                        # one module
cargo test -p brindle-remote-agent --bin brindle-fake-acp-agent # scripted test ACP agent
```

- **`Cargo.lock` & dependencies:** Never regenerate `Cargo.lock` or run broad `cargo update` (a newer `libc` breaks `xattr`). Add dependencies carefully.
- **Expected dependency note:** Cargo prints a `future-incompat-report` note for `num-bigint-dig` and `proc-macro-error2` pulled in via `gpui 0.2.2`. Brindle's own code builds with zero warnings and `-D warnings` treats only compiler/clippy warnings as errors.
- **Opt-in suites (`harness = false`, skipped by plain `cargo test`):**
  - E2E GUI suite: `BRINDLE_E2E=1 cargo test --test e2e` (`-- --list`, `-- --self-test`, `-- --shard K/3`). On Linux, run under `scripts/with-xvfb` so windows don't open on `:0`.
  - Performance suite: `BRINDLE_PERF=1 cargo test --test perf` (`cargo build --release` first).
  - Real Docker/SSH transport tests: `BRINDLE_REMOTE_DOCKER_TEST=1 cargo test -p brindle --locked server::transport` (requires the musl helper at `target/x86_64-unknown-linux-musl/release/brindle-remote`).
- **Assets & line endings:** `.gitattributes` enforces LF everywhere (`include_str!` embeds shell scripts/assets). Re-run `scripts/render-icons.sh` if you change `assets/brindle.svg`.

## Windows, GPUI, and GUI verification

- **Ask before opening desktop windows** on Linux `:0` or Windows (`scripts/with-xvfb` avoids `:0` on Linux). **Never** inject synthetic OS input (`xdotool`, XTest); use Brindle's built-in CLI debug hooks (`--send`, `--action`, `--key`, `--wait-for`, `--dump-screen-after`).
- `--send` interprets `\t`, `\e`, `\r`, and `\n` as control bytes, so Windows paths inside `--send` steps use `/`.
- Never use `std::path::Path` on Windows paths in cross-platform pure helpers (on Linux `Path` only splits on `/`).
- GPUI 0.2.2 does not cache views across `cx.notify()`, which re-renders the whole window: keep I/O, heavy allocations, and contended locking out of `render` and `prepaint` (`process R13`, `R14`).
- Pace repeated main-thread wakeups (`zone_feed/pace.rs`) so Windows still services `WM_PAINT` and `WM_QUIT`. Do quit-time cleanup explicitly in `Workspace::quit`, never in `Drop` (`process R16`).

## Commits and PRs

- Follow **Conventional Commits** (`commitlint.config.mjs`): `type(scope)!: subject` (`feat`, `fix`, `docs`, `test`, `ci`, `build`, `refactor`, `perf`, `style`, `chore`, `revert`).
- Subject must start lowercase (except acronyms like `README`), header <= 100 chars, PR titles <= 93 chars (room for squash ` (#NN)`).
- Avoid wrapped commit body lines starting with `word: ` (parsed as trailers by commitlint).
- OpenSpec commits use `docs(openspec): ...`. `scripts/lint-commits` checks branch commits and `--title` checks PR titles.
- Fix pushed commits with new commits rather than amending or force-pushing. After opening a PR, run `gh pr checks <n> --watch` and report results; the user merges.

## Architecture rules

Six workspace crates: `brindle` (`src/`) and `brindle-remote-agent` (`remote-agent/`) depend on the four shared crates (`brindle-ui`, `brindle-term-core`, `brindle-remote-protocol`, `brindle-transcript`), never on each other; the four shared crates never depend on each other (`ports R1`–`R3`). Only `brindle-remote-agent/src/acp/` names `agent-client-protocol-schema`.

Normative rule documents live in `docs/architecture/` (check `docs/architecture/README.md` for layer index and active exceptions):
- `functional-core-imperative-shell.md` (`fcis`): pure functions/models (`now` and values in, unit tests in same file `R8`), thin shells.
- `railway-oriented-programming.md` (`railway`): exhaustive matches (`R3`), typed failures rendered on tab/endpoint, non-panicking decoders (`R5`).
- `illegal-states-unrepresentable.md` (`types`): closed enums, stable IDs/keys, separate units, wire envelopes stopped at `src/server/client` (`R9`).
- `ports-and-adapters.md` (`ports`): closed crate dependencies, one platform seam per concern (`R4`/`R5`), strict top-down module bands (`R15`).
- `process-architecture.md` (`process`): holder/core split, additive versioned protocols (`R4`–`R7`), non-blocking UI thread (`R13`/`R14`), explicit quit (`R16`).
- `testing-architecture.md` (`testing`): unit vs e2e placement, no sleeps or `std::env::set_var` in tests (`R7`/`R9`), root-cause flake fixes.
- `design-system.md` (`design`): follow the pinned shadcn/ui reference; views compose components, never style; gaps go to the user first.

`cargo test -p brindle --test architecture` enforces crate deps, `fcis` pure modules, `ports R4`/`R15` (module bands & `core`/`holder` isolation), `types R9` (wire envelopes), `testing R7`/`R9`, and ACP version isolation. Never loosen `tests/architecture.rs` without fixing the code or updating the corresponding rule doc in the same commit.

## Code map, specs, and detailed reference

- **Architecture diagrams & map:** `docs/c4/` and `docs/code-map.md` (read the relevant entry before modifying an area and keep it updated in the same change).
- **Specs:** `openspec/specs/<capability>/spec.md`, archived rationale in `openspec/changes/archive/`, and workflow rules in `openspec/config.yaml`.
- **Path-scoped layer rules:** `.agents/rules/*.md` (activated automatically when working in each crate/directory).
- **Detailed catalog:** `CLAUDE.md` holds the full `--dump-screen-after` schema, complete CI/packaging/Windows job inventory, e2e/perf case catalogs, and manual check procedures.
