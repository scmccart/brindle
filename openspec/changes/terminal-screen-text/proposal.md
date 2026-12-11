# Proposal

**Depends on:** `ui-accessibility` (the `a11y` primitive, the terminal's `Region` node), implemented and archived.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. `ui-accessibility` left it out (its design decision 5) as needing a design of its own. (`.openspec.yaml` sets `skip_specs` only so that the proposal validates on its own. The design stage removes it and writes the specs.)

## Why

Since `ui-accessibility`, a screen reader finds a terminal as a focusable region named `Terminal` and its title, with the program's status, but it can't read what the terminal shows: not the screen's text, not the cursor's line, and not new output as it arrives. For a terminal emulator that is the main content, so a blind user still can't use Brindle's terminals.

## What Changes

- The terminal's node exposes the visible screen as text a screen reader can read by line, word and character, with the cursor as its caret.
- The selection, when there is one, is the text's selection.
- New output is announced in a way the user can bear (a line printed, a prompt returned), not every byte.
- The work is done only while the accessibility tree is active, and never holds the parser's lock in `render` or `prepaint` longer than drawing already does (`process R14`).

## Open questions, to answer before a design

1. **The role:** `Document`, a read-only `MultilineTextInput`, or a `Terminal`-like role AccessKit may add; what Orca and Narrator each read best (Windows Terminal exposes a UIA text pattern; VTE exposes ATK text).
2. **Which rows:** the viewport only, or scrollback too, and how reading past the viewport scrolls it.
3. **Text runs:** one synthetic `TextRun` child per row with character positions, or one value; how wide characters, combining marks and wrapped lines map.
4. **Output announcements:** gpui 0.3.0 has no live regions; whether AccessKit's announcement or a polite status node can carry new output, and how to rate-limit a flood (a build log).
5. **Reading the grid:** a snapshot taken where the element already locks the term, kept in the view and turned into nodes only when the tree is active, so a frame without a screen reader pays nothing.
6. **Programs with their own UI** (vim, tmux, an agent's TUI): whether the cursor line alone is enough, and how the alternate screen is announced.
