# Design: `arch-session-plumbing`

## Context

`src/terminal/` currently mixes the alacritty `Terminal` grid model with session plumbing used outside terminals:
- `src/remote/` references `terminal::{child_env, GridSize, tab_note}`, `terminal::cmdline::merge_environment`, `terminal::shell_integration::PathStyle`, and (in tests) `terminal::SINK_PANIC`, creating an upward dependency from the server client band onto the sessions band.
- `src/agent/` references `terminal::events`, `terminal::pace`, `terminal::links`, `terminal::merged_env`, `terminal::SINK_PANIC`, `terminal::TerminalEvent`, `terminal::process::LOCAL_ENV_IGNORES_CASE`, and `terminal::status::State` even though agent zones run no terminal grid.

## Goals / Non-Goals

**Goals:**
- Remove all production and test dependencies from `src/remote/` and `src/agent/` onto `src/terminal/`.
- Extract shared session plumbing into focused top-level modules (`session_env/`, `grid_size.rs`, `tab_note.rs`, `zone_feed/`, `links.rs`) placed below `terminal/` and `agent/`.
- Route shared `brindle-term-core` types (`PathStyle`, `status::State`) directly rather than through `terminal::` re-exports in lower layers.
- Keep zero behavior, wire, config, or persisted state changes.

**Non-Goals:**
- Renaming `src/remote/` internals (handled by `arch-remote-module-names`).
- Changing `brindle-remote-protocol` boundaries (handled by `arch-wire-types-boundary`).
- Adding the automated module-ordering test rule (`arch-module-order`).

## Decisions

1. **Session environment in `src/session_env/` (`mod.rs` pure + `platform.rs` seam):**
   - Move `LOCAL_ENV_IGNORES_CASE` from `src/terminal/process.rs` into `src/session_env/platform.rs`, registered in `SEAMS` so platform `cfg(windows)` / `cfg(not(windows))` gates stay in their own seam.
   - Move `merge_environment`, `child_env`, and `merged_env` (plus their unit tests) into `src/session_env/mod.rs` as a whole pure module registered in `PURE_MODULES`.
   - Keep `server_env` in `src/terminal/mod.rs` delegating to `session_env::merged_env`, `session_env::child_env`, and `session_env::LOCAL_ENV_IGNORES_CASE`.

2. **`GridSize` and `tab_note` as dedicated top-level pure modules:**
   - Move `GridSize` into `src/grid_size.rs` (re-exported in `src/terminal/mod.rs` for terminal callers) and rewire `src/remote/` to import `crate::grid_size::GridSize`.
   - Move `src/terminal/tab_note.rs` to `src/tab_note.rs` and update all `terminal/` and `remote/` callers.
   - Update `src/remote/host.rs` to import `brindle_term_core::shell_integration::PathStyle` directly.

3. **Shared zone feed in `src/zone_feed/` (`mod.rs`, `events.rs`, `pace.rs`):**
   - Move `SINK_PANIC` into `src/zone_feed/mod.rs` alongside `pub enum ZoneEvent { TitleChanged, Status(Option<crate::notify::osc::Notice>) }`.
   - Move the pure `EventGate`, `EVENT_MARKS`, `Kind`, `Merge`, `Admit`, `Recovered`, and `EventGate` unit tests into `src/zone_feed/events.rs` (registered in `PURE_MODULES`). Expose `put_title` and `put_clipboard` on `EventGate` for terminal event passing. Keep `kind_of` and a free `pass(&mut EventGate, ChannelEvent)` in `src/terminal/events.rs`.
   - Move `src/terminal/pace.rs` to `src/zone_feed/pace.rs`.
   - Have `Agent` emit `ZoneEvent`; map `ZoneEvent` to `TerminalEvent` in `ZoneTreeView`'s subscription.

4. **Links in `src/links.rs` and direct `brindle_term_core` imports:**
   - Move `src/terminal/links.rs` to `src/links.rs`, importing `brindle_term_core::shell_integration::{PathStyle, is_absolute_path}` directly, and update `SEAMS` and `docs/architecture/ports-and-adapters.md`.
   - Have `src/agent/` import `brindle_term_core::status::State` directly.

## Risks / Trade-offs

- **`ports R4` and `fcis R7` checks:** `src/session_env/mod.rs` must contain zero platform `cfg` attributes; keeping `LOCAL_ENV_IGNORES_CASE` isolated in `src/session_env/platform.rs` (in `SEAMS`) preserves neutral testing on all hosts.
- **`src/terminal/mod.rs` stays in `R4_EXCEPTION`:** Other platform-gated fields and arms remain in `src/terminal/mod.rs`, so `every_excepted_file_still_has_a_platform_cfg` continues to pass.
