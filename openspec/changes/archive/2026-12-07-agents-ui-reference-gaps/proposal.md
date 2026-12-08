# Proposal

**Depends on:** `agents-ui-ai-elements` (archived 2026-12-04: the pinned reference, the components and the zone built on them). Nothing unarchived.
**Coordinates with:** `agents-transcript-verbosity` (also amends client protocol 4's transcript and mentions Toggle Tool Details, which this change retires) and `agents-air-extensions` (with AIR's `recommendedValue` claude-agent-acp removes Claude's `default` rows; that change fills `OptionDefault`, which decision 7 draws, only when an effort `default` row remains). `agents-sticky-row-headers` (proposal only) was withdrawn on 2026-12-06 because tool details moved into the Sheet (design decision 5, open question 5).
**Next:** nothing depends on it.

## Why

The user used the realigned agent zones and reported, on 2026-12-06, nine places where they still don't read as shadcn/ui's AI Elements, or where the archived change's answers turned out wrong in use. Text the agent sends back on the person's side (a permission's aftermath) lands on the right as if the person had typed it. A permission request stands beside its tool call instead of in its place, as the reference's Confirmation does. Links the agent cites are dropped as `[link]`. A running tool call's line is dimmed, and only the separate working row shimmers. Several option buttons read `Default`, so nobody can tell which is which, and an on/off option that is on doesn't look on. Tool output opens inline and makes the conversation long; the user expected a Sheet. The conversation shows no scrollbar. The user also asks whether an agent's message should have a surface.

## What Changes

- **Agent-sent user text nests under what caused it.** A `user_message_chunk` the agent sends during a live turn is no longer drawn as the person's bubble: it is a one-line marker (`corner-down-right` and the text cut to one line) under the newest tool call or permission of the turn, opening the whole text in the zone's Sheet. The terminal server records it as a new transcript entry kind, `relayed` (client protocol 4 is unreleased and amended in place).
- **The permission request follows Confirmation.** While pending, the request (an outline Item, with its approved destructive tone) stands in its tool call's place, and the tool call's own line isn't drawn. Answered, the request leaves no row of its own: the tool call's line comes back and carries the outcome (`Allow once`, `Reject`, `Cancelled`) in its description. A request naming no tool call keeps its answered line.
- **Inline citations.** An ACP `resource_link` in an agent message, dropped as `[link]` today, is kept (its URI, name, title and description) and drawn inline as AI Elements' Inline Citation: a secondary chip reading the host or the file's name, and a hover card with the title, description and target. Ctrl-click acts on it as on a link.
- **A running tool call's line shimmers.** While the turn works, a tool call that hasn't finished and isn't waiting on a permission is running, pending or in progress alike, and its line shimmers. The working row keeps `Working…` and `Stopping…` and no longer repeats the tool's title.
- **Labelled session options.** Each option button reads its label (the option's name, muted) before its value, as Model Selector's Effort button does, and its menu is headed by the name. When the agent says what its `default` choice resolves to, the button reads the resolved choice and the menu lists the resolved choice, not `Default`; otherwise `Default` shows, labelled.
- **BREAKING (look):** **on/off options stop being Toggles**, reversing the archived G17: each becomes a Model Selector button reading its name and `On` or `Off`, with a menu of `On` and `Off` (the user's answer, 2026-12-06; design, open question 2).
- **BREAKING:** **tool call details open in a Sheet**, reversing the archived G8's cap and the inline detail. A tool call is one line in the conversation; a press on it, or the new Show Last Tool Call action, opens its whole detail in the zone's Sheet, following new output while it runs. The `[agent] tool_details` and `tool_details_when_done` keys and the `toggle_agent_tool_details` action are retired (a config still setting the keys is named on the config line as ignored). A pending permission keeps its detail inline (G3), its `Show all` opening the same Sheet.
- **A scrollbar on the conversation,** as Message Scroller's viewport has one: a thin vertical bar drawn after Scroll Area's, its thumb draggable.
- **The agent's message keeps no surface** (the reference's pattern; the user's answer, 2026-12-06, design open question 1).
- **Out of scope:** subagents as collapsible sections (the user wants to think about it first; noted in `agents-acp-v2`), Markdown links as citations (they stay links; open question 4), and every part of the zone this list doesn't name.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: the conversation (relayed text), permission rows and their pending look, tool call rows and their status, tool call details and opening them (now a Sheet), command output, the long tool detail, the working row, session options and choosing them, scrolling the conversation; new requirements for relayed text, citations, the tool call sheet and its keyboard path; the rows-open-while-running and toggle-every-detail requirements removed.
- `ui-components`: message scroller (its scrollbar), tool rows (a sheet trigger), confirmations, prompt input footer items (labels, on/off options); new requirements for scroll bars and inline citations.
- `configuration`: the agent tool detail settings removed.
- `command-line`: the dump's tool call `open=` field, the working line, relayed entries, citations, and option lines.

## Impact

- **`brindle-transcript`:** `Entry::Relayed`, and an agent entry's citations (`Event::Cited`), amending protocol 4 in place, with fixtures, fuzz cases and fold tests.
- **`brindle-remote-agent`:** `acp/v1/decode.rs` keeps a `resource_link`'s fields; the reducer emits `Relayed` and `Cited`; `acp/limits.rs` rows for both.
- **`brindle-ui`:** `ScrollBar` (new), `Response` citation runs and their hover card, `Tool` as a sheet trigger, `Confirmation`, `PromptInput`'s footer items (a label, and an on/off item's `On`/`Off` menu), two lucide icons (`chevron-right`, `corner-down-right`); gallery entries; `ui/README.md`.
- **`brindle`:** `src/agent/model/` (blocks, dump, options), `src/agent/tool.rs`, `src/agent/commands.rs`, `src/agent/view.rs`, `src/config.rs`, `src/actions.rs`; `docs/reference/debug-hooks.md`, `docs/code-map.md`, `docs/manual-checks/`.
- **Tests:** unit tests for each pure rule, transcript fixtures, `TestAppContext` component and view tests, e2e cases that used `tool_details = "open"` moved to the sheet, manual checks for the pointer (hover card, scrollbar drag, sheet, the relayed marker).
- No new dependency.
