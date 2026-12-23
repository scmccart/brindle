# A permission request's long input scrolls in its own box

## Why

A pending permission request draws its raw input at full height, up to 16 KiB. A long one pushes the title and the agent's text far out of view, and a person has to scroll the conversation back to read it. The user decided on 2026-12-23 that a long input scrolls inside its own box.

## What Changes

- A raw input longer than 16 lines, as they wrap, is drawn in a box of about 16 lines that scrolls, on shadcn's Scroll Area.
- The box says that there is more: its scrollbar shows all the time it can scroll, and its header says how long the input is (`input, 312 lines`). When the request has no command of its own, a line right above the buttons says it too.
- The wheel scrolls the box, then the conversation once the box is at its end. A scroll of the conversation that brings the box under the pointer isn't caught by it.
- The box is a keyboard stop before the request's buttons while it scrolls.
- The copy button copies the whole input, and the accessible text has all of it, as before.

The command's own block and the agent's own text stay as they are.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: a long input's box.
- `ui-components`: Scroll Area.

## Impact

- `ui/src/components/scroll_area.rs` (new), `ui/src/components/code_block.rs`, and the gallery's Code Block page.
- `src/agent/asked.rs`, `src/agent/tool.rs`, `src/agent/view.rs`, `src/pointer_hook.rs`.
