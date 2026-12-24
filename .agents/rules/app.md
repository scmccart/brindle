---
paths:
  - "src/**"
trigger: glob
globs: "src/**"
description: "Rules for the brindle app crate: GPUI shell, models, platform seams, module bands, and wire boundary."
---
# brindle: the app's shell, its models and its seams

You are editing the app crate: GPUI entities, the server's client, config, and the pure helpers and models they call. Read `docs/architecture/functional-core-imperative-shell.md` first; then `process-architecture.md` for `src/server/`, `src/terminal/`, `instance.rs`, `session.rs` and `config.rs`, and `illegal-states-unrepresentable.md` and `ports-and-adapters.md` for views, overlays and settings.

- A decision goes in a pure function or a GPUI-free model (`SessionsModel`, `FontsState`, `layout::group`, `pace::step`), with unit tests in the same file. The entity or thread only gathers, calls and applies (`fcis R1`, `R8`).
- Pure code takes `now` and environment values as arguments and reads nothing ambient (`fcis R2`, `R3`).
- Nothing on the UI thread waits, and `render` and `prepaint` do no IO, heavy allocation or contended locking (`process R13`, `R14`). Lock order: parser → term → marks.
- No `cfg(windows)`, `cfg(unix)` or `cfg(target_os)` in production code outside the module that owns that platform concern (`terminal/process.rs`, `session_env/platform.rs`, `links.rs`, `downloads.rs`, `primary.rs`, `notify/{dbus,toast,activation}.rs`, `server/client/{unix,windows,pipe}.rs`, `server/transport.rs`, `win.rs`, `desktop.rs`, `cursor.rs`, `agent/highlight/clock.rs`), except in the files on `docs/architecture/README.md`'s `ports R4` row, which only shrinks. A seam's own `#[cfg(…)] mod NAME;` and a lint-only `cfg_attr(…, allow(dead_code))` are allowed, and test code may pair platforms (`ports R4`).
- Exclusive states are one enum, matched without a `_ =>` arm; anything that assumes the program runs here sits inside `Host::Local` (`types R1`, `R2`, `R8`).
- Keep identities stable across a refresh or reconnect: endpoint + id + key for sessions, `RowKey` for rows, family names for fonts. Never an index (`types R3`).
- A failure becomes the tab's or endpoint's visible state, names the action and its cause, and isn't cached (`railway R6`, `R8`).
- What a quit must do is done in the quit path, never in a `Drop` (`process R16`).
- A change to a debug hook (`--send`, `--action`, `--key`, `--wait-for`, …) or to the `--dump-screen-after` format updates `docs/reference/debug-hooks.md` in the same change. Behaviour only real keys or a pointer can show adds a line to `docs/manual-checks/README.md`. Windows code follows `docs/reference/windows.md`'s pitfalls.
- Views compose `brindle-ui` components and set no colours, text sizes, borders, radii, opacity, padding or fonts (`design R5`, `docs/architecture/design-system.md`); a part with no component is one in `ui/`, following the pinned reference (shadcn/ui at https://ui.shadcn.com/docs/components and https://ui.shadcn.com/docs/ai-elements, source at `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`, Radix, Vega), or a gap the user answers first (`design R3`).

If the code is terminal state both sides need, it belongs in `term-core/`; a wire type, in `remote-protocol/`; a reusable component, in `ui/`. The app never depends on `brindle-remote-agent`.

- Keep dependencies within or down your module's band in `docs/architecture/ports-and-adapters.md` (`ports R15`); wire message envelopes stop at `src/server/client` (`types R9`).

Enforced by: `tests/architecture.rs` for the crate references, for module band order (`app_modules_stay_in_their_bands`), for the wire-envelope boundary (`only_the_server_client_names_wire_envelopes`), for platform `cfg`s (`platform_cfgs_stay_in_their_seams`), for the agent view's styling (`agent_views_compose_only`) and for the whole pure modules in `fcis`'s first table, which read no clock, environment, file, process, thread or mutable static (`the_pure_modules_read_nothing_ambient`; a new whole pure module joins that table and `PURE_MODULES` together); the rest, the pure items in shell modules included, by architecture review and the e2e suite.
