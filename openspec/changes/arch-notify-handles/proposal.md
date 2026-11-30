# Proposal

**Depends on:** nothing. `arch-module-order` lists `notify/` naming `terminal` and `workspace` as exceptions until this change lands.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. It records the third and fourth of the nine upward references the 2026-11-30 architecture review found (`docs/c4/3-components-app.md`, "Layering"): notifications hold handles to the entities above them.

## Why

`notify/` is a service the terminal model and the workspace call: `terminal/mod.rs` names `notify::{Notifier, kitty}`, and the workspace sends it requests. `notify/mod.rs` names both back:

- **`Workspace`.** A `Request` carries `window: WindowHandle<Workspace>`, kept in the notification's `Target`. On a click, `notify/mod.rs` runs `target.window.update(cx, |workspace, window, cx| workspace.show_tab(target.tab, window, cx))`.
- **`Terminal`.** A `ProgramNotice` carries `terminal: WeakEntity<Terminal>`. `answer_alive`, `close_program` and `report` write an OSC 99 report into that terminal.

So the service decides what a click does to the window and writes to a program itself, and `notify/` can't be built or tested without the workspace and the terminal model. Both are effects a notification's owner should apply: `notify/` knows what happened (clicked, closed, asked whether it is alive), and the workspace and the terminal know what that means for a tab and a program.

## What Changes

- **`notify/` says what happened, as values.** A click, a close and a liveness query become outcomes naming the notification's tab and its program id (`KittyId`), with the report text already built by the pure code that builds it today.
- **The owners apply them.** The workspace shows the tab and raises the window; the terminal that sent the OSC 99 notification writes its report.
- **`Request` and `ProgramNotice` carry identities, not entities:** the tab's id as today, and what names the terminal without holding it.
- **Docs and the check:** the two rows leave the C4 layering table and `arch-module-order`'s exception list; `docs/code-map.md`'s `notify/` entry.

No behaviour change is intended: the same click shows the same tab, and a program gets the same reports. `BRINDLE_NOTIFY_LOG` lines stay byte for byte, and the notification e2e cases pin that.

Open questions, to answer before a design:
1. **How the outcome reaches its owner.** `Notifier` emits a GPUI event the workspace subscribes to; or the request carries the reply as a channel its sender reads; or `notify/` keeps an untyped `AnyWindowHandle` for the raise alone and emits the rest. `fcis R9` prefers returned data over a callback.
2. **Naming a terminal without the entity.** `types R3` wants the value that stays stable: the tab id and zone id, or the session's key? A zone can move between tabs and a tab can close while its notification is still up.
3. **The raise.** `notify/activation.rs` raises a window with an activation token and needs a `Window`. Does that stay in `notify/` as a platform concern on any window, with only `show_tab` leaving?
4. **Threads.** Windows toasts and the test log run on threads of their own (`toasts`, `notify-log`), and what a sink reports reaches the UI thread from there. Is the outcome type what that path already carries, under another name?

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- None: `desktop-notifications` holds as written.

## Impact

- `src/notify/{mod,activation}.rs`; `src/workspace.rs` (the request's sender, the new subscriber); `src/terminal/mod.rs` (the OSC 99 reports).
- `docs/c4/3-components-app.md`, `docs/code-map.md`.
- `tests/architecture.rs`: the exception list once `arch-module-order` has landed.
