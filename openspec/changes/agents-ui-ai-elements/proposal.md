# Proposal

**Depends on:** every archived `agents-*` change that draws in an agent zone (the components it realigns), and nothing unarchived. It changes no wire message, config key or state file.
**Next:** `agents-usage-claude`, `agents-usage-codex` and `agents-usage-copilot` (proposals only) put limits and credits under the prompt input; once this change is approved they draw them through its Context component (design decision 9 and gap G10), not as more footer text. They should be designed after this change's gaps are answered.

## Why

The user asked for the agent screens to follow shadcn/ui, and they don't. They were measured against no pinned reference: the repo says only "after shadcn/ui's AI Elements", with no URL, and the anatomy it records (remove buttons on prompt attachments, a tool header as a collapsible trigger, a plan as a card) isn't that of the AI Elements shadcn/ui released on 2026-10-14 as patterns built from its own components (Message, Bubble, Message Scroller, Trace, Code Block, Attachment, Marker, Spinner). Since then, each agent change grew a component with a one-off part, wrote the difference into `ui/README.md`, and moved on: 24 differences are listed there, one of them approved by the user. The app crate draws a dozen more parts itself. Nothing in the repo's rules, design template or tests asks a UI design to name the shadcn component it follows, so the drift recurs. design.md, "Why the agent screens drifted", sets out the causes with evidence.

## What Changes

- **One pinned reference.** shadcn/ui's AI Elements at https://ui.shadcn.com/docs/ai-elements for the patterns and https://ui.shadcn.com/docs/components for the components they compose, with the source at https://github.com/shadcn-ui/ui (Radix base, Vega style) at a pinned commit. Moving the pin is a change of its own.
- **The components AI Elements are made of come to `brindle-ui`:** Message's content and footer, Bubble, Trace (lines with status, collapsible lines), Attachment, Marker, Spinner, Item, Hover Card, Progress, Input Group, and Code Block's line variants, header and small size; and, for the answered gaps, Radio Group (the login questionnaire), Sheet (a whole tool output, an opened attachment) and Empty (the choosing screen). Each names and is sized after its shadcn counterpart, with only the variants Brindle uses.
- **The agent zone is rebuilt on the patterns** (the audit in design.md lists each part):
  - **BREAKING (look):** an agent's message has no bubble and fills the row; the person's message is a Bubble at the end, up to 80%.
  - Thoughts and tool calls are Trace lines (the Reasoning and Tool patterns): icon, title, description, status, shimmer while running, expanding into their detail.
  - The permission row follows Confirmation (an Item, answered as a trace line); the plan follows Plan; prompt and conversation attachments are Attachments; the working row and the Earlier row are Markers with the shimmer and a Spinner.
  - The prompt input follows Prompt Input: one Input Group frame holding the attachments, the textarea and a bottom row with an add button, the session options as menu buttons (Model Selector), the Context trigger and the submit button.
  - Context usage follows Context: a trigger reading `7% context`, and a hover card with the counts and a progress bar.
  - Diffs and command output are Code Blocks with added and removed lines, and Terminal output.
- **App views compose `brindle-ui` only.** The parts `src/agent/view.rs` styles itself become components or compositions of them.
- **A process guard:** a normative `docs/architecture/design-system.md` (`design`), an `openspec/config.yaml` design rule, a "Design system" table every UI design carries, architecture tests that each component names its counterpart or an approved gap and that the agent view sets no colours, sizes, borders or radii, and the pinned reference in `ui/README.md`, `.claude/rules/` and CLAUDE.md.
- **Gaps, proposed and answered.** Where Brindle needs something AI Elements don't define (17 of them: the login methods, the reason line and its actions, a permission's detail, notices, the banner, the queued prompt (shadcn/ui's Queue is an agent's to-do list), a thought's duration, tool detail height, which parts are keyboard stops, cost and limits in Context, diff line numbers, highlighting, completions, cancelled and priority plan steps, opening attachments, the choosing screen, on/off options), design.md's "Gaps" section proposes a solution built from shadcn/ui components for each, for the user's approval. The user answered all 17 on 2026-12-03 (design.md records each answer), and this change builds them: the login as a Questionnaire, the queued prompt as an Item above the input, a tool detail capped at 16 lines with `Show all` opening a Sheet, attachments opening in that Sheet, cost and limits in Context's card, and the rest as proposed. A part a component has that its counterpart lacks is a marked, listed and tested *Brindle addition*.
- **A follow-up for highlighting.** `agents-code-highlighting` (proposal only) weighs syntax highlighting, math and diagrams (G12).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `ui-components`: the reference components follow, and the requirements for messages, the message scroller's button, the prompt input and its parts, reasoning, tool rows, confirmations, plans, attachments, response code blocks and diffs, realigned; the prompt input's footer note removed; new requirements for bubbles, trace lines, attachments, markers, items, progress bars, hover cards, input groups, code block lines and the context usage component.
- `agent-zones`: an agent message without a bubble, thought and tool lines, the answered permission and the pending one's look, the copy button, the working row, session options as menu buttons, context usage and cost through Context, and the plan's line.
- `command-line`: the dump's usage line keeps its fields; its label becomes what the Context trigger shows (`7% context`).

## Impact

- **`brindle-ui`** (`ui/`): new components and patterns as above; `Message`, `MessageScroller`, `PromptInput`, `Reasoning`, `Tool`, `Confirmation`, `Plan`, `Loader` (renamed `Spinner`), `CodeBlock` and `Diff` reworked; gallery entries and checks; `ui/README.md` rewritten around the pinned reference, its differences split into GPUI constraints and approved gaps.
- **`brindle`** (`src/agent/view.rs`, `src/agent/tool.rs`, `src/agent/model/`): the zone composes the new components; pure mappings from the model to their states.
- **Docs and process:** `docs/architecture/design-system.md` and its README rows, `openspec/config.yaml`, `.claude/rules/ui.md` and `app.md`, CLAUDE.md, `docs/code-map.md`.
- **Tests:** `tests/architecture.rs` gains two checks; component tests in `TestAppContext`; e2e captures of the new look; the dump's usage label; manual checks for pointer, hover cards and themes.
- No protocol, transcript, config or state-file change; no new dependency.
