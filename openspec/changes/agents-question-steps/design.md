# Design

## Context

See `proposal.md` for why. The question card is `agents-form-elicitation`'s (archived 2026-12-12, design decisions 9 and 10):

- **The form.** `brindle_transcript::Form { title, description, fields: Vec<Field> }` (`transcript/src/event.rs`). One question a person sees is one `Field`: Claude's `question_N` with its `question_N_custom` and Codex's `<id>` with its `<id>_note` are already folded into one select with its `Other` row by the decoder (`remote-agent/src/acp/air.rs`). A field's `title` is Claude's short header (`Editor`) and its `description` the question (`Which editor?`). So a field is the natural step, and its title the step's label.
- **The model.** `src/agent/model/question.rs` is GPUI-free: `QuestionDraft { fields, touched, submitted, focused }`, `edit`, `touch`, `values`, `problems`, `shown_problems` (a field's problem once it was left, every one after `Submit`), `can_submit`, and `QuestionReply::{Submit(values), Skip}`. `Questions` on `ChatModel` keeps each waiting question's draft, previews and refusal by entry, made when the question is seen waiting and dropped when it gets its outcome.
- **The view.** `src/agent/view/question.rs`: `card()` draws a `Card` holding a `FieldSet` whose legend is the agent's message, a `FieldGroup` of every field, and the button row `Skip` (outline) and `Submit` (default, disabled while any field breaks its rules) with the refusal's `FieldError`. `QuestionCard::stops` lists every field's controls, then `Skip`, then `Submit` while enabled; the zone splices them after the permissions' stops (`src/agent/view.rs`). Escape in the card skips unless an input method composes (`escape_question`); enter in one of its text inputs submits when it can (`enter_question`). The card is a list item in `MessageScroller`, re-measured by `remeasure_question` when its height changes.
- **The dump.** `src/agent/model/dump.rs`'s `question_lines`: `--- card entry=N submit=…`, then a `--- field …` per field and a `--- preview …` per select showing one.
- **The hit names.** `pointer_hook::QuestionPart::{Skip, Submit, Field, Option, Other, OtherRow, Note}`, printed `question:N:PART`.

Nothing outside the zone changes: the wire's `AGENT_REPLY`, the transcript entry, the core, the summary row and the desktop notification (whose body lists the field titles) stay as they are. ACP has no per-question skip or partial answer, so the form is still answered once, whole.

The words: "step group" is the zone's group of tool calls (`agent-zones`, "Questions in step groups"). This change's "question step" or "step of a question" is a different thing; the specs always say "step of the question" or "the question's steps" for it, and the code names it `QuestionStep`, never `Step`.

## Goals / Non-Goals

**Goals:**

- A form of two or more fields asked one field at a time, in the form's order, with a way back and the whole form sent at the end.
- The same model, answer and outcome as today: only the card's drawing, its stops and two buttons change.
- The card frame (Card, FieldSet and legend, button row, refusal) stays one piece that `agents-url-elicitation` can give its own buttons.

**Non-Goals:**

- A review step listing every answer before `Submit` (D1.2).
- Jumping to a step by its label (D1.3); a clickable row of labels is a further gap.
- New keys for `Back` and `Next` (D1.6).
- A per-question skip (D1.5): ACP's decline covers the whole form.
- Keeping the current step across a Brindle restart or in another client: like the draft, it lives in the zone.
- Stepping the login questionnaire or any other card.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `QuestionStep`, the current step in `QuestionDraft`, `advance`, `back`, `StepHeader` and `StepLabel`, `CardButtons` | GPUI-free model (`fcis R1`, `R5`) | `brindle`, `src/agent/model/question.rs` |
| The card line's `step=` | GPUI-free model | `src/agent/model/dump.rs` |
| `ChatModel`'s question methods gaining Back and Next | GPUI-free model | `src/agent/model/mod.rs` (beside `question_reply`) |
| Drawing one step, the step header, the button row, focus on a step change, re-measuring | shell (entity) | `src/agent/view/question.rs` |
| `QuestionPart::{Back, Next}` and their printed words | shell (debug hooks) | `src/pointer_hook.rs` |
| The step header's parts, once the gap is answered | component (only if the answer needs a Brindle addition) | `brindle-ui`, `ui/src/components/` |

No crate reference changes, no new module joins `PURE_MODULES` (`question.rs` is already a pure model file), and no band changes (`ports R15`).

## Decisions

### 1. The current step is a field's key (`types R1`, `R3`, `R7`)

`QuestionDraft` gains `step: QuestionStep`:

```rust
pub enum QuestionStep {
    /// A form of one field: no steps, today's card.
    Whole,
    /// A form of two or more fields: the key of the field shown.
    At(String),
}
```

`QuestionDraft::new` makes `Whole` for a one-field form and `At(first key)` otherwise, so a one-field form can't hold a step and a stepped form can't lack one (`types R1`). The step is the field's key, not an index (`types R3`): keys are stable within a form, and every lookup goes by key as `fields` and `touched` already do. The form never changes while its question waits (a question's form is fixed at arrival), so the key always names one of its fields; a key the form doesn't hold (which can't arise) is read as the first field.

The rest of the draft is untouched: `fields`, `touched` and `focused` keep every field's state whichever step shows, so `Back` and `Next` lose nothing (D1.2).

### 2. Moving between steps (`fcis R1`, `R9`)

Pure functions on the form and draft, unit-tested in the same file (`fcis R8`):

```rust
pub enum Advance {
    /// The next step is shown.
    Moved { to: String },
    /// The step's field breaks its rules: it is touched so its error
    /// shows, and the step stays.
    Held { key: String },
    /// The last step: the caller submits (as Submit does today).
    Last,
}

pub fn advance(form: &Form, draft: &mut QuestionDraft) -> Advance;
pub fn back(form: &Form, draft: &mut QuestionDraft) -> Option<String>; // the step moved to; None on the first
```

`advance` checks only the current field, with the per-field check `problems` already makes (D1.4): an optional field left empty has no problem, so it passes. `Held` touches the field so `shown_problems` shows its error at once. `Last` is returned only from the last step; the view's `Next` never shows there, but enter in the last step's text input goes through `advance` too and then submits as `Submit` does, so one path decides. `back` never checks anything and never touches. `Whole` makes `advance` return `Last` and `back` return `None`, so a one-field card's enter keeps today's meaning.

`Submit` on a stepped card follows `Next`'s rule rather than today's disabled state: it is never disabled, and a press with the last step's field breaking its rules touches it (the error shows) and sends nothing. The earlier steps can't break theirs: `Next` passed each, and a field emptied after `Back` can't be passed again. The press still checks the whole form (`submit(form, draft) -> Submit::{Send(values), Held { key }}`), and should a field of an earlier step break its rules after all, it shows that step with its error, so no press is ever refused with nothing to see. A one-field card keeps today's rule (disabled while its field breaks its rules).

### 3. What the card shows (`fcis R1`, `R10`)

The view asks the model, rather than deciding:

```rust
pub struct StepHeader { pub index: usize, pub of: usize, pub labels: Vec<StepLabel> } // index from 1
pub struct StepLabel { pub key: String, pub title: String, pub state: StepState }
pub enum StepState { Current, Answered, Unanswered }

pub enum CardButtons {
    /// A one-field form, as today.
    SkipSubmit { submit: bool },
    /// A stepped form: Back (disabled on the first step), then Next, or
    /// Submit on the last.
    Stepped { back: bool, forward: Forward },
}
pub enum Forward { Next, Submit }

pub fn step_header(form: &Form, draft: &QuestionDraft) -> Option<StepHeader>; // None for Whole
pub fn card_buttons(form: &Form, draft: &QuestionDraft) -> CardButtons;
pub fn shown_fields<'a>(form: &'a Form, draft: &QuestionDraft) -> Vec<&'a Field>; // the step's, or all for Whole
```

A label's title is the field's title, else its key, as the field's label is today. A step is `Answered` when its field holds a value that `values` would send and breaks no rule: an optional field left empty is `Unanswered` (no check), whichever step was passed. `Current` wins over `Answered`.

`CardButtons` is a closed enum so the URL variant of `agents-url-elicitation` adds a third arm (`OpenDecline`) and every `match` must handle it (`types R2`, `R12`: no arm is added for it now).

### 4. The view (`process R13`, `R14`; `design R5`)

- `card()` draws the same `Card` > `FieldSet` with the agent's message as its legend. For `Stepped`, the step header comes under the legend, then the fields of `shown_fields` (one), then the button row `Skip` | `Back` | `Next` or `Submit`, and the refusal under it as today. Every control of every field still has its focus handle and its `Entity<TextInput>` kept in `QuestionCard`, so a step's typed text and IME state survive a step change; only the current step's are drawn.
- `QuestionCard::stops` lists the current step's controls, then `Skip`, then `Back` while enabled, then `Next` or `Submit` (neither is ever disabled on a stepped card): tab and shift-tab move through one step, never into a hidden field (`Keyboard path through an agent zone` keeps its order: the card's stops after the permissions').
- `Next` and enter call `ChatModel`'s advance for the entry. On `Moved` the view focuses the new step's first control and calls `remeasure_question`; on `Held` it keeps focus in the field and re-renders (the error shows); on `Last` it submits through `submit`, as a press of `Submit` does. `Back` moves and focuses the previous step's first control, and re-measures. `Skip` and escape are unchanged.
- The step's first control is the first stop `stops` lists for it: a text input, a checkbox, or the chosen option of a select (else its first option), as tab reaches a select today.
- A step change re-measures one list item (`MessageScroller` splices only it, `ui/README.md`'s constraint), so nothing above the card moves. When the new step is taller or shorter the card's own bottom moves; the focused control is kept in view by "A focused question control is in view" as today.
- No work moves onto the UI thread: a step change is a draft update and a re-measure.

Enter keeps its present binding and handler (`enter_question`); only what it calls changes. No key is added (D1.6), so `ui/src/actions.rs` and the keymap are untouched.

### 5. Accessibility (`design R9`)

The card stays a group named by the agent's message. The step header's `2 of 4` is text in the field set, read after the legend, and each step label's state is in its text for a screen reader (`Editor, answered`). The tree test for the card (`src/test_support/a11y.rs`) pins the stepped card's tree: the legend, the header text, the one field's controls, and the three buttons with `Back` disabled on the first step. `Back` and `Next` are `brindle-ui` Buttons named by their words.

### 6. The dump and the hit names (`testing R2`)

- The card line gains ` step=KEY N/M` for a stepped card (none for a one-field card, so a one-field dump reads as before): `--- card entry=2 submit=disabled step="name" 2/3`. Every `--- field` line is still printed for every field, so e2e cases can wait on any field's draft whichever step shows.
- `QuestionPart::Back` and `QuestionPart::Next` print `back` and `next`, so `question:N:back` and `question:N:next` are focus words and `@question:N:next` an element for `--click`. Next is named whether or not the field is valid (it is never disabled); `Back` only while enabled.
- `docs/reference/debug-hooks.md` gains both in the same change.

### 7. Failures shown where they belong (`railway R6`)

None is new. A server refusal of the reply still shows beside the last step's buttons (the card's refusal line), and a press of `Submit` sends again. Another client answering, the agent withdrawing, a trim or a stopped turn collapse the card to its summary row mid-step as they collapse it today: the draft, and with it the step, is dropped.

### 8. Tests (`testing R1`, `R13`, `R19`)

- **Unit tests** in `src/agent/model/question.rs`: a one-field form is `Whole`; `advance` moves through three fields in order; `Held` on a required empty field, with the error then shown; an optional empty field passes; `Last` on the last step; `back` keeps every field's value and touches nothing; `back` on the first step is `None`; `step_header`'s labels (`Current`, `Answered`, `Unanswered` for an optional empty field passed); `card_buttons` on the first, a middle and the last step, and for `Whole`; `submit` sending every value, and holding on a last field that breaks its rules.
- **View tests** in `src/agent/view/tests/question.rs` (a GPUI test window): a three-field form draws only its first field and `1 of 3`; `Next` moves focus to the second field's first control; enter in a text input advances; `Next` on a required empty field shows its error and keeps focus; `Back` shows the first field with its typed text; tab from the prompt reaches the current step's first control; the last step shows `Submit` and sends every value; escape on the second step skips; a one-field form draws as today. Existing tests that assume every field shows are moved to a one-field form or walk the steps.
- **Tree test:** the stepped card's tree (decision 5).
- **e2e:** `question_answered` (`tests/e2e/cases/agent.rs`) fills its three-field form step by step, clicking `@question:2:next` between fields and waiting on `step=` in the card line; `question_withdrawn` is unchanged. No new e2e case: the steps are the zone's model and view, which the view tests reach (`testing R13`).
- **Manual check:** `docs/manual-checks/README.md`'s form check walks the steps with real keys and a pointer, IME in a step's input, and Orca reading `2 of 3` and the labels.

### 9. `agents-url-elicitation`

Its proposal draws a URL request in "the same question card with Open and Decline". This change keeps the card frame (Card, FieldSet and legend, button row, refusal line) independent of the fields, and puts the buttons behind `CardButtons`. A URL request is one step with no field, so it never steps; its design adds its arm. Its proposal needs no edit now; its design cites this decision.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The card, legend and the one field shown | Card, https://ui.shadcn.com/docs/components/card, and Field (`FieldSet`, `FieldLegend`, `FieldLabel`, `FieldDescription`, `FieldError`), https://ui.shadcn.com/docs/components/field | none (as today) |
| `Back` and `Next` | Button (`outline` for Back, `default` for Next), https://ui.shadcn.com/docs/components/button | none |
| `Skip` and `Submit` | Button (`outline`, `default`), https://ui.shadcn.com/docs/components/button | none (as today; `Submit` takes `Next`'s place on the last step) |
| The step header: `2 of 4` and a label per step with a check once answered | no counterpart: shadcn/ui has no Stepper at the pinned reference, and AI Elements has no multi-question pattern | **gap to approve, G32** (D1.3, not built until answered). Proposed, from shadcn/ui parts: `2 of 4` as a muted `FieldDescription` (https://ui.shadcn.com/docs/components/field) under the legend, and a row of outline `Badge`s (https://ui.shadcn.com/docs/components/badge), one per step holding its label, the current step's at full strength and the others muted, an answered step's led by a check icon, cut with an ellipsis when the row is too narrow. Not clickable. The muted and check-led badge would be Brindle additions to Badge (`design R8`). Alternatives for the user: (a) the `2 of 4` text alone, which needs no gap; (b) a read-only `TabList` (https://ui.shadcn.com/docs/components/tabs) as Claude's CLI draws its headers, a gap that would grow toward clickable labels later |

Considered and not taken: `Progress` (https://ui.shadcn.com/docs/components/progress) as the header, which shows how far but not which question; and AI Elements' Confirmation, which has fixed actions and no fields.

## Risks / Trade-offs

- [The card's height changes from step to step, so the chat's bottom moves under the person] → one item is re-measured and nothing above moves; the focused control is kept in view by the existing rule. A fixed height (the tallest step's) would need every step laid out, which gpui's list doesn't give cheaply.
- [A person who skipped past an optional field can't tell at the last step what they left empty] → its label has no check; there is no review step by decision D1.2.
- [The e2e case and many view tests assume every field shows] → tasks move them in the same group as the view change.
- [Two forms waiting at once (Codex) each have their own steps] → the step is per draft, by entry, so they never mix.
- [An `Other` row's text in a hidden step keeps its IME state] → the inputs aren't dropped when hidden; a composition can't be under way in a hidden input, because a step change moves focus.

## Migration Plan

Nothing to migrate: no wire, state file or config changes. A one-field form looks as before.

## Open Questions

- G32, the step header (Design system): the proposed badges row, the `2 of 4` text alone, or a read-only tab list. The behaviour, specs and tasks are the same for each; only the header's drawing differs.
