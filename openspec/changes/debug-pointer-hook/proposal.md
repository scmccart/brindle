# Proposal

**Status: ready to apply (2026-12-10).** gpui 0.3.0 (PR #227) lifted the blocker below, so this change now has a design, delta specs and tasks. It was first designed and partly built inside `agents-markdown` on 2026-11-25, then dropped when the blocker turned up.

## Why

The debug pointer options (`--hover`, `--click`, `--right-click`, `--press`, `--release`) take a terminal cell (`COL,ROW`) and call `TerminalView`'s own mouse handlers. Nothing else in the window can be pressed from a run. That covers agent-zone buttons (permission options, stop, the queue row's buttons, a thought's trigger, a message's or code block's copy button, links), dialog buttons and backdrops, the settings dialog's list and the profile menu's buttons. So every pointer check on those stays on the manual list (`docs/manual-checks/README.md`). The e2e suite can't post a press on Linux without synthetic input on the desktop, which is never used.

## What Changes

- The pointer options, and a new `--double-click`, also take `[MODS-]@NAME[+FX,FY]`. This names an element painted in the last frame and presses it at fractions of its bounds (the centre by default). Names come from what the dump already numbers or names. They form a closed set: the strip's tabs, buttons and menus, palette rows, zones and their header buttons; an agent zone's focus stops by their focus-line words, its entries, copy buttons, thoughts, tool lines, step groups, code blocks, links and citations, each optionally qualified as `ZONE/NAME`; the confirmations' buttons and the backdrop; and the settings dialog's sections, rows and controls by the labels its dump prints (design decision 4 has the table).
- Both forms, the terminal's `COL,ROW` included, are pressed through the window's own input dispatch and hit-testing, as real input is, with a frame drawn before each event (a link registers its release listener only in the frame after its press). `TerminalView`'s direct debug path goes.
- `brindle-ui` gains a window-keyed hit-target registry (`primitives/hit_targets.rs`), on only for runs with an `@` step. Named elements record their painted bounds. The dump adds `--- hit` lines in such runs, and a `--- pointer-step missed` line for a step that found nothing to press.
- The manual pointer checks get homes: view and `Workspace` tests in a GPUI test window where one can show them, and e2e cases (`pointer-element`, `agent-pointer-copy`, `agent-pointer-links`, `agent-pointer-turn`, `windows-agent-pointer`) where only the launched app can. They leave the manual list; what only a real pointer shows stays there.

## The blocker (resolved)

In gpui 0.2.2, `Window::dispatch_event(PlatformInput, &mut App)` was `pub`, but it returned `DispatchEventResult`, which was `pub(crate)` (`window.rs:1272`), so Rust's type privacy rejected any call from outside gpui. The alternatives weighed on 2026-11-25 were a patched gpui, X11 `SendEvent` (and `PostMessage` on Windows) to Brindle's own window, calling each element's handler directly, and a transmute; the user chose to wait.

gpui 0.3.0 makes `DispatchEventResult` `pub` (`gpui-0.3.0/src/window.rs:2829`), and `dispatch_event` is still public (`window.rs:6605`). Delivery in process, through gpui's real hit-testing, with no patch and no platform events, now compiles. The evidence is in `~/.cache/claude-tasks/brindle/gpui-0-3/limits-report.md`, section 13.

## Work kept

The partial implementation is saved outside the repository as `~/.cache/claude-tasks/brindle/agents-markdown/section-5a-wip.patch`, against gpui 0.2.2 and `feat/agents-markdown` at `1d90bb6`: the pure `src/pointer_hook.rs` with tests, the option parsing, the `brindle-ui` registry with tests, the element names and the step runner. The tasks port its pieces into today's tree rather than apply it. Decision 16 of commit `1d90bb6`'s `agents-markdown` design, and the design report `~/.cache/claude-tasks/brindle/agents-markdown/pointer-hook-design-report.md`, are this design's history.

The two open questions are answered in design.md:
1. **Delivery:** `Window::dispatch_event` in gpui 0.3.0, in process (decision 1).
2. **The terminal's cell form:** `COL,ROW` steps move onto the same dispatch path in this change (decision 2).

## Capabilities

### Modified Capabilities
- `command-line`: the pointer options' element form, `--double-click`, the element names, how a step presses, misses, the dump's `--- hit` lines, and the usage errors.
- `ui-components`: the hit-target registry, its scopes, and components naming their inner parts.

## Impact

`src/main.rs` (option parsing and the runner), a new pure `src/pointer_hook.rs`, `src/terminal_view.rs` and `src/workspace.rs` (the old cell path removed, the registry cleared, the dump), the views that name elements (`workspace.rs`, `zone_view.rs`, `agent/view.rs`, `close_confirm.rs`, `link_confirm.rs`, `settings_dialog*`, `picker.rs`), `ui/src/primitives/hit_targets.rs` and namers on `brindle-ui` components, view and `Workspace` tests, `tests/cli.rs`, `tests/e2e/` (harness helpers and new cases), `tests/architecture.rs` (`PURE_MODULES`, the band table), and the docs: `docs/reference/debug-hooks.md`, `docs/reference/e2e.md`, `docs/manual-checks/`, `docs/code-map.md`, `ui/README.md`, and `testing-architecture.md`'s R2 and R16. No dependency, `Cargo.lock`, config, state or wire change.
