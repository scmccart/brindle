# Proposal

**Depends on:** nothing unbuilt. It reshapes the question card of `agents-form-elicitation` (archived 2026-12-12) as it is on main.
**Next:** `agents-url-elicitation` (proposal only) shows its URL request in the same card frame as a card of its own buttons; this change keeps the frame generic for it.

**Status: proposal, design, specs and tasks written; D1.2/D1.3/D1.5/D1.6 replaced by the user's decisions of 2026-12-18; G32 approved; no open question.** The overnight decisions of 2026-12-17 that stand are D1.1 (one field per step from two fields up) and D1.4 (`Next` checks the step's field; a one-field form shows no steps and no `Review`). D1.5 (`Skip` declines the whole form from every step) is replaced by the user on 2026-12-18: the button is `Cancel` ("Skip" reads as skipping one question, "Cancel" as not filling out the form), still ACP `decline` from every step, its summary row `Declined`; it sits alone at the card footer's start (ghost) with `Back` and `Next`/`Submit` at the end, and comes last in tab order (design decision 14). The design's Open Question (a `Review` for a one-field form) was answered by the user on 2026-12-18: no `Review`, and no second form either: a one-field form is the stepped card's single-step case, one model and one drawing path, with the step tabs, the counter, `Back`, `Next` and `Review` absent and `Submit` on the field's step. The user's decisions of 2026-12-18 replace D1.2 (a last `Review` step now holds the only `Submit`), D1.3 (the step labels are a tab list a person can jump with, by pointer and keyboard) and D1.6 (keys for moving between steps and choosing options, with full keyboard navigation as a first-class part of the spec). G32, the step header, is approved as option (a), a row of badges, with the review tab (design, "Design system").

## Why

An agent's `ask_questions` form (Claude's `AskUserQuestion`, Codex's `request_user_input`) is drawn today as one card holding every question at once. Every other agent interface (the Claude CLI, Codex, the editors) shows a form of several questions as a stepped wizard, one question at a time with its header, and the long card reads poorly in a narrow zone: a person scrolls inside the conversation to reach the third question, and the option previews of one question push the next out of view. A person must also be able to answer the whole form from the keyboard, as quickly as in the Claude CLI.

## What Changes

- A waiting form of two or more fields is shown one field per step, then a last `Review` step. Above the step, a row of step tabs (the approved G32 badges): one per field, labelled with its short title (Claude's header, else `Question N`), the current one active, an answered one with a check and an invalid one with an error mark, then `Review`; beside the row, `2 of 4`.
- A question step shows its field over a footer button row: `Cancel` (ghost) alone at its start, `Back` (outline) and `Next` (default) at its end; `Next` on the last field goes to `Review`. `Review` lists every field with its answer (`No answer` for an optional field left empty, the error for an invalid one), each row jumping to its field, and holds the only `Submit`, in `Next`'s place.
- `Skip` becomes `Cancel` (the user's decision of 2026-12-18, replacing D1.5): it still answers ACP `decline` for the whole form, the agent carrying on, from every step, `Review` included, and on a one-field card. A declined question's summary row reads `Declined` (was `Skipped`); `Cancelled` stays for a stopped turn, a withdrawn or trimmed request, or the agent's exit.
- `Next` checks the current step's field and holds the step while it breaks its rules. The step tabs and ctrl-pagedown/ctrl-pageup move to any step without checking (leaving a field shows its error, as leaving it does today). `Submit` with an invalid field sends nothing and puts focus on that field's review row, which shows the error.
- Keyboard: the step tabs are a WAI-ARIA tab list with automatic activation (left/right, home/end, enter or space to go into the step); enter in a text input or on a choice is `Next`; ctrl-pagedown/ctrl-pageup move between steps from anywhere in the card; up/down move between a select's options and 1 to 9 choose an option directly while focus is on the options; enter on a review row jumps to its field. Tab moves through the step tabs, the step's controls, `Back`, `Next` or `Submit`, then `Cancel` (so tab from a field lands on `Next`), and on out of the card; shift-tab the reverse.
- Escape no longer skips: it leaves the card for the prompt input, the question still waiting with its values and step. Only `Cancel` declines. This holds for a one-field card too.
- A form of one field is the same stepped card with a single step: its field, `Cancel` at the start and `Submit` at the end, with no step tabs, no counter, no `Back` or `Next` and no `Review`, so it looks as today. Its `Submit` checks the field as `Next` checks a step's (it is the step's forward button): never disabled, a press while the field breaks its rules shows the error and sends nothing. Enter in the field is `Submit`.
- Accessibility: the step tabs are a `tablist` of `tab`s, each step a `tabpanel` named by its tab and described by `2 of 4`, and `Review`'s rows a list.
- The dump's card line names the current step of a card with step tabs (`step="KEY" 2/4`, or `step=review`; a one-field card's line reads as before, its `submit=enabled|disabled` now saying whether a press would send), and the focus words gain `question:N:back`, `question:N:next`, `question:N:tab:KEY`, `question:N:tab:review` and `question:N:row:KEY`. `question:N:skip` becomes `question:N:cancel`, and a declined question's dump words `skipped` become `declined` (no e2e case uses them).
- Nothing changes on the wire, in the transcript, in the server or in the notification: the answer is still one `accept` holding every value, sent by `Review`'s `Submit`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: the question card shows a form of several fields one field per step with step tabs and a `Review` step, and a form of one field as the single-step case; field errors on `Next`, on `Review` and on a one-field card's `Submit`; submitting only from the last step; `Cancel` in `Skip`'s place, its footer placement and its `Declined` summary row; escape leaving the card rather than skipping; the zone's keyboard path through a stepped card. New requirements for the steps, the step tabs, moving and jumping between steps, the review step, the keys in the step tabs and in a step's fields, focus, and what a screen reader is given.

## Impact

- `brindle`: `src/agent/model/question.rs` (the step list and the current step, moving and jumping, the step tabs' and review rows' values, the buttons shown, the key-to-command mapping, `summary_words`' `Declined`), `src/agent/model/dump.rs` (`step=`, `declined`), `src/agent/view/question.rs` (one drawing path for every form: one step drawn, the step tabs, the review list, the button row, focus on a step change, the keys), `src/actions.rs` (the `AgentQuestion` key context's ctrl-pagedown and ctrl-pageup), `src/pointer_hook.rs` (`QuestionPart::{Back, Next, Tab, ReviewTab, Row}`, and `Skip` renamed `Cancel`).
- `brindle-ui` (Brindle additions under G32): `TabTrigger::description`, `Item` as one button in a list, `RadioGroup`'s number keys, and a checkbox group's up/down and number keys (design, "Design system").
- Tests: the model's unit tests (moving, jumping, review, the key mapping), the component tests of the additions, the keymap test, the view tests in `src/agent/view/tests/question.rs` (a test per key path), the tree test of the card, and the e2e case `question_answered` (it now steps through `Review`).
- Docs: `docs/reference/debug-hooks.md` (the card line's `step=`, the new focus words), `docs/code-map.md` (the question card), `docs/manual-checks/README.md` (the form's manual check walks the steps with a real keyboard), `ui/README.md` (G32 and its additions).
- `agents-url-elicitation`: its design reuses the card frame and adds its own button set beside the three this change has.
