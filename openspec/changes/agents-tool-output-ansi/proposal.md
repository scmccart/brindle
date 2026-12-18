# Proposal

**Depends on:** `agents-code-highlighting` (command output kept plain there, the token sets' code colours, and Code Block's highlight spans).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-18).** Deferred from `agents-code-highlighting`'s gap H2, which the user approved on 2026-12-18: command output stays plain there, and its ANSI colours are a change of their own. This change has no design, specs or tasks yet.

## Why

shadcn/ui's Code Block, which agent tool rows follow, has an `ansi` language for terminal output (its Terminal example): SGR escape sequences become coloured and styled runs, and the escapes themselves are not shown. Brindle draws a tool call's command output as plain text, so a command that does colour its output (a test runner's red failures, a compiler's highlighted errors) loses that colour in the agent zone, and any escape bytes it sends would need to be dropped rather than shown.

## What Changes

- A tool row's command output would draw ANSI SGR colours and styles (the 16 colours from the zone's terminal theme, 256-colour and truecolour, bold, dim, italic, underline, inverse, reset) as coloured runs, following Code Block's `ansi` language, with colours pushed legible on the block's background as the code colours are.
- Other escape sequences (cursor movement, OSC, erase) would be dropped from what is drawn, never shown as bytes.
- Copying the output would give its text without escapes.

## Open questions

1. **The parser.** The app already holds `alacritty_terminal`'s VTE parser for its terminals; reusing it (through `vte`, which `alacritty_terminal` depends on) brings a well-tested state machine, but a full terminal grid is far more than SGR runs need. A small SGR-only parser in the app is a few hundred lines and pure (`fcis R1`), but is one more decoder of bytes from outside the process (`railway R5`). Which, and where it lives (`ports R15`'s bands; `brindle-ui` takes runs as plain data, as with highlight spans).
2. **How often it matters.** Agents mostly run commands without a TTY, so most tools detect no terminal and print no colour; some force it (`--color=always`, `FORCE_COLOR`, `CLICOLOR_FORCE`). Is the change worth it before agents commonly do, and should Brindle ever ask for colour (an environment variable on the agent's commands)?
3. **Bounds.** Output is already bounded by `agents-event-bounds`; the parser needs its own: the length of an unterminated escape, the number of runs per block (merged when adjacent runs share a style), and a cut past which the rest is plain, as highlighting's bounds are.
4. **Design system.** Which colours a light zone gets for a theme's dark-on-dark ANSI entries, and whether bold may change weight in the code font (Brindle's tokens are colours only).

## Capabilities

### Modified Capabilities
- `agent-zones` (tool call rows' command output), `ui-components` (Code Block taking styled runs), and `ui-theme-tokens` if ANSI colours join the token sets.

## Impact

- `src/agent/tool.rs` and the view's `Output` items, a pure SGR module in the app, `ui/src/components/code_block.rs`, `src/theme.rs`, the `--- highlight` dump line, and possibly a dependency on `vte`.
