# Three small looks in a permission request

## Why

The user approved three changes to a pending permission request on 2026-12-23, after a review of `agents-permission-row-order` and a mockup:

- A made-up command block in the agent's text still looks like Brindle's own. A line of Brindle's words right above the real one, which nothing the agent writes can stand under, tells them apart.
- A long input in a box of 16 lines pushes the command and the buttons out of a small window.
- A long option, such as Codex's `Yes, and don't ask again for commands that start with …` of 198 characters, runs out of its button at both ends, so a person can't read what they allow for good.

## What Changes

- **A line above the command's block**, muted, in Brindle's own words: `From the request:`. When an input above it scrolls in its box, the line says so with its length: `From the request (input above: 312 lines):`. It sits below everything the agent words, the directory included: the line, the command, the buttons. A title that stands for the command has no line, since nothing else is drawn. With no command, the length line by the buttons stays, in words that agree with the line's: `Input above: 312 lines (scroll it to see the rest)`.
- **The input's box is 10 lines high** and scrolls from the 11th, where it was 16. Its length is then given in lines from the 11th.
- **Long option buttons wrap**: the whole text on as many lines as it takes, up to six, never wider than the row, short ones side by side as before. A text of thousands of characters is cut at six lines with an ellipsis, so the other options stay in reach; a screen reader gets the whole text from the button's name, and a sighted person from a tooltip of up to 800 characters. They stay shadcn buttons: `Button` is `whitespace-nowrap` and has no class that wraps, so this is gap G43, approved by the user today.

The notification doesn't change: its first line already names the command, and an option's name already shows whole up to 200 characters on its own line.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: the line above the command, the box's height, the words of the length, and long options.
- `ui-components`: a confirmation's long actions wrap.
- `accessibility`: the alert's text has the line.
- `command-line`: the dump's `detail=` counts the line.
- `desktop-notifications`: a long option shows whole in the notification.

## Impact

- `src/agent/asked.rs`, `src/agent/tool.rs`, `src/agent/view.rs`, and the models that match `DetailPart`.
- `ui/src/components/{button,confirmation,tooltip}.rs`, the gallery's Confirmation page and check, and `ui/README.md`.
