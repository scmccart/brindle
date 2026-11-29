# Proposal

**Depends on:** `agents-tool-content` (tool call rows, diffs, command output, the open/closed policy), archived.
**Next:** `agents-sticky-row-headers` (proposal only), which keeps an open row's line in view while its detail scrolls past.

## Why

The user's second round of manual checks on Windows (2026-11-28) found five faults in agent zones, and asked for one default to change:

1. **The README's Claude example runs the old adapter.** `command = "claude-code-acp"` is `@zed-industries/claude-code-acp` 0.16.2, which offers Opus 4.6, Sonnet 4.5 and Haiku 4.5. The current adapter, `@agentclientprotocol/claude-agent-acp`, offers the 5.x models. Nothing in Brindle lists models: the footer shows what the agent offers.
2. **Tool rows open by default.** The user asked for open rows in `agents-tool-content`, and now wants them closed: "That was a mistake, please collapse it by default."
3. **A thin line cuts through a diff.** A Copilot `apply_patch` diff of 13 added lines showed a one-pixel line of the zone's background between two added lines.
4. **A Codex review reads as a thought.** Codex reports its Guardian review as a `tool_call` of kind `think`, so it shows as a closed row with the brain icon. The review's status and risk level can't be seen without opening it, and then it reads as mashed Markdown.
5. **A long command row is broken.** Codex's command row had a 714-character title of 11 lines (a PowerShell here-string). The row:
   - drew several of the lines, cut mid-line with "co…";
   - left about 150 pixels of empty row below them;
   - looked double-spaced;
   - showed doubled backslashes;
   - and nowhere showed the whole command.
6. **The size checks need a person to test.** "I can't test the size related tests. They should be covered in an e2e with a mock agent, right?"

## What Changes

- **README:** the agent profile examples run `npx -y @agentclientprotocol/claude-agent-acp`. The profile docs say which Claude adapter to use and why.
- **Tool rows start closed.** **BREAKING** (a changed default): `[agent] tool_details` defaults to `"closed"`. A pending permission still shows its call's detail, whatever the settings, as `agents-tool-content` made it.
- **Diff lines meet exactly.** Each line's height is a whole number of device pixels, so no background shows between two lines at any offset or scale.
- **Review rows.** A `think` tool call whose raw input or result holds a `review` object reads as a review:
  - a shield icon;
  - its status and risk level on its line (`approved · risk low`);
  - its report as plain text in the detail.
  - The dump's tool line gains `review=STATUS[ risk=LEVEL]`.
- **One-line titles.** A trigger label (a tool row's title, a diff's path) shows one line: line breaks read as spaces, cut with an ellipsis at the label's width, and the row is one line high. A tool call whose title has more than one line shows the whole title at the top of its open detail, in the code font, labelled `command` for a command and `title` otherwise.
- **Manual checks:**
  - `docs/manual-checks/agents-prompts.md` marks each size check that an e2e case or a test covers, and names the case and what it asserts.
  - A new "Round 2 fixes" section checks these fixes by hand.
- **The bubble spacing** the screenshots show is investigated and left as designed (design decision 9).

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-zones`: what is modified:
  - "Tool call rows open while they run" (the default);
  - "Permission rows" ("After the answer");
  - "Tool call rows" (one-line titles, nothing to open);
  - "Tool call details" (a long title in the detail).
  - New requirements for review rows and for diff lines that meet.
- `configuration`: "Agent tool detail settings", for the new default.
- `command-line`: "Tool call rows in the dump" (the default's `open=no`), and a new requirement for the review fields.
- `ui-components`: what is modified:
  - the trigger label's single line;
  - the `Diff` component's whole-pixel lines.

## Impact

- `ui/src/components/{tabs,diff,tool}.rs`, `ui/src/icon.rs`: `one_line`, the diff's line height and a `ShieldCheck` icon.
- `src/agent/tool.rs`: `review`, `DetailPart::Title` and `DetailPart::Report`.
- `src/agent/model/{blocks,dump}.rs`: the review on the row's line and in the dump.
- `src/agent/view.rs`: drawing the new parts and the review's icon.
- `src/config.rs`, `assets/default-config.toml`: the new default.
- `README.md`, `CLAUDE.md`, `docs/code-map.md` and `docs/manual-checks/agents-prompts.md`.
- The e2e cases that relied on open running rows set `tool_details = "open"`, and a new `agent-tool-review` case.
- `remote-agent/tests/fixtures/acp/`: Codex's command and Copilot's `apply_patch` captures, replayed in the helper's tests.
- **No wire, transcript or checkpoint change.**
