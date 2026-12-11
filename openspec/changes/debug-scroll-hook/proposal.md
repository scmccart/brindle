# Proposal

**Depends on:** `debug-pointer-hook`, whose step runner, element names and frame plan this reuses.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-11).** Task 8.1 of `debug-pointer-hook` left wheel scrolling out of that change (its design's Non-Goals: "`PlatformInput::Scroll` would be one more event kind, but its steps, deltas and checks are a change of their own"). It has no design or tasks yet.

## Why

`debug-pointer-hook` lets a run move, press and release the pointer on a cell or a named element through the window's own dispatch, but not turn the wheel. So every wheel check stays on the manual list (`docs/manual-checks/README.md`): wheel scrolling in local tabs, a conversation followed and left, reading back in an agent zone while it streams, an Earlier page loading as the wheel reaches the top, a permission wheeled out of view, a 1,000-row table scrolled, wheeling past a long open diff. Most of them ask what the model does with a scroll (anchoring, following, paging), which a dispatched scroll event shows as well as a real wheel does.

## What Changes (to design)

- A repeatable `--scroll [MODS-]POS:DX,DY` step, `POS` either of the pointer steps' forms (`COL,ROW` or `@NAME[+FX,FY]`), sends `PlatformInput::Scroll` with a pixel delta (or `lines:DX,DY` for a line delta, as a mouse wheel reports) at POS through the same runner: a frame drawn, the target resolved, a move there, then the scroll, each event after a draw. A miss is the same `--- pointer-step missed` line.
- What a case checks after it is already in the dump: the conversation's `at=end|away`, `earlier=loading`, a terminal's screen and scrollback, a permission's focus.
- The touch phase (`TouchPhase`) and momentum are out of scope; a step is one event.

## Manual checks it would move

- wheel scrolling in local tabs (a terminal's scrollback and alternate scroll);
- wheel scrolling a conversation, following the end and leaving it;
- reading back in an agent zone while a code fence, a thought and a command's output stream, the lines in view staying put;
- scrolled up when a permission arrives below the view, and wheeling it out of view putting the caret back in the prompt;
- wheel scrolling to the top of a long attached conversation, the Earlier row's page loading above;
- wheeling past a long open diff.

What stays manual: touchpad scrolling and its momentum, the feel of the scroll, and legibility.

## Open questions

- Whether `DX,DY` are logical pixels, lines, or both forms (recommended: both, `px:` by default, as gpui's `ScrollDelta` has both).
- Whether the dump should say where each scroller stands (a terminal's display offset, a list's top item) so a case can assert the anchor directly.
- Which manual checks become view tests rather than e2e cases (a `MessageScroller` view test can already send `simulate_event(ScrollWheelEvent)`).

## Capabilities

### Modified Capabilities
- `command-line`: the `--scroll` step.

## Impact

`src/pointer_hook.rs` (the step's parse and plan), `src/main.rs` (the option and the runner), `docs/reference/debug-hooks.md`, `docs/manual-checks/README.md`, `tests/e2e/` (helpers and cases). No wire, config or state change.
