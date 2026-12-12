# Proposal

**Depends on:** `agents-ui-ai-elements` (Code Block's header, lines and `sm` size, and the pinned reference), implemented and archived.
**Next:** `agents-markdown-math-diagrams` (proposal only), split from this change.

**Status: designed (2026-12-11).** Specs, design and tasks are written. It is the follow-up the user asked for when answering gap G12 of `agents-ui-ai-elements` (2026-12-03): plain code there, and a change of its own for syntax highlighting, math and diagrams. Math and diagrams proved much larger than highlighting (design decision 11) and are split into `agents-markdown-math-diagrams`. Two design-system gaps (H1, H2) wait for the user's answer before the parts they cover are built (design, "Design system").

## Why

shadcn/ui's Code Block, which `agents-ui-ai-elements` follows, highlights its code (Shiki, TextMate grammars, the `github-light` and `github-dark` themes, at the pinned commit), and AI Elements' Message renders Markdown with math and diagrams (Streamdown). Brindle's agent zones draw every code block and diff as plain text in the terminal's font, and a fenced `math` or `mermaid` block as its source. Highlighting is the largest difference from the reference left after that change, and the one most visible in a conversation about code.

`brindle-ui`'s dependency list is closed at `gpui` and `log` (`ports R3`), so highlighting can't be added to its Code Block without a decision about where the grammars and the tokenizer live.

## What Changes

- Fenced code with a known language in agent messages, thoughts and tool text, the lines of a file change (by its path), and an opened text attachment (by its name) SHALL be highlighted: each run of a token kind in a colour from the zone's token set, so a profile's theme scope recolours it.
- A highlighted block SHALL keep everything plain code has: its copy text unchanged, its lines a whole number of device pixels tall, a diff's signs and tints under the colours. Highlighting SHALL run off the UI thread, draw a block plain until it is ready, carry its state across a streaming block's lines (new lines tokenized, not the whole block), and stop at stated bounds.
- Code Block SHALL take highlight spans the owner computes, as plain data, so `brindle-ui` gains no dependency; the tokenizing lives in the app crate on `two-face` (bat's grammars for `syntect`, pure-Rust regex engine).
- The token sets SHALL carry seven code colours: the reference's `github-light` and `github-dark` colours in the neutral sets, and, for sets derived from a terminal theme, colours from the theme's ANSI palette kept legible on every line background.
- Command output, tool titles, raw values and inline code stay plain. Math and diagrams stay source (`agents-markdown-math-diagrams`).

The proposal's open questions, answered in design.md: the dependency (decision 1), where it lives (2, 3), the colours (6), math and diagrams (11), languages (8, 9).

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `ui-components`: Code Block and diff lines drawn from highlight spans; code token colours in the neutral sets.
- `agent-zones`: highlighted code in messages, thoughts, tool text, file changes and opened attachments; streaming, bounds and the dump.
- `ui-theme-tokens`: code token colours derived from a terminal theme and kept legible.

## Impact

- `ui/src/theme.rs` (`Tokens` gains the code colours), `ui/src/components/code_block.rs`, `diff.rs` and `response.rs`: spans drawn as coloured runs.
- `src/agent/highlight/` (new): languages, scope mapping, the cache model and the engine door; `src/agent/model/` and `src/agent/view.rs` ask for and draw highlights; `src/main.rs` sets the grammar global.
- `src/theme.rs`: the derived code colours and their legibility test.
- `Cargo.toml`, `Cargo.lock`: `two-face` (and through it `syntect`, `fancy-regex`, `bincode`, `bit-set`, `bit-vec`), added with `cargo update -p` alone.
- `packaging/windows/THIRD-PARTY-NOTICES.txt` and the Linux packages: the grammars' licences.
- `tests/architecture.rs`: the engine's one door.
- `ui/README.md` (G12's constraint goes), `docs/code-map.md`, `docs/reference/debug-hooks.md` (the `--- highlight` dump line).
- Tests: unit tests of the pure parts, GPUI view tests, a gallery check and an e2e capture of a highlighted block in the `e2e` theme.
