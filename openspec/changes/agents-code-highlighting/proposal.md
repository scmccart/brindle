# Proposal

**Depends on:** `agents-ui-ai-elements` (Code Block's header, lines and `sm` size, and the pinned reference), implemented and archived.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. It is the follow-up the user asked for when answering gap G12 of `agents-ui-ai-elements` (2026-12-03): plain code there, and a change of its own for syntax highlighting, math and diagrams.

## Why

shadcn/ui's Code Block, which `agents-ui-ai-elements` follows, highlights its code, and AI Elements' Message renders Markdown with math and diagrams (Streamdown). Brindle's agent zones draw every code block, diff and command output as plain text in the terminal's font, and a fenced `math` or `mermaid` block as its source. Highlighting is the largest difference from the reference left after that change, and the one most visible in a conversation about code.

`brindle-ui`'s dependency list is closed at `gpui` and `log` (`ports R3`), so highlighting can't be added to its Code Block without a decision about where the grammar and the tokenizer live.

## What Changes

- Fenced code in agent messages, tool output whose language is known (a file's diff, a `cat` of a path), and attached text whose name has a known extension SHALL be highlighted: each run of a token kind in a colour from the zone's token set, so a profile's theme scope recolours it.
- A highlighted block SHALL keep everything plain code has: its copy text unchanged, its lines a whole number of device pixels tall, a diff's signs and tints under the colours, and its cost bounded while it streams (a part re-highlighted, not the whole message).
- Code Block SHALL take its lines as runs the owner colours, so `brindle-ui` gains no dependency; the tokenizing lives in the app crate.

Open questions, to answer before a design:
1. **The dependency.** `syntect` (Sublime grammars, regex-heavy, a large binary and a known build cost), `tree-sitter` with a grammar crate per language (incremental, precise, a C build per grammar), or a small hand-written lexer for the dozen languages agents use most. Each is weighed against the `Cargo.lock` rule (no broad updates; gpui's lockfile pins the shared crates) and the build time on Windows.
2. **Where it lives.** A module in `src/agent/` behind a pure `highlight(language, text) -> Vec<Run>` (`fcis R1`), or a new shared crate under `ports R3`'s closed lists. The tokenizer runs off the UI thread for long blocks (`process R13`), so the design says when a block is first drawn plain.
3. **The colours.** Which tokens a theme carries for highlighting (shadcn's styles use the code theme's colours; Brindle's themes have the 16 ANSI colours), and whether a built-in theme without them falls back to plain.
4. **Math and diagrams.** Whether `math` blocks are typeset (a TeX subset drawn with gpui text) or left as source, and whether `mermaid` diagrams are drawn at all, given gpui has no SVG layout engine of its own; the answer may be "source, labelled" for both.
5. **Languages.** How a block's language is found when the fence names none (a tool call's path, an attachment's name), and the list supported at first.

## Capabilities

### New Capabilities
- None expected.

### Modified Capabilities
- `ui-components`: Code Block lines as coloured runs.
- `agent-zones`: highlighted code in messages, tool details and attachments.

## Impact

- `ui/src/components/code_block.rs` and `response.rs`: lines drawn as runs the owner colours.
- `src/agent/` (or a new crate): the tokenizer and the language detection.
- `Cargo.toml`, `Cargo.lock`: the chosen dependency, if any.
- `ui/README.md`: the highlighting constraint G12 lists goes.
- Tests: unit tests of the pure highlighter, a gallery check, and an e2e capture of a highlighted block in the `e2e` theme.
