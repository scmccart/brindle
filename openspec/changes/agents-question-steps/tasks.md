# Tasks

Before starting:
- G32 (the step header, design "Design system") must be answered by the user. Tasks 3.2 and 3.3 draw what the answer chooses; the rest doesn't depend on it. Re-check that G32 is still free in `ui/README.md`'s gap list and in the open changes' designs.
- `agents-session-wording` is meant to land first: the delta spec here says "the chat" for the list of messages. If it hasn't landed, re-copy the four MODIFIED requirements from `openspec/specs/agent-zones/spec.md` at archive time and keep this change's edits only.
- No wire, transcript, server or config change belongs in this change. If a task seems to need one, stop and raise it as a design issue.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. The model (pure, `src/agent/model/question.rs`)

- [ ] 1.1 Add `QuestionStep::{Whole, At(String)}` to `QuestionDraft` (design decision 1): `QuestionDraft::new` makes `Whole` for a one-field form and `At(first key)` otherwise. Verify with unit tests that a one-field form is `Whole`, a three-field form starts at its first key, and every `match` on it names both variants (`types R2`).
- [ ] 1.2 Add `advance`, `back` and `submit` with `Advance::{Moved, Held, Last}` and `Submit::{Send, Held}` (decision 2). Verify with unit tests: three fields stepped in order; `Held` on a required empty field touching it so `shown_problems` shows it; an optional empty field passing; `Last` on the last step and for `Whole`; `back` keeping every value and touching nothing; `back` on the first step `None`; `submit` sending every field's value and holding on a last field that breaks its rules.
- [ ] 1.3 Add `step_header`, `StepLabel`, `StepState::{Current, Answered, Unanswered}`, `card_buttons` with `CardButtons::{SkipSubmit, Stepped}` and `Forward::{Next, Submit}`, and `shown_fields` (decision 3). Verify with unit tests: `None` for `Whole`; `1 of 3` with the labels' titles (a field with no title by its key); `Answered` for a valid value, `Unanswered` for an optional field left empty, `Current` over `Answered`; the buttons on the first (Back disabled), a middle and the last step; one field shown per step and every field for `Whole`.
- [ ] 1.4 Give `ChatModel` the entry-level calls the view makes (beside `question_reply` in `src/agent/model/mod.rs`): advance, back and submit for a waiting question, each a no-op for a question with no draft. Verify with unit tests that two waiting questions step independently, and that a question collapsing mid-step drops its step with its draft.
- [ ] 1.5 Add ` step=KEY N/M` to the card line in `src/agent/model/dump.rs`'s `question_lines` for a stepped card only (decision 6), and the `back` and `next` words to `pointer_hook::QuestionPart` (`src/pointer_hook.rs`) with their `Display`. Verify with unit tests of the card line for a one-field card (as before) and a stepped card on its second step, and of the two printed words; update `docs/reference/debug-hooks.md` (the card line, `question:N:back`, `question:N:next`) in the same commit.

## 2. The card (shell, `src/agent/view/question.rs`)

- [ ] 2.1 Draw a stepped card (decision 4): the `Card` > `FieldSet` frame and legend as today, the step header's place (a plain `FieldDescription` reading `N of M` until G32 is answered, Field https://ui.shadcn.com/docs/components/field), the fields of `shown_fields`, and the button row from `card_buttons` with `Back` (Button `outline`) and `Next` (Button `default`), https://ui.shadcn.com/docs/components/button; keep every field's inputs and focus handles in `QuestionCard` whichever step shows. Verify with view tests in `src/agent/view/tests/question.rs`: a three-field form draws only its first field, `1 of 3`, `Skip`, a disabled `Back` and `Next`; the last step draws `Submit` and no `Next`; a one-field form draws as today.
- [ ] 2.2 Make `QuestionCard::stops` list the current step's controls, `Skip`, `Back` while enabled, then `Next` or `Submit`; wire `Next`, `Back` and enter (`enter_question`) to the model's calls; focus the new step's first control and call `remeasure_question` on a move. Verify with view tests: tab from `Name` reaches `Skip` then `Next` and no hidden field; `Next` focuses the second step's first control; enter in a text input advances without sending; `Next` on a required empty field shows its error and keeps focus; `Back` shows the first field with its text and focuses it; tab from the prompt reaches the current step's first control; `Submit` on the last step sends one `accept` holding every value; escape on the second step sends `decline`; a card scrolled away and back keeps its step.
- [ ] 2.3 Move or rewrite the existing view tests that assume every field of a multi-field form shows at once: each either uses a one-field form or walks the steps. Verify `cargo test -p brindle agent::view` passes.
- [ ] 2.4 Pin the stepped card's accessibility tree in `src/test_support/a11y.rs` (decision 5): the group named by the message, the header's text after the legend, one field's controls, `Back` disabled on the first step. Verify the tree test passes and `cargo test -p brindle --test architecture` (`ui_components_set_semantics`, `agent_views_compose_only`) passes.

## 3. The step header (after G32 is answered)

- [ ] 3.1 Record the user's answer to G32 in design.md's "Design system" table and in `ui/README.md`'s gap list (with the date), and, if the answer needs it, the Brindle additions it makes (a muted and a check-led `Badge`, `design R8`) in `ui/README.md`'s "Brindle additions". Verify `cargo test -p brindle --test architecture` (`brindle_additions_are_listed`) passes.
- [ ] 3.2 Build what G32's answer chose: for the proposed row, the additions to `ui/src/components/badge.rs` (Badge, https://ui.shadcn.com/docs/components/badge) marked `//! Brindle addition (G32): …`, with their gallery entry and component tests in a GPUI test window; for the `N of M` text alone, nothing in `brindle-ui`. Verify the component tests pass.
- [ ] 3.3 Draw the step header from `step_header` in the card (labels not clickable, an answered step's mark, a label cut when the row is narrow). Verify with view tests: the third step of `Editor`, an optional `Shell` left empty and `Theme` shows `3 of 3`, `Editor` marked answered, `Shell` unmarked, `Theme` current; a click on a label changes nothing; and the tree test of 2.4 updated with the labels' text.

## 4. End to end, manual checks and docs

- [ ] 4.1 Update the e2e case `question_answered` (`tests/e2e/cases/agent.rs`): fill each step, click `@question:2:next` between them, wait on the card line's `step=` before each field, and submit on the last step; `question_withdrawn` stays as is. Verify with `BRINDLE_E2E=1 scripts/with-xvfb cargo test --test e2e question_` run from a `systemd-run --user --scope`.
- [ ] 4.2 Update `docs/manual-checks/README.md`'s form check (and `scripts/play-agent-question.sh` if its rounds need a multi-field form): walk the steps with real keys and a pointer, IME in a step's input with escape cancelling the composition only, and Orca reading the legend, `2 of 3` and each label's state. Verify by reading the steps against the built card.
- [ ] 4.3 Update `docs/code-map.md`'s entry for the question card (the step in the draft, the stepped stops, the buttons enum and its place for `agents-url-elicitation`). Verify by reading it against the code.

## 5. Integration

- [ ] 5.1 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing the agent-zones delta into the main spec.
- When `agents-url-elicitation` is designed, its design cites decision 9 here and adds its arm to `CardButtons`.
