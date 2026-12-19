# Design

## Context

See `proposal.md` for why. The question card is `agents-form-elicitation`'s (archived 2026-12-12, design decisions 9 and 10):

- **The form.** `brindle_transcript::Form { title, description, fields: Vec<Field> }` (`transcript/src/event.rs`). One question a person sees is one `Field`: Claude's `question_N` with its `question_N_custom` and Codex's `<id>` with its `<id>_note` are already folded into one select with its `Other` row by the decoder (`remote-agent/src/acp/air.rs`). A field's `title` is Claude's short header (`Editor`) and its `description` the question (`Which editor?`). So a field is the natural step, and its title the step's tab label.
- **The model.** `src/agent/model/question.rs` is GPUI-free: `QuestionDraft { fields, touched, submitted, focused }`, `edit`, `touch`, `values`, `problems`, `shown_problems` (a field's problem once it was left, every one after `Submit`), `can_submit`, and `QuestionReply::{Submit(values), Skip}`. `Questions` on `ChatModel` keeps each waiting question's draft, previews and refusal by entry, made when the question is seen waiting and dropped when it gets its outcome.
- **The view.** `src/agent/view/question.rs`: `card()` draws a `Card` holding a `FieldSet` whose legend is the agent's message, a `FieldGroup` of every field, and the button row `Skip` (outline) and `Submit` (default, disabled while any field breaks its rules) with the refusal's `FieldError`. Every text input in the card is one line (`Input`: text, number, the `Other` row's input and the note box). `QuestionCard::stops` lists every field's controls, then `Skip`, then `Submit` while enabled; the zone splices them after the permissions' stops (`src/agent/view.rs`). Escape in the card skips unless an input method composes (`escape_question`, on `AgentCancel`); enter in one of its text inputs submits when it can (`enter_question`, an `on_key_down`). The card is a list item in `MessageScroller`, re-measured by `remeasure_question` when its height changes.
- **The components.** `brindle-ui`'s `TabList` and `TabTrigger` (`ui/src/components/tabs.rs`) are shadcn's Tabs over Radix's roving focus: one Tab stop resting on the active trigger, left and right activate the previous and next trigger (automatic activation, wrapping), home/PageUp and end/PageDown the ends, enter, space and escape left to the owner, a press activates without moving focus and tells the owner it was the pointer or the keyboard (`TabActivate::by`). `RadioGroup` is Radix's: one stop, up/left and down/right move and choose, space chooses. A multi-select is a column of `Checkbox`es, each its own stop. `Item` takes no focus and, plain, has no role; `remotes-named` (G34, landed) gave it two independent optional fields, `Item::option(ItemOption)` (an option of a listbox) and `ItemGroup::listbox(name)` (the listbox), which decision 15 folds with this change's additions into one closed role each.
- **The keymap.** `src/actions.rs`: ctrl-pagedown and ctrl-pageup are `NextTab` and `PrevTab` in `Workspace`, and the settings dialog's section keys in `SettingsDialog`; alt-arrows are `FocusZone*` in `ZoneTree` (and `SettingsMove*` in the dialog); escape is `AgentCancel` in `AgentZone`. No binding in `brindle-ui`'s `TextInput` context uses ctrl-pageup, ctrl-pagedown or a digit with no modifier.
- **The dump.** `src/agent/model/dump.rs`'s `question_lines`: `--- card entry=N submit=…`, then a `--- field …` per field and a `--- preview …` per select showing one.
- **The hit names.** `pointer_hook::QuestionPart::{Skip, Submit, Field, Option, Other, OtherRow, Note}`, printed `question:N:PART`.

Nothing outside the zone changes: the wire's `AGENT_REPLY`, the transcript entry, the core and the desktop notification (whose body lists the field titles) stay as they are. The summary row changes only its word for a declined question, `Skipped` to `Declined` (decision 14). ACP has no per-question skip or partial answer, so the form is still answered once, whole.

The words: "step group" is the zone's group of tool calls (`agent-zones`, "Questions in step groups"). This change's "question step" or "step of a question" is a different thing; the specs always say "step of the question" or "the question's steps" for it, and the code names it `QuestionStep`, never `Step`. "Step tabs" is the row of G32 badges.

## Goals / Non-Goals

**Goals:**

- A form of two or more fields asked one field at a time, in the form's order, with a way back, a jump to any field, a last `Review` step listing every answer, and the whole form sent from there.
- Every part of it reachable and operable from the keyboard alone, with no key that takes text editing from a field, and no focus trap.
- The same answer and outcome as today: only the card's drawing, its stops, its keys and three buttons change.
- One model and one drawing path for every form: a one-field form is the single-step case of the stepped card.
- The card frame (Card, FieldSet and legend, button row, refusal) stays one piece that `agents-url-elicitation` can give its own buttons.

**Non-Goals:**

- A per-question skip: ACP's decline covers the whole form, so the card's one decline button is `Cancel`, which reads as leaving the whole form, not `Skip`, which reads as passing one question (the user's decision of 2026-12-18, replacing D1.5's `Skip`; decision 14).
- Step tabs or a `Review` for a one-field form (D1.4, the user's answer of 2026-12-18): it is the stepped card's single-step case, not a second form.
- Auto-advancing when an option is chosen (decision 5).
- Keeping the current step across a Brindle restart or in another client: like the draft, it lives in the zone.
- Stepping the login questionnaire or any other card.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `QuestionStep`, `steps`, moving (`next`, `back`), jumping (`jump`, `neighbour`), `submit`, `step_tabs`, `review_rows`, `card_buttons`, `first_stop` | GPUI-free model (`fcis R1`, `R5`) | `brindle`, `src/agent/model/question.rs` |
| `question_key`, the mapping of a key in a place of the card to a `QuestionCommand` | GPUI-free model (`fcis R1`) | `src/agent/model/question.rs` |
| The card line's `step=`; the `declined` words of a declined question's lines | GPUI-free model | `src/agent/model/dump.rs` |
| The summary row's `Declined` (`summary_words`, which writes `Skipped` today) | GPUI-free model | `src/agent/model/question.rs` |
| `ChatModel`'s entry-level calls (next, back, jump, submit) | GPUI-free model | `src/agent/model/mod.rs` (beside `question_reply`) |
| The `AgentQuestion` key context's actions and bindings | shell (keymap) | `src/actions.rs` |
| Drawing one step, the step tabs, the review list, the button row, the keys' handlers, focus on a step change, re-measuring | shell (entity) | `src/agent/view/question.rs` |
| `QuestionPart::{Back, Next, Tab, ReviewTab, Row}` and their printed words | shell (debug hooks) | `src/pointer_hook.rs` |
| `TabTrigger::description`, `Item` as one button (the `ItemRole::Button` arm) and an item group as a list (the `GroupRole::List` arm), `RadioGroup`'s number keys, a checkbox group's keys (G32) | components | `brindle-ui`, `ui/src/components/` |

No crate reference changes, no new module joins `PURE_MODULES` (`question.rs` is already a pure model file), and no band changes (`ports R15`). The additions are generic (a trigger's description, a button row, keys on a group): `brindle-ui` learns nothing of questions (`ports R2`).

## Decisions

### 1. The current step (`types R1`, `R3`, `R7`)

Every question form is one stepped card (the user's decision of 2026-12-18: one form to maintain, not two). A form of one field is its single-step case, not a mode of its own: there is no `Whole` variant, and no function branches on "one field" as a different form. What shows is derived from the form's step list.

`QuestionDraft` gains a private `step: QuestionStep`:

```rust
pub enum QuestionStep {
    /// The key of the field shown.
    Field(String),
    /// The review of every answer: in the step list only from two fields up.
    Review,
}

/// The form's steps in order: a `Field` per field, then `Review` when the
/// form has two or more fields. The one source of every move.
pub fn steps(form: &Form) -> Vec<QuestionStep>;
```

`steps` is the single rule: `[Field(k1), …, Field(kn), Review]` for n ≥ 2, `[Field(k1)]` for one field. `QuestionDraft::new` starts at `steps(form)[0]`, and `next`, `back`, `jump` and `neighbour` move only to a member of `steps(form)`, so a one-field draft can never hold `Review` (`types R1`): the field is private, and every write goes through those functions. A `jump` to a step the list doesn't hold (`Review` on a one-field form, which no control offers) leaves the step where it is. Everything else the card shows is a pure function of the draft that reads the step list (decision 3): with one step there is nothing to tab between and nothing to step to, so the step tabs, the counter, `Back` and `Next` are absent and the last step's forward button, `Submit`, sits on the field's step. The step is the field's key, not an index (`types R3`): keys are stable within a form, and every lookup goes by key as `fields` and `touched` already do. The form never changes while its question waits, so the key always names one of its fields; a key the form doesn't hold (which can't arise) is read as the first field.

Rejected: a `Whole` variant or a `has_review` flag beside the step. Either is a second form every function would branch on, and a flag could disagree with the field count.

The rest of the draft is untouched: `fields`, `touched` and `focused` keep every field's state whichever step shows, so moving loses nothing.

### 2. Moving and jumping (`fcis R1`, `R9`)

Pure functions on the form and draft, unit-tested in the same file (`fcis R8`):

```rust
pub enum Next {
    /// The step's field passes: the following step in `steps` (Review after
    /// the last field when the list holds it).
    Moved(QuestionStep),
    /// The step's field breaks its rules: it is touched so its error shows,
    /// and the step stays.
    Held { key: String },
    /// The step's field passes and it is the last step (a form of one
    /// field): the caller submits, as enter does today.
    Submit,
}

pub enum Direction { Previous, Following }

pub fn next(form: &Form, draft: &mut QuestionDraft) -> Next;
pub fn back(form: &Form, draft: &mut QuestionDraft) -> Option<QuestionStep>; // None on the first step
pub fn jump(form: &Form, draft: &mut QuestionDraft, to: QuestionStep) -> QuestionStep; // stays on a step not in `steps`
pub fn neighbour(form: &Form, draft: &mut QuestionDraft, direction: Direction) -> QuestionStep; // wraps; stays on a single step

pub enum Submit {
    Send(BTreeMap<String, Value>),
    /// A field breaks its rules: every field is touched, the step stays, and
    /// the caller focuses `focus`.
    Held { first: String, focus: HeldFocus },
}
pub enum HeldFocus {
    /// On Review: the first invalid field's row.
    Row,
    /// On a field's step (a form of one field): the field itself.
    Field,
}
pub fn submit(form: &Form, draft: &mut QuestionDraft) -> Submit;
```

- **`next` checks; jumps don't.** `next` (the `Next` button, enter in a field) checks only the current field with the per-field check `problems` already makes (D1.4): an optional field left empty passes. It moves to the following step of `steps`: from the last field to `Review` when the list holds it, else (one field) it returns `Submit` and the caller submits. On `Review` it is never called (there is no `Next`). `back` never checks; from `Review` it goes to the last field, and on the first step (the only one, for one field) it returns `None`.
- **Jumping forward past an invalid field is allowed** (the user's recommendation, 2026-12-18). `jump` (a step tab, a review row) and `neighbour` (the tab list's arrows, ctrl-pagedown and ctrl-pageup) move to any step without checking, because they are navigation a person chose, and a check there would make a person who wants to answer the third question first unable to. Leaving a field touches it, as leaving it by tab does today, so its error and its tab's error mark show; `Review` shows every problem left, and `Submit` holds on them. `neighbour` wraps, as the tab list's arrows do (one rule for both).
- **`submit`** is reached only from the last step: `Review`, or the field's step of a one-field form. `Submit` is never disabled, on either: a press while any field breaks its rules sets `submitted` (so every error shows), sends nothing, and returns `Held { first, focus }`, the form's first such field, with `Row` on `Review` (the view focuses its review row) and `Field` on a field's step (focus stays in the field, as `Next`'s `Held` keeps it). So a one-field card's `Submit` follows the stepped card's one rule, the forward button checks, rather than today's disabled `Submit`: one rule for every card, and a press never does nothing silently.

### 3. What the card shows (`fcis R1`, `R10`)

The view asks the model, rather than deciding:

```rust
pub struct StepTabs { pub tabs: Vec<StepTab>, pub active: usize, pub counter: Counter }
pub enum StepTab {
    Field { key: String, title: String, mark: StepMark },
    Review,
}
pub enum StepMark { Answered, Invalid, Unanswered }
pub enum Counter { Field { index: usize, of: usize }, Review { answered: usize, of: usize } } // index from 1

pub struct ReviewRow { pub key: String, pub title: String, pub answer: ReviewAnswer }
pub enum ReviewAnswer { Value(String), NoAnswer, Problem(FieldProblem) }

pub enum CardButtons {
    /// A field's step: Cancel at the row's start; at its end Back unless the
    /// form has one step, then Next, or Submit on the last step (a one-field
    /// form's only step).
    Field { back: Back, forward: Forward },
    /// The review step: Cancel at the start; Back, Submit at the end.
    Review,
}
pub enum Back { Absent, Disabled, Enabled } // Absent: one step; Disabled: the first of several
pub enum Forward { Next, Submit }           // Submit never disabled (decision 2)

pub fn step_tabs(form: &Form, draft: &QuestionDraft) -> Option<StepTabs>; // None when `steps` holds one step
pub fn review_rows(form: &Form, draft: &QuestionDraft) -> Vec<ReviewRow>; // drawn only on Review
pub fn card_buttons(form: &Form, draft: &QuestionDraft) -> CardButtons;
pub fn shown_fields<'a>(form: &'a Form, draft: &QuestionDraft) -> Vec<&'a Field>; // the step's field, none on Review
```

Each reads the step list, so a one-field form needs no case of its own: `step_tabs` is `None` because one step has nothing to tab between (and with it the counter), `card_buttons` is `Field { back: Absent, forward: Submit }` because the only step is both first and last, and `shown_fields` is its field. `Forward::Submit` on a field's step and `Back::Absent` arise only from a one-step list, and `Review` only from a longer one, by construction of `steps`.

- A tab's title is the field's title (Claude's header), else `Question N` by its place in the form: a field's key (`question_2`, a Codex id) is a machine name, too long and unclear for a tab.
- `StepMark`: `Answered` when the field holds a value `values` would send and breaks no rule; `Invalid` when it breaks its rules and its error shows (`shown_problems`: left, held by `Next`, or after `Submit`); else `Unanswered` (an optional field left empty, or one not yet reached). Which tab is current is `active`, apart from the mark, so a current answered field keeps its check.
- `Counter`: on a field's step, `2 of 4` counting fields only (`Review` isn't a question); on `Review`, `3 of 4 answered`.
- `ReviewAnswer`: `Value` is the field's value as a person reads it (a choice's title, not its value; `Yes`/`No` for a boolean; a multi-select's titles joined with commas; an `Other` row's text); `NoAnswer` for an optional field left empty; `Problem` for a field that breaks its rules (a required one left empty included), shown on `Review` whether or not the field was touched.
- `CardButtons` is a closed enum so the URL variant of `agents-url-elicitation` adds its own arm (`OpenDecline`) and every `match` must handle it (`types R2`, `R12`: no arm is added for it now).

### 4. Keys: one pure mapping (`fcis R1`, `types R2`)

Every key the card handles goes through one pure function, tested by table:

```rust
pub enum KeyPlace {
    StepTabs,                        // the tab list (focus on the active trigger)
    TextInput,                       // a field's input, the Other row's input, the note box
    Choices,                         // a single-select's radio group, or a multi-select's checkbox
    Button,                          // Back, Next, Submit, Cancel
    ReviewRow,
}
pub enum QuestionCommand {
    Next,                // check the step, move on (Review after the last field)
    Step(Direction),     // neighbour, no check
    EnterStep,           // focus the active step's first control
    Leave,               // focus the prompt input; nothing sent
}
pub fn question_key(place: KeyPlace, keystroke: &Keystroke, composing: bool) -> Option<QuestionCommand>;

// The keys the card's context binds to actions (escape, ctrl-pagedown, ctrl-pageup) reach the
// model by the action, wherever focus is in the card, and share question_key's composing rule:
pub enum CardAction { NextStep, PreviousStep, Escape }
pub fn card_action(action: CardAction, composing: bool) -> Option<QuestionCommand>;
```

`question_key` maps those three keys through `card_action`, so the table below is one mapping. `None` means the key goes on to the focused control (a text input's editing, a radio group's arrows, a button's enter and space, the tab list's own arrows and home/end). While an input method composes, every key is `None` (the composition keeps enter and escape, as today). What maps to what, and why:

| Key | Place | Command | Why |
| --- | --- | --- | --- |
| ctrl-pagedown / ctrl-pageup | anywhere in the card | `Step(Following)` / `Step(Previous)` | The WAI-ARIA tab panel's keys for the next and previous tab from inside a panel (APG 1.0 tabpanel), and already Brindle's "next section" in the settings dialog (`SettingsDialog`). No `TextInput` binding uses them, so they take nothing from editing. Bound in a new `AgentQuestion` key context, nearer than `Workspace`, so they shadow `NextTab`/`PrevTab` only while focus is in the card; ctrl-tab, ctrl-shift-tab and alt-1…9 still switch the window's tabs from there. Rejected: alt-left/alt-right, which are `FocusZoneLeft`/`Right` in `ZoneTree` and would take the zone keys from the card. |
| enter | `TextInput`, `Choices` | `Next` (on the last field it goes to `Review`; on a one-field card, whose only step is the last, `next` returns `Submit` and the card submits, as today) | As enter in a form; every text input in the card is one line, so enter has no editing meaning there, and Radix's radio and checkbox ignore enter. The command is the same on every card: the step list decides where it leads. A multi-line field doesn't exist; were one added, enter would keep its newline and ctrl-enter would be `Next` (as `agents-prompt-list-editing` sends with ctrl-enter). |
| enter, space | `StepTabs` | `EnterStep` | `TabList` leaves enter and space to its owner; with automatic activation the focused tab is already the active one, so they take focus into the step (and on `Review`, to its first row). |
| escape | anywhere in the card | `Leave` | Decision 6. |
| left/right, home/end, PageUp/PageDown | `StepTabs` | `None` (the `TabList`'s own) | Automatic activation: the arrows show the neighbouring step, focus staying on the tab list. |
| up/down, space | `Choices` | `None` (the group's own) | Radix's radio group moves and chooses; the checkbox group's addition moves between its checkboxes, space toggles. |
| 1 to 9 | `Choices` | `None` (the group's own) | The Brindle addition on `RadioGroup` and the checkbox group: the Nth row chosen or toggled, as the Claude CLI numbers its options. Never in `TextInput`, so the `Other` row's input and the note box take digits as text. |
| enter, space | `ReviewRow`, `Button` | `None` (the control's own press) | A review row is a button; its press jumps. |

Automatic activation, not manual, for the step tabs: showing a step is a local, instant draft change with nothing to load (the APG's condition for automatic activation), it is Radix's default and the only mode `TabList` has (focus follows activation, `ui/README.md`), and the settings dialog's section list already works this way. Arrows on the tabs move no focus into the panel, so a person can glance through the steps and then press enter or tab to go in.

### 5. Choosing options

Choosing an option never moves on: enter (or `Next`) does. A chosen option may show a preview (G27) the person should see, a multi-select has no "done" key, and one rule for every select is easier to learn. The Claude CLI advances on a number; that speed is kept by the number then enter.

The number keys count the group's enabled rows in order, the `Other` row last; a digit past the last row does nothing. A digit choosing the `Other` row chooses it and focuses its input, since that is where its answer goes. For a multi-select, a digit toggles the Nth checkbox and focus moves to it.

### 6. Escape leaves the card and never declines

Escape anywhere in the card (but while an input method composes, which keeps it) puts focus on the prompt input, as scrolling the card out of view does, and the question stays waiting with every value and its step. `Cancel` is the only way to decline. On a stepped card a stray escape would otherwise throw away several answers with one key, and the user asked that nothing decline silently. This holds for a one-field card too, being the same card, so escape means one thing in every question card. A second escape, now in the prompt input, stops the turn as it does today (`AgentCancel`): that's a visible, separate act, and its outcome is the turn's (`Stopped`), not a decline.

### 7. Focus (`design R9`; WCAG 2.1.2 and 2.4.3)

- **Order.** A card's stops, from its parts as the model gives them: the step tabs (one stop, on the active tab) when shown, the step's controls (as `stops` lists a field's today), `Back` while shown and enabled, `Next` or `Submit`, then `Cancel`; on `Review`: the step tabs, each review row, `Back`, `Submit`, `Cancel`. A one-field card's are its field's controls, `Submit` and `Cancel`. `Cancel` comes last although it is drawn first (decision 14), so tab from a field lands on the forward button. Tab past the last stop goes on to the zone's next stop and shift-tab past the tabs to the previous one (`Keyboard path through an agent zone`): no trap.
- **On a move.** `Next`, `Back`, ctrl-pagedown/ctrl-pageup, enter or space on a tab, a press on a tab, and a press or enter on a review row put focus on the new step's first control (`first_stop(form, draft)`, pure): a text input, a checkbox, or a select's chosen option (else its first), as tab reaches a select today; on `Review`, its first row. `Submit` held on `Review` puts focus on the first invalid field's row. The tab list's arrows alone leave focus on the tabs.
- **`Held` by `Next`, or by a one-field card's `Submit`,** keeps focus in the field, its error now shown (a press on `Submit` puts focus back in the field).
- Every field's focus handles and `Entity<TextInput>` stay in `QuestionCard` whichever step shows, so a step's typed text and IME state survive a step change. A composition can't be under way in a hidden input, because every step change moves focus.
- A step change re-measures one list item (`MessageScroller` splices only it), and the newly focused control is kept in view by "A focused question control is in view".

### 8. The view (`process R13`, `R14`; `design R5`)

- `card()` is the one drawing path for every question card: the same `Card` > `FieldSet` with the agent's message as its legend; under the legend the step tabs when `step_tabs` gives them (`TabList`, a `TabTrigger` per `StepTab`, the counter beside it as a `FieldDescription`), then the step's panel (the fields of `shown_fields`, or on `Review` the review list), then the button row from `card_buttons`, and the refusal under it as today. A one-field card is that path with no step tabs and the buttons `Cancel` and `Submit`; nothing in the view asks how many fields there are. The panel takes `TabPanel` semantics only under a tab list.
- The card's root gets the key context `AgentQuestion`, where `src/actions.rs` binds ctrl-pagedown and ctrl-pageup to `QuestionNextStep` and `QuestionPrevStep`; the existing `on_key_down` (enter) calls `question_key` with the focused place, and the three action handlers (`AgentCancel` for escape, `QuestionNextStep`, `QuestionPrevStep`) call `card_action` (decision 4), each running the command it returns. No handler decides anything itself, the composing rule included.
- `TabActivate { index, by }` from the tab list calls `jump`; `by` the pointer moves focus into the step (decision 7), `by` the keyboard leaves it on the tabs.
- No work moves onto the UI thread: a step change is a draft update and a re-measure.

### 9. Accessibility (`design R9`)

- The card stays a group named by the agent's message.
- The step tabs are a `TabList` named `Questions`; each tab a `Tab` named by its title, selected when active, in its set (`2 of 5`, `Review` included), described by its mark (`answered`, `needs an answer`) through `TabTrigger::description` (G32).
- The step is a `TabPanel` named by its tab's title and described by the counter (`2 of 4`, `3 of 4 answered`), as the settings dialog names its panel. gpui 0.3.0 has no live region or labelled-by (`ui/README.md`, "Accessibility"), so the counter is read when focus enters the tab (its set position) or the panel (its description), not announced on its own: a constraint.
- `Review`'s rows are a `List` of `ListItem`s, each holding one button named `Title: answer` (`Name: Ada`, `Shell: No answer`, `Reason: Required`).
- `Back`, `Next`, `Submit` and `Cancel` are `brindle-ui` Buttons named by their words, in the tree in the drawn order (`Cancel`, `Back`, then `Next` or `Submit`), as `CardFooter` lays them out. The focus order differs (`Cancel` last, decision 14): a screen reader follows focus, and the tree keeps the order a sighted reader sees.
- The tree tests (`src/agent/view/tests/question.rs`, where the card's fixture is, like the other agent views' tree tests) pin a stepped card's tree on its first step and on `Review`, and a one-field card's (the group, its field, `Submit` and `Cancel`, no tab list or tab panel).

### 10. The dump and the hit names (`testing R2`)

- The card line gains ` step="KEY" N/M` on a field's step and ` step=review` on `Review` whenever `step_tabs` gives step tabs (none for a one-field card, so a one-field dump reads as before): `--- card entry=2 submit=enabled step="name" 2/3`. Every `--- field` line is still printed for every field. `submit=enabled|disabled` keeps its words and source (`can_submit`), now read as whether a press of `Submit` would send, since `Submit` is never disabled (decision 2); `docs/reference/debug-hooks.md` says so.
- `QuestionPart::{Back, Next, Tab(key), ReviewTab, Row(key)}` print `back`, `next`, `tab:KEY`, `review` and `row:KEY`, as focus words and as elements for `--click` (`@question:N:next`, `@question:N:review`). The review step's tab is `review`, with no `tab:` prefix, so a field keyed `review` (`tab:review`) has a name of its own. `Next` is named whether or not its field is valid; `Back` only while enabled.
- The button's words follow its new name (decision 14): `QuestionPart::Skip` becomes `QuestionPart::Cancel`, printed and parsed `cancel` (`question:N:cancel`; `skip` is no longer read), and a declined question's dump words become `declined`: `--- summary entry=N declined` and the entry line's `outcome=declined`. No e2e case uses `skip` or `skipped` today, and the user is the only consumer of the dump, so they are renamed, not aliased. The transcript's `QuestionOutcome::Skipped` and the model's `AnswerSummary::Skipped` keep their names (no transcript change); only the printed word moves.
- `docs/reference/debug-hooks.md` gains them in the same change.

### 11. Failures shown where they belong (`railway R6`)

None is new. A server refusal of the reply shows beside `Review`'s buttons (the card's refusal line), and a press of `Submit` sends again. Another client answering, the agent withdrawing, a trim or a stopped turn collapse the card to its summary row mid-step as they collapse it today: the draft, and with it the step, is dropped. An invalid answer is shown on its field, its tab and its review row, never only as a refused press.

### 12. Tests (`testing R1`, `R13`, `R19`)

- **Unit tests** in `src/agent/model/question.rs`: `steps` and the steps a draft can hold (a one-field form has one step, no step tabs, no `Review` reachable by any move, `Back` absent and `Submit` on its step); `next`, `back`, `jump`, `neighbour` and `submit` (decision 2); `step_tabs`, `review_rows`, `card_buttons`, `shown_fields` and `first_stop` (decisions 3, 7); `question_key` by table, every row of decision 4's table plus composing and modified keys left alone.
- **Component tests** (GPUI test windows) for each G32 addition, and the gallery's checks.
- **Keymap test** in `src/actions.rs`: ctrl-pagedown and ctrl-pageup resolve to the question's actions in `AgentQuestion` and to `NextTab`/`PrevTab` outside it.
- **View tests** in `src/agent/view/tests/question.rs` (a GPUI test window), one per key path: listed in tasks 4.
- **Tree test:** decision 9.
- **e2e:** `question_answered` (`tests/e2e/cases/agent.rs`) steps through its three fields with `@question:2:next`, reaches `Review` (`step=review`), and submits there; `question_withdrawn` is unchanged. No new e2e case: the steps and keys are the zone's model and view, which the view tests reach (`testing R13`).
- **Manual check:** a real keyboard through a stepped form (decision 4's keys, IME in a step's input, a real pointer on the tabs and rows), and Orca reading the tabs, the counter and the review list.

### 13. `agents-url-elicitation`

Its proposal draws a URL request in "the same question card with Open and Decline". This change keeps the card frame (Card, FieldSet and legend, button row, refusal line) independent of the fields, and puts the buttons behind `CardButtons`. A URL request is one step with no field, so it never steps; its design adds its arm. Its proposal needs no edit now; its design cites this decision.

### 14. `Cancel`: its name, its place and its outcome (the user's decision of 2026-12-18)

- **Name.** The card's decline button reads `Cancel`, not `Skip`: a person reads `Skip` as "skip this question" and `Cancel` as "I don't want to fill out the form", which is what ACP's `decline` does. It still answers `decline` (the agent carries on), from every step, `Review` included, and on a one-field card. Its `SKIP` constant becomes `CANCEL`, its focus handle `cancel`.
- **Outcome.** The summary row of a declined question reads `Declined`, not `Skipped`, and not `Cancelled`: `Cancelled` stays for ACP's `cancel` (a stopped turn, a withdrawn or trimmed request, the agent's exit), which the person didn't choose for this question. So the button's word and the row's differ on purpose: the row names what the agent was told.
- **Place.** The button row is the card's footer, as shadcn's Card footer lays out actions (`CardFooter`, `justify-between`):

  ```
  │ Cancel                          [Back]  [Next]   │
  ```

  `Cancel` alone at the start, Button `ghost` (quiet, so the forward button carries the weight); `Back` (Button `outline`) then `Next` (Button `default`, the primary) grouped at the end. On `Review`, `Submit` (`default`) stands in `Next`'s place. A one-field card shows `Cancel` at the start and `Submit` at the end, with no tabs and no `Back`. On a stepped card's first step `Back` is drawn disabled (`Back::Disabled`, decision 3), so the end group keeps its width from step to step.
- **Focus order.** The step tabs, the step's controls (or `Review`'s rows), `Back` while enabled, `Next` or `Submit`, then `Cancel` (decision 7). Tab from a field reaches the forward button first, which is the common next act, and the decline is the last stop before the card is left. The drawn order (`Cancel` first) and the tab order differ; WCAG 2.4.3 asks that the order keep meaning and operability, which the forward-first order does.

### 15. An item's role and a group's role are one enum each (`types R1`, `R2`; the user's decision of 2026-12-18)

`remotes-named` landed G34 on `Item` and `ItemGroup` as two independent optional fields: `Item::option(ItemOption)` (`option: Option<ItemOption>`) and `ItemGroup::listbox(name)` (`listbox: Option<SharedString>`). G32 adds an `Item` that is one focusable button and an `ItemGroup` that is a list (`List`, `ListItem`). As two more optional fields, an item could be both an option and a button and a group both a listbox and a list: states with no meaning (`types R1`). So what an item is, and what a group is, becomes one closed enum each, with G34's builders folded into it:

```rust
/// What an item is to assistive technology and the keyboard.
pub enum ItemRole {
    /// shadcn's `div`: no role, no focus (every item before G34).
    Plain,
    /// An option of a `GroupRole::ListBox` group (G34).
    Option(ItemOption),
    /// One focusable button: a focus handle, a press, the owner's name (G32).
    Button(ItemButton),
}

/// What a group is to assistive technology.
pub enum GroupRole {
    Plain,
    /// A listbox named by the owner, its items options (G34).
    ListBox(SharedString),
    /// A list, its items list items (G32).
    List,
}
```

- `Item` holds `role: ItemRole` and `ItemGroup` holds `role: GroupRole`, both `Plain` by default. G34's `.option(ItemOption)` and `.listbox(name)` are kept as builders that set the role (the Remotes view and its tests need no change); G32's builders, `.button(ItemButton)` and `.list()`, set theirs. A role is set once, so the builders that set another replace it: an item cannot be two roles.
- `ItemButton` carries what a button needs: the focus handle the owner keeps (a keyboard stop in the owner's `stops`, as `Button`'s are), the element id its node keeps across frames, the name (`Title: answer`), and the press handler called on enter, space and a primary click.
- Every `match` on `ItemRole` and `GroupRole` names every arm, with no `_ =>` (`types R2`); the item's node and the group's node each come from one function of the role.
- G32 and G34 stay approved as they are: only the code's shape changes, so `ui/README.md`'s "Brindle additions" lines for `Item::option` and `ItemGroup::listbox` stay, and G32's two are written for the `Button` and `List` arms.

Rejected: a second pair of optional fields beside G34's (two roles at once), and a wrapper component for the button row (it would need its own copy of the item's layout, sizes and variants).

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The card, legend and the one field shown (a one-field card is this with no step tabs) | Card, https://ui.shadcn.com/docs/components/card, and Field (`FieldSet`, `FieldLegend`, `FieldLabel`, `FieldDescription`, `FieldError`), https://ui.shadcn.com/docs/components/field | none (as today) |
| The step tabs (G32's badges): a trigger per field labelled by its short title, then `Review` | Tabs (`TabsList`, `TabsTrigger`), https://ui.shadcn.com/docs/components/tabs, as `brindle-ui`'s `TabList` and `TabTrigger` | the tab list's listed deviations (`ui/README.md`, "Tabs"): a press moves no focus, so the owner focuses the step (constraint, already listed); triggers as wide as their label and cut with an ellipsis (`trigger_width`, already listed); an answered trigger led by a check icon and an invalid one by `circle-alert` through the existing leading-element slot (already listed), which `TabTrigger::leading_icon` fills at the trigger's own icon size so the view sets no size (`design R5`); **approved gap G32** (the user, 2026-12-18): a tab list as a form's step row inside a card, with `Review` as its last tab; **Brindle addition (G32)**: `TabTrigger::description`, the trigger's accessible description (its mark in words) |
| `2 of 4` beside the step tabs | Field's `FieldDescription`, https://ui.shadcn.com/docs/components/field | approved gap G32 (its place beside the tab list); no addition |
| A step's panel | Tabs (`TabsContent`), https://ui.shadcn.com/docs/components/tabs | none: the panel's semantics as the settings dialog sets them |
| The review list: a row per field with its title and answer, `No answer` muted, an error in the destructive colour, each row one button | Item (`ItemGroup`, `Item`, `ItemTitle`, `ItemDescription`), https://ui.shadcn.com/docs/components/item, a row as shadcn's Item rendered as a link (`asChild`); the error as Field's `FieldError` | **approved gap G32** (the review step); **Brindle addition (G32)**: `Item` as one focusable button (`ItemRole::Button`: a focus handle, a press, button semantics) and an item group's list semantics (`GroupRole::List`: `List`, `ListItem`), each a role arm beside G34's option and listbox (decision 15) |
| The button row: `Cancel` at the start, `Back` and `Next` (or `Submit`) grouped at the end | Card's footer (`CardFooter`, actions spread with `justify-between`), https://ui.shadcn.com/docs/components/card | none (decision 14); the tree reads in the drawn order (start group, then end group, no reversed row); the tab order puts `Cancel` last although it is drawn first, set by the card's stops, not by styling |
| `Cancel` | Button `ghost`, https://ui.shadcn.com/docs/components/button | none (it answers ACP `decline`; the summary row reads `Declined`) |
| `Back` and `Next` | Button (`outline` for Back, `default` for Next), https://ui.shadcn.com/docs/components/button | none |
| `Submit` | Button `default`, https://ui.shadcn.com/docs/components/button | none (`Submit` shows only on the last step: `Review`, or a one-field card's only step, in `Next`'s place; never disabled, a held press shows the errors) |
| A single-select's number keys | Radio Group, https://ui.shadcn.com/docs/components/radio-group | **Brindle addition (G32)**: 1 to 9 choose the Nth enabled row (`RadioGroup::number_keys`), listed with the radio group's deviations |
| A multi-select's keys | Field's checkbox group (`FieldSet` of `Checkbox`es), https://ui.shadcn.com/docs/components/field, and Checkbox, https://ui.shadcn.com/docs/components/checkbox | **Brindle addition (G32)**: up and down move focus between the group's checkboxes and 1 to 9 toggle the Nth (the group given its checkboxes' handles; the implementer places it on `FieldSet` with `choices(true)` or a small checkbox-group part, and lists it) |

G32, approved by the user 2026-12-18: option (a), a row of badges, one per question labelled with its short title, the current one highlighted, answered ones with a check and `n of N` beside the row, drawn as a shadcn Tabs list so the badges are real tabs a person can jump with by pointer and keyboard; a last `Review` tab listing every answer and holding the only `Submit`; the number and arrow keys on a select. The additions above are the ones it allows, each marked `//! Brindle addition (G32): …` and listed in `ui/README.md`.

Considered and not taken: `Progress` (https://ui.shadcn.com/docs/components/progress) as the header, which shows how far but not which question; AI Elements' Confirmation, which has fixed actions and no fields; outline `Badge`s that aren't tabs, which would need a roving focus of their own where Tabs already has one.

## Risks / Trade-offs

- [The card's height changes from step to step, so the conversation's bottom moves under the person] → one item is re-measured and nothing above moves; the focused control is kept in view by the existing rule.
- [Ctrl-pagedown/ctrl-pageup in the card no longer switch the window's tabs] → only while focus is in the card; ctrl-tab, ctrl-shift-tab and alt-1…9 still do, and the settings dialog already shadows the same keys the same way.
- [Escape no longer declines, so a person used to it finds the question still waiting] → focus is on the prompt input and the card still shows; `Cancel` is on its button row.
- [`Cancel` answers `decline`, and a person may expect "cancel" to mean the turn stops] → the agent carries on and the row reads `Declined`, apart from `Cancelled` (a stopped turn); stopping the turn is still the stop button or escape in the prompt input.
- [The tab order (`Cancel` last) differs from the drawn order (`Cancel` first)] → the forward button is the common next act and the order stays meaningful (WCAG 2.4.3); the view tests and the tree tests pin it, and the tree keeps the drawn order. Two escapes stop the turn, as two escapes always could.
- [Jumping past an invalid field lets a person reach `Review` with errors] → each shows on its tab and its row, and `Submit` takes focus to the first.
- [Many fields make a long tab row in a narrow zone] → triggers shrink to their minimum and cut their labels; Claude asks at most four questions.
- [The e2e case and many view tests assume every field shows, or that escape skips] → tasks move them in the same group as the view change.
- [Two forms waiting at once (Codex) each have their own steps] → the step is per draft, by entry, so they never mix.

## Migration Plan

Nothing to migrate: no wire, state file or config changes. A one-field form looks as before, now drawn by the stepped card's path as its single step; what a person notices: escape leaves the card rather than skipping; `Submit` is no longer disabled while the field breaks its rules (a press shows the error and sends nothing); `Skip` is now `Cancel` at the row's start, last in tab order; and a declined question's row reads `Declined` (old declined questions read `Declined` too on replay, as the word is drawn, not stored). The dump's `skip` and `skipped` words become `cancel` and `declined`. The old one-field drawing code goes in the same change, so only one path remains.
