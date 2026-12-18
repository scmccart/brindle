# Proposal

**Depends on:** nothing unbuilt. It reshapes the question card of `agents-form-elicitation` (archived 2026-12-12) as it is on main. It is written in the words of `agents-session-wording` ("the chat" for the list of messages), which should land first.
**Next:** `agents-url-elicitation` (proposal only) shows its URL request in the same card frame as a card of its own buttons; this change keeps the frame generic for it.

**Status: proposal, design, specs and tasks written; decided overnight 2026-12-17, for the user's review.** The six decisions D1.1 to D1.6 of the feedback batch (one field per step from two fields up, no review step, step labels not clickable, Next checks the step's field, Skip declines the whole form on every step, no new keys) are the design. The step header is a gap to approve (design, "Design system"); nothing of it is built until the user answers.

## Why

An agent's `ask_questions` form (Claude's `AskUserQuestion`, Codex's `request_user_input`) is drawn today as one card holding every question at once. Every other agent interface (the Claude CLI, Codex, the editors) shows a form of several questions as a stepped wizard, one question at a time with its header, and the long card reads poorly in a narrow zone: a person scrolls inside the chat to reach the third question, and the option previews of one question push the next out of view.

## What Changes

- A waiting form of two or more fields is shown one field per step: a step header reading `2 of 4` with a label per step (the field's title, a check once the step is answered), only the current step's field, and the buttons `Skip`, `Back` and `Next`, with `Submit` in `Next`'s place on the last step.
- `Next` checks the current step's field: when it breaks its rules, the error shows under it and the step stays. An optional field left empty passes. `Back` keeps every answer typed so far.
- A form of one field keeps today's card: its field, `Skip` and `Submit`.
- `Skip` stays on every step and declines the whole form (ACP has no per-question skip). Escape still skips.
- No new key bindings: enter in a step's text input means `Next`, and `Submit` on the last step; tab moves through the current step's controls and the buttons, as today.
- Step labels are shown, not clickable (a clickable row of labels would be a further gap).
- The dump's card line names the current step (`step=KEY 2/4`), and the focus line gains `question:N:back` and `question:N:next`.
- Nothing changes on the wire, in the transcript, in the server or in the notification: the answer is still one `accept` holding every value, sent by the last step's `Submit`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: the question card shows a form of several fields one field per step, with a step header, `Back` and `Next`; field errors show on `Next`; submitting and skipping a stepped card; tab reaching the current step's first control. New requirements for the steps, moving between them and the step header.

## Impact

- `brindle`: `src/agent/model/question.rs` (the current step, moving between steps, the step header's values, the buttons shown), `src/agent/model/dump.rs`, `src/agent/view/question.rs` (one step drawn, the button row, focus on a step change), `src/pointer_hook.rs` (`QuestionPart::{Back, Next}`).
- `brindle-ui`: only once the step header's gap is answered, and only if the answer needs a Brindle addition (design, "Design system").
- Tests: the model's unit tests, the view tests in `src/agent/view/tests/question.rs`, the tree test of the card, and the e2e case `question_answered` (it fills a three-field form, so it now presses `Next`).
- Docs: `docs/reference/debug-hooks.md` (the card line's `step=`, the new focus words), `docs/code-map.md` (the question card), `docs/manual-checks/README.md` (the form's manual check walks the steps), `ui/README.md` (the gap, once approved).
- `agents-url-elicitation`: its design reuses the card frame and adds its own button set beside the two this change has.
