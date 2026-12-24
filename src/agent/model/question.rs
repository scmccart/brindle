//! A waiting question's draft and what its card shows of it (OpenSpec
//! change `agents-form-elicitation`, decision 9): the value typed or chosen
//! for each field, the fields the person has left, the problems shown, the
//! values a submit sends, the option preview shown and where, and the
//! summary of an answered question.
//!
//! Every form is one stepped card (OpenSpec change `agents-question-steps`):
//! the draft holds the step shown, [`steps`] is the one list every move
//! reads, and the card's step tabs, review rows, buttons and first stop are
//! pure functions of the form and the draft.
//!
//! GPUI-free and pure: the zone keeps one draft per waiting question by
//! entry ([`super::ChatModel`]) and drops it when the question gets its
//! outcome, so another client's answer collapses this one's card too. The
//! problems come from `brindle_transcript`'s own check ([`form::check`]),
//! the one the core runs on the submit, so a field reads the same on both
//! sides.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use brindle_ui::{Inline, RichBlock};
use gpui::Keystroke;
use serde_json::Value;

use crate::agent::markdown;
use crate::agent::transcript::form::{self, FieldProblem, Summary};
use crate::agent::transcript::{Entry, EntryId, Field, FieldKind, Form, QuestionOutcome};

use super::ChatModel;
use super::blocks::Rich;

/// The conversation width, in pixels, from which an option's preview sits
/// beside the options rather than below them (decision 9).
pub const PREVIEW_BESIDE_FROM: f32 = 720.0;

/// What the person has chosen in a single-select: one of its options, with
/// the note typed beside it (empty when none: the user's "a note beside a
/// pick"), or the `Other` row with its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SingleChoice {
    Option { value: String, note: String },
    Other(String),
}

/// One field's value as the card holds it, by its kind: a number or an
/// integer as typed, so a half-typed `-` stays what it is until it parses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldDraft {
    Text(String),
    Number(String),
    Boolean(bool),
    Single(Option<SingleChoice>),
    /// The checked options' values, and the `Other` row's text while it is
    /// checked.
    Multi { checked: BTreeSet<String>, other: Option<String> },
}

/// A change the card makes to one field's draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldEdit {
    /// A text, number or integer field's text.
    Typed(String),
    /// A boolean's checkbox.
    Checked(bool),
    /// A single-select's option chosen; its note is kept.
    Picked(String),
    /// A single-select's `Other` row chosen, with the text it holds.
    PickedOther,
    /// Text typed into a select's `Other` row: it chooses the row of a
    /// single-select, and checks the row of a multi-select.
    OtherTyped(String),
    /// The note beside a single-select's pick.
    Noted(String),
    /// A multi-select's option checked or unchecked.
    Toggled(String),
    /// A multi-select's `Other` row checked or unchecked.
    OtherToggled,
}

/// A step of a question: what its card shows now (decision 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionStep {
    /// The key of the field shown.
    Field(String),
    /// The review of every answer: in [`steps`] only from two fields up.
    Review,
}

/// The form's steps in order: a `Field` per field, then `Review` when the
/// form has two or more fields (decision 1). The one source of every move.
/// A form of no field (which a decoder doesn't make) has one step, of no
/// field: the key `""`, which no field holds.
pub fn steps(form: &Form) -> Vec<QuestionStep> {
    let mut steps: Vec<QuestionStep> = form.fields.iter().map(|field| QuestionStep::Field(field.key.clone())).collect();
    match steps.len() {
        0 => steps.push(QuestionStep::Field(String::new())),
        1 => {}
        _ => steps.push(QuestionStep::Review),
    }
    steps
}

/// A waiting question's draft: a value per field, starting from the
/// defaults, the fields the person has left (`touched`), whether `Submit`
/// was pressed, the option the card's focus is on, which the preview
/// follows, and the step shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionDraft {
    pub fields: BTreeMap<String, FieldDraft>,
    pub touched: BTreeSet<String>,
    pub submitted: bool,
    /// The focused option, as its field's key and its value.
    pub focused: Option<(String, String)>,
    /// The step shown: private, so it is always a member of [`steps`] of
    /// the form, and every write goes through [`next`], [`back`], [`jump`]
    /// and [`neighbour`] (`types R1`).
    step: QuestionStep,
}

impl QuestionDraft {
    /// A fresh draft of `form`: each field at its default, on the first
    /// step.
    pub fn new(form: &Form) -> Self {
        let fields = form.fields.iter().map(|field| (field.key.clone(), default_of(field))).collect();
        let step = steps(form).swap_remove(0);
        Self { fields, touched: BTreeSet::new(), submitted: false, focused: None, step }
    }

    /// The step shown.
    pub fn step(&self) -> &QuestionStep {
        &self.step
    }

    /// The step shown's place in `steps`; the first when the key names no
    /// field.
    fn at(&self, steps: &[QuestionStep]) -> usize {
        steps.iter().position(|step| *step == self.step).unwrap_or(0)
    }

    /// Applies `edit` to field `key` of `form`; an edit that doesn't fit
    /// the field's kind, or a key the form doesn't hold, changes nothing.
    /// Whether the draft changed.
    pub fn edit(&mut self, form: &Form, key: &str, edit: FieldEdit) -> bool {
        let Some(field) = form.fields.iter().find(|field| field.key == key) else { return false };
        let Some(draft) = self.fields.get_mut(key) else { return false };
        let has_other = other_key(field).is_some();
        let next = match (draft.clone(), edit) {
            (FieldDraft::Text(_), FieldEdit::Typed(text)) => FieldDraft::Text(text),
            (FieldDraft::Number(_), FieldEdit::Typed(text)) => FieldDraft::Number(text),
            (FieldDraft::Boolean(_), FieldEdit::Checked(checked)) => FieldDraft::Boolean(checked),
            (FieldDraft::Single(choice), FieldEdit::Picked(value)) if is_choice(field, &value) => {
                let note = match choice {
                    Some(SingleChoice::Option { note, .. }) => note,
                    Some(SingleChoice::Other(_)) | None => String::new(),
                };
                FieldDraft::Single(Some(SingleChoice::Option { value, note }))
            }
            (FieldDraft::Single(choice), FieldEdit::PickedOther) if has_other => match choice {
                Some(SingleChoice::Other(text)) => FieldDraft::Single(Some(SingleChoice::Other(text))),
                Some(SingleChoice::Option { .. }) | None => FieldDraft::Single(Some(SingleChoice::Other(String::new()))),
            },
            (FieldDraft::Single(_), FieldEdit::OtherTyped(text)) if has_other => {
                FieldDraft::Single(Some(SingleChoice::Other(text)))
            }
            (FieldDraft::Single(Some(SingleChoice::Option { value, .. })), FieldEdit::Noted(note)) if has_other => {
                FieldDraft::Single(Some(SingleChoice::Option { value, note }))
            }
            (FieldDraft::Multi { mut checked, other }, FieldEdit::Toggled(value)) if is_choice(field, &value) => {
                if !checked.remove(&value) {
                    checked.insert(value);
                }
                FieldDraft::Multi { checked, other }
            }
            (FieldDraft::Multi { checked, other }, FieldEdit::OtherToggled) if has_other => {
                FieldDraft::Multi { checked, other: if other.is_some() { None } else { Some(String::new()) } }
            }
            (FieldDraft::Multi { checked, .. }, FieldEdit::OtherTyped(text)) if has_other => {
                FieldDraft::Multi { checked, other: Some(text) }
            }
            (
                FieldDraft::Text(_) | FieldDraft::Number(_) | FieldDraft::Boolean(_) | FieldDraft::Single(_) | FieldDraft::Multi { .. },
                FieldEdit::Typed(_)
                | FieldEdit::Checked(_)
                | FieldEdit::Picked(_)
                | FieldEdit::PickedOther
                | FieldEdit::OtherTyped(_)
                | FieldEdit::Noted(_)
                | FieldEdit::Toggled(_)
                | FieldEdit::OtherToggled,
            ) => return false,
        };
        let changed = *draft != next;
        *draft = next;
        changed
    }

    /// The person left field `key`: its problem shows from now on.
    pub fn touch(&mut self, key: &str) -> bool {
        self.fields.contains_key(key) && self.touched.insert(key.to_string())
    }

    /// Text, number or integer field `key`'s text as typed; empty for any
    /// other kind.
    pub fn text(&self, key: &str) -> &str {
        match self.fields.get(key) {
            Some(FieldDraft::Text(text) | FieldDraft::Number(text)) => text,
            Some(FieldDraft::Boolean(_) | FieldDraft::Single(_) | FieldDraft::Multi { .. }) | None => "",
        }
    }

    /// Select `key`'s `Other` text, empty while its row isn't chosen or
    /// checked.
    pub fn other_text(&self, key: &str) -> &str {
        match self.fields.get(key) {
            Some(FieldDraft::Single(Some(SingleChoice::Other(text)))) | Some(FieldDraft::Multi { other: Some(text), .. }) => text,
            Some(
                FieldDraft::Single(Some(SingleChoice::Option { .. }) | None)
                | FieldDraft::Multi { other: None, .. }
                | FieldDraft::Text(_)
                | FieldDraft::Number(_)
                | FieldDraft::Boolean(_),
            )
            | None => "",
        }
    }

    /// The note beside single-select `key`'s pick, empty with none.
    pub fn note(&self, key: &str) -> &str {
        match self.fields.get(key) {
            Some(FieldDraft::Single(Some(SingleChoice::Option { note, .. }))) => note,
            Some(
                FieldDraft::Single(Some(SingleChoice::Other(_)) | None)
                | FieldDraft::Text(_)
                | FieldDraft::Number(_)
                | FieldDraft::Boolean(_)
                | FieldDraft::Multi { .. },
            )
            | None => "",
        }
    }

    /// Whether single-select `key`'s `Other` row is chosen.
    pub fn other_chosen(&self, key: &str) -> bool {
        matches!(self.fields.get(key), Some(FieldDraft::Single(Some(SingleChoice::Other(_)))))
    }

    /// The option chosen in single-select `key`, if one is.
    pub fn chosen(&self, key: &str) -> Option<&str> {
        match self.fields.get(key)? {
            FieldDraft::Single(Some(SingleChoice::Option { value, .. })) => Some(value),
            FieldDraft::Single(Some(SingleChoice::Other(_)) | None)
            | FieldDraft::Text(_)
            | FieldDraft::Number(_)
            | FieldDraft::Boolean(_)
            | FieldDraft::Multi { .. } => None,
        }
    }
}

/// `field`'s draft at its default: the default text or number as typed, a
/// boolean's default else unchecked, a single-select's default option, a
/// multi-select's default options.
fn default_of(field: &Field) -> FieldDraft {
    match &field.kind {
        FieldKind::Text { default, .. } => FieldDraft::Text(default.clone().unwrap_or_default()),
        FieldKind::Number { default, .. } => FieldDraft::Number(default.as_ref().map(ToString::to_string).unwrap_or_default()),
        FieldKind::Integer { default, .. } => FieldDraft::Number(default.map(|n| n.to_string()).unwrap_or_default()),
        FieldKind::Boolean { default } => FieldDraft::Boolean(default.unwrap_or(false)),
        FieldKind::Single { default, .. } => {
            FieldDraft::Single(default.clone().map(|value| SingleChoice::Option { value, note: String::new() }))
        }
        FieldKind::Multi { default, .. } => FieldDraft::Multi { checked: default.iter().cloned().collect(), other: None },
    }
}

/// A select's `Other` answer's key; none for any other kind, or a select
/// without one.
fn other_key(field: &Field) -> Option<&str> {
    match &field.kind {
        FieldKind::Single { other, .. } | FieldKind::Multi { other, .. } => other.as_ref().map(|other| other.key.as_str()),
        FieldKind::Text { .. } | FieldKind::Number { .. } | FieldKind::Integer { .. } | FieldKind::Boolean { .. } => None,
    }
}

/// Whether `value` is one of select `field`'s options.
fn is_choice(field: &Field, value: &str) -> bool {
    match &field.kind {
        FieldKind::Single { choices, .. } | FieldKind::Multi { choices, .. } => choices.iter().any(|choice| choice.value == value),
        FieldKind::Text { .. } | FieldKind::Number { .. } | FieldKind::Integer { .. } | FieldKind::Boolean { .. } => false,
    }
}

/// What field `field`'s draft sends, by key (decision 9): an empty text or
/// number left out, a number as JSON when it parses (else as the text, so
/// the check names it), a boolean always, a single-select's pick with its
/// non-empty note under the custom key, its `Other` text under the custom
/// key alone, a multi-select's checked options in the form's order with the
/// `Other` text under the custom key beside them.
fn field_values(field: &Field, draft: Option<&FieldDraft>, values: &mut BTreeMap<String, Value>) {
    let key = field.key.clone();
    let other = other_key(field).map(str::to_string);
    let Some(draft) = draft else { return };
    match draft {
        FieldDraft::Text(text) if text.is_empty() => {}
        FieldDraft::Text(text) => {
            values.insert(key, Value::String(text.clone()));
        }
        FieldDraft::Number(text) if text.trim().is_empty() => {}
        FieldDraft::Number(text) => {
            let value = serde_json::from_str::<serde_json::Number>(text.trim())
                .map_or_else(|_| Value::String(text.clone()), Value::Number);
            values.insert(key, value);
        }
        FieldDraft::Boolean(checked) => {
            values.insert(key, Value::Bool(*checked));
        }
        FieldDraft::Single(None) => {}
        FieldDraft::Single(Some(SingleChoice::Option { value, note })) => {
            values.insert(key, Value::String(value.clone()));
            if let Some(other) = other
                && !note.is_empty()
            {
                values.insert(other, Value::String(note.clone()));
            }
        }
        FieldDraft::Single(Some(SingleChoice::Other(text))) => {
            if let Some(other) = other
                && !text.is_empty()
            {
                values.insert(other, Value::String(text.clone()));
            }
        }
        FieldDraft::Multi { checked, other: typed } => {
            let picks: Vec<Value> = match &field.kind {
                FieldKind::Multi { choices, .. } => choices
                    .iter()
                    .filter(|choice| checked.contains(&choice.value))
                    .map(|choice| Value::String(choice.value.clone()))
                    .collect(),
                FieldKind::Text { .. }
                | FieldKind::Number { .. }
                | FieldKind::Integer { .. }
                | FieldKind::Boolean { .. }
                | FieldKind::Single { .. } => Vec::new(),
            };
            if !picks.is_empty() {
                values.insert(key, Value::Array(picks));
            }
            if let (Some(other), Some(text)) = (other, typed)
                && !text.is_empty()
            {
                values.insert(other, Value::String(text.clone()));
            }
        }
    }
}

/// The values a submit of `draft` sends for `form`, by key (decision 9):
/// optional fields left empty are left out.
pub fn values(form: &Form, draft: &QuestionDraft) -> BTreeMap<String, Value> {
    let mut values = BTreeMap::new();
    for field in &form.fields {
        field_values(field, draft.fields.get(&field.key), &mut values);
    }
    values
}

/// Every field of `form` whose draft breaks its rules, by the field's key,
/// with why: each field checked alone by [`form::check`], so an `Other`
/// answer's problem shows under its select.
pub fn problems(form: &Form, draft: &QuestionDraft) -> BTreeMap<String, FieldProblem> {
    form.fields
        .iter()
        .filter_map(|field| {
            let mut own = BTreeMap::new();
            field_values(field, draft.fields.get(&field.key), &mut own);
            let alone = Form { title: None, description: None, fields: vec![field.clone()] };
            form::check(&alone, &own).err().map(|(_, problem)| (field.key.clone(), problem))
        })
        .collect()
}

/// The problems the card shows: a field's once the person has left it, and
/// every one after a press of `Submit`.
pub fn shown_problems(form: &Form, draft: &QuestionDraft) -> BTreeMap<String, FieldProblem> {
    let mut problems = problems(form, draft);
    if !draft.submitted {
        problems.retain(|key, _| draft.touched.contains(key));
    }
    problems
}

/// Whether a press of `Submit` would send: no field breaks its rules.
/// `Submit` itself is never disabled (decision 2).
pub fn can_submit(form: &Form, draft: &QuestionDraft) -> bool {
    problems(form, draft).is_empty()
}

/// What `Next` did (decision 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// The step's field passes: the following step of [`steps`] (`Review`
    /// after the last field when the list holds it), now shown.
    Moved(QuestionStep),
    /// The step's field breaks its rules: it is touched so its error shows,
    /// and the step stays.
    Held { key: String },
    /// The step's field passes and the step is the last (a form of one
    /// field): the caller submits.
    Submit,
}

/// Which way [`neighbour`] moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Previous,
    Following,
}

/// `Next`, or enter in a field (decision 2): checks the step's field alone,
/// as [`problems`] does, so an optional field left empty passes.
pub fn next(form: &Form, draft: &mut QuestionDraft) -> Next {
    let steps = steps(form);
    let at = draft.at(&steps);
    if let QuestionStep::Field(key) = &steps[at]
        && problems(form, draft).contains_key(key)
    {
        let key = key.clone();
        draft.touch(&key);
        return Next::Held { key };
    }
    match steps.get(at + 1) {
        Some(step) => {
            draft.step = step.clone();
            Next::Moved(step.clone())
        }
        None => Next::Submit,
    }
}

/// `Back`: the step before the one shown, with every value kept and
/// nothing touched; none on the first step.
pub fn back(form: &Form, draft: &mut QuestionDraft) -> Option<QuestionStep> {
    let steps = steps(form);
    let at = draft.at(&steps).checked_sub(1)?;
    draft.step = steps[at].clone();
    Some(draft.step.clone())
}

/// Shows step `to` with no check (a step tab, a review row): the field
/// left is touched, so its error and its tab's mark show. A step the list
/// doesn't hold (`Review` of a one-field form) leaves the step where it is.
/// The step shown now.
pub fn jump(form: &Form, draft: &mut QuestionDraft, to: QuestionStep) -> QuestionStep {
    let steps = steps(form);
    if steps.contains(&to) && to != draft.step {
        if let QuestionStep::Field(left) = draft.step.clone() {
            draft.touch(&left);
        }
        draft.step = to;
    }
    draft.step.clone()
}

/// The step beside the one shown, wrapping at both ends and checking
/// nothing (the tab list's arrows, ctrl-pagedown and ctrl-pageup); a single
/// step stays. The step shown now.
pub fn neighbour(form: &Form, draft: &mut QuestionDraft, direction: Direction) -> QuestionStep {
    let steps = steps(form);
    let at = draft.at(&steps);
    let to = match direction {
        Direction::Following => (at + 1) % steps.len(),
        Direction::Previous => (at + steps.len() - 1) % steps.len(),
    };
    jump(form, draft, steps[to].clone())
}

/// Where focus goes when `Submit` holds (decision 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldFocus {
    /// On `Review`: the first invalid field's row.
    Row,
    /// On a field's step (a form of one field): the field itself.
    Field,
}

/// What a press of `Submit` did (decision 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Submit {
    Send(BTreeMap<String, Value>),
    /// A field breaks its rules: every error shows, the step stays, and the
    /// caller focuses `first`, the form's first such field, as `focus` says.
    Held { first: String, focus: HeldFocus },
}

/// `Submit`, reached only from the last step: sends every value, or holds
/// with every field's error shown, `submitted` set either way.
pub fn submit(form: &Form, draft: &mut QuestionDraft) -> Submit {
    draft.submitted = true;
    let problems = problems(form, draft);
    let first = form.fields.iter().find(|field| problems.contains_key(&field.key));
    match first {
        None => Submit::Send(values(form, draft)),
        Some(field) => {
            let focus = match draft.step {
                QuestionStep::Review => HeldFocus::Row,
                QuestionStep::Field(_) => HeldFocus::Field,
            };
            Submit::Held { first: field.key.clone(), focus }
        }
    }
}

/// A tab's title: the field's title (Claude's header), else `Question N` by
/// its place in the form (decision 3).
fn tab_title(field: &Field, at: usize) -> String {
    match field.title.as_deref() {
        Some(title) if !title.trim().is_empty() => title.to_string(),
        Some(_) | None => format!("Question {}", at + 1),
    }
}

/// How a field's step tab marks it (decision 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepMark {
    /// A value that breaks no rule.
    Answered,
    /// It breaks its rules and the error shows.
    Invalid,
    /// An optional field left empty, or one not yet reached.
    Unanswered,
}

/// One step tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepTab {
    Field { key: String, title: String, mark: StepMark },
    Review,
}

/// The counter beside the step tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counter {
    /// `2 of 4`: fields only, counting from 1.
    Field { index: usize, of: usize },
    /// `3 of 4 answered`.
    Review { answered: usize, of: usize },
}

impl Counter {
    /// The counter as read: `2 of 4`, `3 of 4 answered`.
    pub fn words(self) -> String {
        match self {
            Counter::Field { index, of } => format!("{index} of {of}"),
            Counter::Review { answered, of } => format!("{answered} of {of} answered"),
        }
    }
}

/// The step tabs of a card with two or more steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepTabs {
    pub tabs: Vec<StepTab>,
    /// The tab of the step shown, apart from its mark.
    pub active: usize,
    pub counter: Counter,
}

/// Whether field `field` holds an answer a submit would send: its values
/// aren't empty, and a boolean counts once it is checked or was left (its
/// always-sent `false` is its default, not an answer).
fn holds_answer(field: &Field, draft: &QuestionDraft) -> bool {
    let mut own = BTreeMap::new();
    field_values(field, draft.fields.get(&field.key), &mut own);
    match draft.fields.get(&field.key) {
        Some(FieldDraft::Boolean(checked)) => *checked || draft.touched.contains(&field.key),
        Some(FieldDraft::Text(_) | FieldDraft::Number(_) | FieldDraft::Single(_) | FieldDraft::Multi { .. }) | None => {
            !own.is_empty()
        }
    }
}

/// A field's mark now.
fn mark_of(field: &Field, draft: &QuestionDraft, shown: &BTreeMap<String, FieldProblem>, all: &BTreeMap<String, FieldProblem>) -> StepMark {
    if shown.contains_key(&field.key) {
        StepMark::Invalid
    } else if !all.contains_key(&field.key) && holds_answer(field, draft) {
        StepMark::Answered
    } else {
        StepMark::Unanswered
    }
}

/// The step tabs and counter of the card, none when [`steps`] holds one
/// step (nothing to tab between).
pub fn step_tabs(form: &Form, draft: &QuestionDraft) -> Option<StepTabs> {
    let steps = steps(form);
    if steps.len() < 2 {
        return None;
    }
    let (shown, all) = (shown_problems(form, draft), problems(form, draft));
    let tabs: Vec<StepTab> = form
        .fields
        .iter()
        .enumerate()
        .map(|(at, field)| StepTab::Field {
            key: field.key.clone(),
            title: tab_title(field, at),
            mark: mark_of(field, draft, &shown, &all),
        })
        .chain(std::iter::once(StepTab::Review))
        .collect();
    let at = draft.at(&steps);
    let of = form.fields.len();
    let counter = match draft.step {
        QuestionStep::Field(_) => Counter::Field { index: at + 1, of },
        QuestionStep::Review => Counter::Review {
            answered: tabs.iter().filter(|tab| matches!(tab, StepTab::Field { mark: StepMark::Answered, .. })).count(),
            of,
        },
    };
    Some(StepTabs { tabs, active: at, counter })
}

/// A review row's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewAnswer {
    /// The value as a person reads it (a choice's title, `Yes` or `No`, a
    /// multi-select's titles, an `Other` row's text).
    Value(String),
    /// An optional field left empty.
    NoAnswer,
    /// The field breaks its rules (a required one left empty included),
    /// shown whether or not it was touched.
    Problem(FieldProblem),
}

impl ReviewAnswer {
    /// The answer as a row reads it: the value, `No answer`, or the problem
    /// as a phrase (`Required`, `Takes at most 8 characters`).
    pub fn words(&self) -> String {
        match self {
            ReviewAnswer::Value(value) => value.clone(),
            ReviewAnswer::NoAnswer => "No answer".to_string(),
            ReviewAnswer::Problem(FieldProblem::Missing) => "Required".to_string(),
            ReviewAnswer::Problem(problem) => {
                let text = problem.to_string();
                let mut chars = text.chars();
                chars.next().map_or(text.clone(), |first| first.to_uppercase().chain(chars).collect())
            }
        }
    }
}

/// One row of the review step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewRow {
    pub key: String,
    pub title: String,
    pub answer: ReviewAnswer,
}

/// The review step's rows, one per field in the form's order.
pub fn review_rows(form: &Form, draft: &QuestionDraft) -> Vec<ReviewRow> {
    let problems = problems(form, draft);
    form.fields
        .iter()
        .enumerate()
        .map(|(at, field)| {
            let answer = match problems.get(&field.key) {
                Some(problem) => ReviewAnswer::Problem(problem.clone()),
                None => review_value(field, draft).map_or(ReviewAnswer::NoAnswer, ReviewAnswer::Value),
            };
            ReviewRow { key: field.key.clone(), title: tab_title(field, at), answer }
        })
        .collect()
}

/// What a valid field reads as on `Review`, as the summary row would read
/// it (a secret field's `answered, hidden`); none for no answer. A boolean
/// reads `Yes` or `No` once it was checked or left, else no answer, as its
/// tab marks it.
fn review_value(field: &Field, draft: &QuestionDraft) -> Option<String> {
    if !holds_answer(field, draft) {
        return None;
    }
    let mut own = BTreeMap::new();
    field_values(field, draft.fields.get(&field.key), &mut own);
    let alone = Form { title: None, description: None, fields: vec![field.clone()] };
    let checked = form::check(&alone, &own).ok()?;
    let outcome = QuestionOutcome::Answered { values: form::recorded(&alone, checked) };
    match form::summary(&alone, &outcome) {
        Summary::Values(lines) => lines.into_iter().next().map(|(_, value)| value),
        Summary::Skipped | Summary::Cancelled | Summary::NoLongerNeeded => None,
    }
}

/// `Back`'s state on a field's step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Back {
    /// The form has one step.
    Absent,
    /// The first of several steps: drawn, so the end group keeps its width.
    Disabled,
    Enabled,
}

/// What a field's step moves forward with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forward {
    Next,
    /// Only the step of a one-field form: never disabled (decision 2).
    Submit,
}

/// The card's button row, `Cancel` at its start implied on every arm
/// (decision 14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardButtons {
    /// A field's step: at the row's end `Back` unless the form has one
    /// step, then `Next`, or `Submit` on the only step of a one-field form.
    Field { back: Back, forward: Forward },
    /// The review step: `Back`, then `Submit`.
    Review,
}

/// The buttons the card shows now.
pub fn card_buttons(form: &Form, draft: &QuestionDraft) -> CardButtons {
    let steps = steps(form);
    match draft.step {
        QuestionStep::Review => CardButtons::Review,
        QuestionStep::Field(_) if steps.len() == 1 => CardButtons::Field { back: Back::Absent, forward: Forward::Submit },
        QuestionStep::Field(_) => {
            let back = if draft.at(&steps) == 0 { Back::Disabled } else { Back::Enabled };
            CardButtons::Field { back, forward: Forward::Next }
        }
    }
}

/// The fields the step shows: its own field, none on `Review`; a key the
/// form doesn't hold reads as the first field.
pub fn shown_fields<'a>(form: &'a Form, draft: &QuestionDraft) -> Vec<&'a Field> {
    match &draft.step {
        QuestionStep::Review => Vec::new(),
        QuestionStep::Field(key) => form.fields.iter().find(|field| field.key == *key).or(form.fields.first()).into_iter().collect(),
    }
}

/// Where focus goes on a step change (decision 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirstStop {
    /// A text, number or boolean field's control.
    Field(String),
    /// A select's chosen option, else its first: its field's key and the
    /// option's value.
    Option(String, String),
    /// `Review`'s first row, by its field's key.
    Row(String),
    /// A step with no control: its forward button.
    Forward,
}

/// The first stop of the step shown.
pub fn first_stop(form: &Form, draft: &QuestionDraft) -> FirstStop {
    match &draft.step {
        QuestionStep::Review => form.fields.first().map_or(FirstStop::Forward, |field| FirstStop::Row(field.key.clone())),
        QuestionStep::Field(_) => {
            let Some(field) = shown_fields(form, draft).first().copied() else { return FirstStop::Forward };
            let key = field.key.clone();
            match &field.kind {
                FieldKind::Single { choices, .. } => draft
                    .chosen(&key)
                    .map(str::to_string)
                    .or_else(|| choices.first().map(|choice| choice.value.clone()))
                    .map_or(FirstStop::Field(key.clone()), |value| FirstStop::Option(key, value)),
                FieldKind::Multi { choices, .. } => {
                    choices.first().map_or(FirstStop::Field(key.clone()), |choice| FirstStop::Option(key, choice.value.clone()))
                }
                FieldKind::Text { .. } | FieldKind::Number { .. } | FieldKind::Integer { .. } | FieldKind::Boolean { .. } => {
                    FirstStop::Field(key)
                }
            }
        }
    }
}

/// Where a key was pressed in the card (decision 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyPlace {
    /// The tab list, focus on the active trigger.
    StepTabs,
    /// A field's input, the `Other` row's input or the note box.
    TextInput,
    /// A single-select's group, or a checkbox (a multi-select's or a
    /// boolean's).
    Choices,
    /// `Back`, `Next`, `Submit` or `Cancel`.
    Button,
    ReviewRow,
}

/// What a key asks of the card (decision 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionCommand {
    /// Check the step and move on (`Review` after the last field; a
    /// one-field card submits).
    Next,
    /// The neighbouring step, with no check.
    Step(Direction),
    /// Focus the shown step's first control.
    EnterStep,
    /// Focus the prompt input; nothing is sent.
    Leave,
}

/// A key the card's context binds to an action, whichever control has
/// focus in it (decision 8): the view hands the action to [`card_action`]
/// rather than deciding what it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardAction {
    /// Ctrl-pagedown.
    NextStep,
    /// Ctrl-pageup.
    PreviousStep,
    /// Escape.
    Escape,
}

/// What a bound action asks of the card, by the one composing rule
/// [`question_key`] shares: while an input method composes it is none and
/// the composition keeps the key.
pub fn card_action(action: CardAction, composing: bool) -> Option<QuestionCommand> {
    if composing {
        return None;
    }
    Some(match action {
        CardAction::NextStep => QuestionCommand::Step(Direction::Following),
        CardAction::PreviousStep => QuestionCommand::Step(Direction::Previous),
        CardAction::Escape => QuestionCommand::Leave,
    })
}

/// The one mapping of a key in a place of the card to its command; none
/// means the focused control takes the key (a text input's editing, a
/// group's arrows and digits, a button's enter and space, the tab list's
/// arrows). While an input method composes every key is none. The bound
/// keys map by [`card_action`].
pub fn question_key(place: KeyPlace, keystroke: &Keystroke, composing: bool) -> Option<QuestionCommand> {
    let (key, modifiers) = (keystroke.key.as_str(), keystroke.modifiers);
    let only_control = modifiers.control && !modifiers.alt && !modifiers.shift && !modifiers.platform && !modifiers.function;
    let bound = match key {
        "pagedown" if only_control => Some(CardAction::NextStep),
        "pageup" if only_control => Some(CardAction::PreviousStep),
        "escape" if !modifiers.modified() => Some(CardAction::Escape),
        _ => None,
    };
    if let Some(action) = bound {
        return card_action(action, composing);
    }
    if composing {
        return None;
    }
    match key {
        _ if modifiers.modified() => None,
        "enter" => match place {
            KeyPlace::TextInput | KeyPlace::Choices => Some(QuestionCommand::Next),
            KeyPlace::StepTabs => Some(QuestionCommand::EnterStep),
            KeyPlace::Button | KeyPlace::ReviewRow => None,
        },
        "space" => match place {
            KeyPlace::StepTabs => Some(QuestionCommand::EnterStep),
            KeyPlace::TextInput | KeyPlace::Choices | KeyPlace::Button | KeyPlace::ReviewRow => None,
        },
        _ => None,
    }
}

/// The preview select `field` of `form` shows (decision 9): the focused
/// option's, else the chosen one's; none with neither, or for an option
/// with no preview.
pub fn shown_preview<'a>(form: &'a Form, field: &str, focused: Option<&str>, chosen: Option<&str>) -> Option<&'a str> {
    let field = form.fields.iter().find(|own| own.key == field)?;
    let choices = match &field.kind {
        FieldKind::Single { choices, .. } | FieldKind::Multi { choices, .. } => choices,
        FieldKind::Text { .. } | FieldKind::Number { .. } | FieldKind::Integer { .. } | FieldKind::Boolean { .. } => return None,
    };
    let value = focused.or(chosen)?;
    choices.iter().find(|choice| choice.value == value)?.preview.as_deref()
}

/// The row single-select `field` of `form`'s radio group has focus on, as
/// the group puts it ([`brindle_ui::radio_focused`]): the chosen option,
/// none while the `Other` row is chosen, else the first option.
pub fn focused_row(form: &Form, draft: &QuestionDraft, field: &str) -> Option<String> {
    let own = form.fields.iter().find(|own| own.key == field)?;
    let FieldKind::Single { choices, .. } = &own.kind else { return None };
    if draft.other_chosen(field) {
        return None;
    }
    draft.chosen(field).map(str::to_string).or_else(|| choices.first().map(|choice| choice.value.clone()))
}

/// Where a select's previews sit: beside its options, or below them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Beside,
    Below,
}

/// Where the previews sit at the conversation width `width` the view laid
/// out last, in pixels: beside the options from [`PREVIEW_BESIDE_FROM`],
/// below them under it.
pub fn placement(width: f32) -> Placement {
    if width >= PREVIEW_BESIDE_FROM { Placement::Beside } else { Placement::Below }
}

/// Every option preview of `form`, rendered as Markdown whole (decision
/// 10), by field key and option value. The renderer runs under
/// `catch_unwind`, as for messages: a panic shows the preview plain.
fn rendered_previews(form: &Form) -> BTreeMap<(String, String), Rich> {
    let mut rendered = BTreeMap::new();
    for field in &form.fields {
        let choices = match &field.kind {
            FieldKind::Single { choices, .. } | FieldKind::Multi { choices, .. } => choices,
            FieldKind::Text { .. } | FieldKind::Number { .. } | FieldKind::Integer { .. } | FieldKind::Boolean { .. } => continue,
        };
        for choice in choices {
            let Some(source) = &choice.preview else { continue };
            let blocks: Rich = match std::panic::catch_unwind(|| markdown::render_whole(source)) {
                Ok(parts) => parts.into_iter().map(|part| part.block).collect(),
                Err(_) => {
                    log::warn!("the Markdown renderer panicked on an option's preview; showing it plain");
                    Arc::from([Arc::new(RichBlock::Paragraph(Inline::plain(source.clone())))])
                }
            };
            rendered.insert((field.key.clone(), choice.value.clone()), blocks);
        }
    }
    rendered
}

/// What an answered or ended question's row reads (decision 9), as both
/// sides word it ([`form::summary`]).
pub fn summary(form: &Form, outcome: &QuestionOutcome) -> Summary {
    form::summary(form, outcome)
}

/// An answered question's row's description (decision 10): each field's
/// `Label: value`, joined by ` · ` (`Size: Large · Targets: Linux, macOS`),
/// `Answered` when every field was left empty, or `Declined` (the user
/// pressed `Cancel`, decision 14), `Cancelled` or `No longer needed`.
pub fn summary_words(summary: &Summary) -> String {
    match summary {
        Summary::Values(values) if values.is_empty() => "Answered".into(),
        Summary::Values(values) => {
            values.iter().map(|(label, value)| format!("{label}: {value}")).collect::<Vec<_>>().join(" \u{b7} ")
        }
        Summary::Skipped => "Declined".into(),
        Summary::Cancelled => "Cancelled".into(),
        Summary::NoLongerNeeded => "No longer needed".into(),
    }
}

/// What a press on a question card's `Submit` or `Cancel` sends: the
/// checked values, or ACP's decline (the wire's and the transcript's word
/// for it stays `Skip`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionReply {
    Submit(BTreeMap<String, Value>),
    Skip,
}

/// What a press on `Submit` or `Cancel` did to waiting question `entry`:
/// something to send, or a `Submit` held by a field that breaks its rules
/// (decision 2), whose field the view focuses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionPress {
    Send(QuestionReply),
    Held { first: String, focus: HeldFocus },
}

/// The waiting questions' cards' state, by entry (OpenSpec change
/// `agents-model-state-ownership`, decision 2): each one's draft, its
/// option previews and the server's refusal of its last reply, kept and
/// dropped together.
#[derive(Debug, Clone, Default)]
pub(super) struct Questions {
    /// Each waiting question's draft (OpenSpec change
    /// `agents-form-elicitation`, decision 9): made when the question is
    /// seen waiting, dropped when it gets its outcome.
    drafts: BTreeMap<EntryId, QuestionDraft>,
    /// Each waiting question's option previews rendered, by field key and
    /// option value (decision 10): rendered once with its draft, so the
    /// card draws them without rendering.
    previews: BTreeMap<EntryId, BTreeMap<(String, String), Rich>>,
    /// Why the server refused a waiting question's last reply (decision
    /// 11): shown beside its card's buttons until the next press sends
    /// again, dropped with its draft.
    refusals: BTreeMap<EntryId, String>,
}

impl Questions {
    /// Keeps a draft for each of the `waiting` questions and none for any
    /// other: one seen waiting with its form starts at the form's
    /// defaults, its previews rendered; any other's draft, previews and
    /// refusal go.
    pub(super) fn follow<'a>(&mut self, waiting: impl IntoIterator<Item = (EntryId, Option<&'a Form>)>) {
        let waiting: Vec<(EntryId, Option<&Form>)> = waiting.into_iter().collect();
        let waits = |id: &EntryId| waiting.iter().any(|(waiting, _)| waiting == id);
        self.drafts.retain(|id, _| waits(id));
        self.previews.retain(|id, _| waits(id));
        self.refusals.retain(|id, _| waits(id));
        for (id, form) in waiting.iter().copied() {
            if let (false, Some(form)) = (self.drafts.contains_key(&id), form) {
                self.drafts.insert(id, QuestionDraft::new(form));
                self.previews.insert(id, rendered_previews(form));
            }
        }
    }

    /// Question `entry`'s draft.
    pub(super) fn draft(&self, entry: EntryId) -> Option<&QuestionDraft> {
        self.drafts.get(&entry)
    }

    pub(super) fn draft_mut(&mut self, entry: EntryId) -> Option<&mut QuestionDraft> {
        self.drafts.get_mut(&entry)
    }

    /// Question `entry`'s rendered preview of option `value` of select
    /// `key`.
    pub(super) fn preview(&self, entry: EntryId, key: &str, value: &str) -> Option<&Rich> {
        self.previews.get(&entry)?.get(&(key.to_string(), value.to_string()))
    }

    /// The server refused question `entry`'s last reply for `why`: kept
    /// while it has a draft.
    pub(super) fn refuse(&mut self, entry: EntryId, why: String) {
        if self.drafts.contains_key(&entry) {
            self.refusals.insert(entry, why);
        }
    }

    /// Question `entry`'s reply was sent again: the last refusal goes.
    pub(super) fn clear_refusal(&mut self, entry: EntryId) {
        self.refusals.remove(&entry);
    }

    /// Why the server refused question `entry`'s last reply.
    pub(super) fn refusal(&self, entry: EntryId) -> Option<&str> {
        self.refusals.get(&entry).map(String::as_str)
    }

    /// Whether no question has a draft, previews or a refusal.
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.drafts.is_empty() && self.previews.is_empty() && self.refusals.is_empty()
    }
}

impl ChatModel {
    /// Keeps a draft for each waiting question and none for any other: a
    /// question seen waiting starts at its defaults, and one that got its
    /// outcome, here or from another client, or went with a trim, takes
    /// its draft with it.
    pub(super) fn follow_drafts(&mut self) {
        let list = &self.list;
        let waiting = list.facts().questions.keys().map(|&id| {
            let form = if let Some(Entry::Question { form, .. }) = list.held(id) { Some(form) } else { None };
            (id, form)
        });
        self.questions.follow(waiting);
    }

    /// Waiting question `entry`'s form and draft.
    fn waiting(&self, entry: EntryId) -> Option<(&Form, &QuestionDraft)> {
        let draft = self.questions.draft(entry)?;
        match self.held(entry)? {
            Entry::Question { form, outcome: None, .. } => Some((form, draft)),
            Entry::Question { outcome: Some(_), .. }
            | Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        }
    }

    /// The waiting questions, in the conversation's order.
    pub fn waiting_questions(&self) -> Vec<EntryId> {
        self.list.facts().questions.keys().copied().collect()
    }

    /// Waiting question `entry`'s form, which its card draws.
    pub fn question_form(&self, entry: EntryId) -> Option<&Form> {
        self.waiting(entry).map(|(form, _)| form)
    }

    /// Waiting question `entry`'s draft.
    pub fn question_draft(&self, entry: EntryId) -> Option<&QuestionDraft> {
        self.waiting(entry).map(|(_, draft)| draft)
    }

    /// The card edited field `key` of waiting question `entry`: whether its
    /// draft changed.
    pub fn edit_question(&mut self, entry: EntryId, key: &str, edit: FieldEdit) -> bool {
        let Some(form) = self.waiting(entry).map(|(form, _)| form.clone()) else { return false };
        self.questions.draft_mut(entry).is_some_and(|draft| draft.edit(&form, key, edit))
    }

    /// Focus left field `key` of waiting question `entry`: its problem
    /// shows from now on.
    pub fn leave_field(&mut self, entry: EntryId, key: &str) -> bool {
        self.questions.draft_mut(entry).is_some_and(|draft| draft.touch(key))
    }

    /// The card's focus is on option `value` of select `key` of waiting
    /// question `entry`, or on none of its options: the preview follows it.
    pub fn focus_option(&mut self, entry: EntryId, focused: Option<(String, String)>) -> bool {
        let Some(draft) = self.questions.draft_mut(entry) else { return false };
        let changed = draft.focused != focused;
        draft.focused = focused;
        changed
    }

    /// The row single-select `key` of waiting question `entry` has focus
    /// on while its group has focus ([`focused_row`]).
    pub fn question_focused_row(&self, entry: EntryId, key: &str) -> Option<String> {
        let (form, draft) = self.waiting(entry)?;
        focused_row(form, draft, key)
    }

    /// The problems waiting question `entry`'s card shows, by field
    /// ([`shown_problems`]).
    pub fn question_problems(&self, entry: EntryId) -> BTreeMap<String, FieldProblem> {
        self.waiting(entry).map(|(form, draft)| shown_problems(form, draft)).unwrap_or_default()
    }

    /// Whether waiting question `entry`'s `Submit` is enabled.
    pub fn question_submits(&self, entry: EntryId) -> bool {
        self.waiting(entry).is_some_and(|(form, draft)| can_submit(form, draft))
    }

    /// The preview select `key` of waiting question `entry` shows now
    /// ([`shown_preview`]).
    pub fn question_preview(&self, entry: EntryId, key: &str) -> Option<&str> {
        let (form, draft) = self.waiting(entry)?;
        let focused = draft.focused.as_ref().filter(|(field, _)| field == key).map(|(_, value)| value.as_str());
        shown_preview(form, key, focused, draft.chosen(key))
    }

    /// The preview select `key` of waiting question `entry` shows now
    /// ([`Self::question_preview`]), rendered as the card draws it.
    pub fn question_preview_blocks(&self, entry: EntryId, key: &str) -> Option<Rich> {
        let (form, draft) = self.waiting(entry)?;
        let focused = draft.focused.as_ref().filter(|(field, _)| field == key).map(|(_, value)| value.as_str());
        let value = focused.or(draft.chosen(key))?;
        shown_preview(form, key, focused, draft.chosen(key))?;
        self.questions.preview(entry, key, value).cloned()
    }

    /// What a press on waiting question `entry`'s `Submit` (`submit`) or
    /// `Cancel` does: none while nothing can be sent; for a submit while a
    /// field breaks its rules, it is held, showing every field's problem
    /// from then on ([`submit`]).
    pub fn question_reply(&mut self, entry: EntryId, submit: bool) -> Option<QuestionPress> {
        if !self.can_send() {
            return None;
        }
        let form = self.waiting(entry).map(|(form, _)| form.clone())?;
        let press = if submit {
            match self::submit(&form, self.questions.draft_mut(entry)?) {
                Submit::Send(values) => QuestionPress::Send(QuestionReply::Submit(values)),
                Submit::Held { first, focus } => return Some(QuestionPress::Held { first, focus }),
            }
        } else {
            QuestionPress::Send(QuestionReply::Skip)
        };
        // Sent again: the last refusal's reason goes.
        self.questions.clear_refusal(entry);
        Some(press)
    }

    /// Waiting question `entry`'s `Next` ([`next`]): none for no draft.
    pub fn question_next(&mut self, entry: EntryId) -> Option<Next> {
        let form = self.waiting(entry).map(|(form, _)| form.clone())?;
        Some(next(&form, self.questions.draft_mut(entry)?))
    }

    /// Waiting question `entry`'s `Back` ([`back`]): none on its first step
    /// or for no draft.
    pub fn question_back(&mut self, entry: EntryId) -> Option<QuestionStep> {
        let form = self.waiting(entry).map(|(form, _)| form.clone())?;
        back(&form, self.questions.draft_mut(entry)?)
    }

    /// Waiting question `entry` shows step `to` ([`jump`]): the step shown
    /// now, none for no draft.
    pub fn question_jump(&mut self, entry: EntryId, to: QuestionStep) -> Option<QuestionStep> {
        let form = self.waiting(entry).map(|(form, _)| form.clone())?;
        Some(jump(&form, self.questions.draft_mut(entry)?, to))
    }

    /// Waiting question `entry` shows the step beside the one shown
    /// ([`neighbour`]): the step shown now, none for no draft.
    pub fn question_neighbour(&mut self, entry: EntryId, direction: Direction) -> Option<QuestionStep> {
        let form = self.waiting(entry).map(|(form, _)| form.clone())?;
        Some(neighbour(&form, self.questions.draft_mut(entry)?, direction))
    }

    /// The step tabs waiting question `entry`'s card shows ([`step_tabs`]).
    pub fn question_step_tabs(&self, entry: EntryId) -> Option<StepTabs> {
        let (form, draft) = self.waiting(entry)?;
        step_tabs(form, draft)
    }

    /// The step waiting question `entry`'s card shows.
    pub fn question_step(&self, entry: EntryId) -> Option<&QuestionStep> {
        self.waiting(entry).map(|(_, draft)| draft.step())
    }

    /// The review rows of waiting question `entry` ([`review_rows`]).
    pub fn question_review(&self, entry: EntryId) -> Vec<ReviewRow> {
        self.waiting(entry).map(|(form, draft)| review_rows(form, draft)).unwrap_or_default()
    }

    /// The buttons waiting question `entry`'s card shows ([`card_buttons`]).
    pub fn question_buttons(&self, entry: EntryId) -> Option<CardButtons> {
        self.waiting(entry).map(|(form, draft)| card_buttons(form, draft))
    }

    /// The first stop of the step waiting question `entry` shows
    /// ([`first_stop`]).
    pub fn question_first_stop(&self, entry: EntryId) -> Option<FirstStop> {
        self.waiting(entry).map(|(form, draft)| first_stop(form, draft))
    }

    /// The server refused the reply to question `entry` for `why` (decision
    /// 11): said beside its card's buttons while it still waits, else
    /// beside the prompt input, as any refused request is, since no card
    /// is left to say it.
    pub(super) fn reply_refused(&mut self, entry: EntryId, why: String) {
        if self.waiting(entry).is_some() {
            self.questions.refuse(entry, why);
        } else {
            self.refusal = Some(why);
        }
    }

    /// Why the server refused waiting question `entry`'s last reply, shown
    /// beside its card's buttons.
    pub fn question_refusal(&self, entry: EntryId) -> Option<&str> {
        self.questions.refusal(entry)
    }

    /// What answered question `entry`'s row reads; none while it waits.
    pub fn question_summary(&self, entry: EntryId) -> Option<Summary> {
        match self.held(entry)? {
            Entry::Question { form, outcome: Some(outcome), .. } => Some(summary(form, outcome)),
            Entry::Question { outcome: None, .. }
            | Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::{Choice, FormValue, OtherAnswer, TextFormat};
    use serde_json::json;

    fn field(key: &str, title: &str, required: bool, kind: FieldKind) -> Field {
        Field { key: key.into(), title: Some(title.into()), description: None, required, secret: false, kind }
    }

    fn text(default: Option<&str>) -> FieldKind {
        FieldKind::Text { format: None, min_length: None, max_length: None, pattern: None, default: default.map(Into::into) }
    }

    fn choice(value: &str, title: &str, preview: Option<&str>) -> Choice {
        Choice { value: value.into(), title: title.into(), description: None, preview: preview.map(Into::into) }
    }

    fn other(key: &str) -> Option<OtherAnswer> {
        Some(OtherAnswer { key: key.into(), title: "Other".into(), description: None })
    }

    fn form(fields: Vec<Field>) -> Form {
        Form { title: None, description: None, fields }
    }

    fn databases() -> Field {
        field(
            "question_0",
            "Database",
            true,
            FieldKind::Single {
                choices: vec![choice("pg", "Postgres", Some("`postgres://`")), choice("sqlite", "SQLite", None)],
                default: None,
                other: other("question_0_custom"),
            },
        )
    }

    fn targets(default: Vec<&str>) -> Field {
        field(
            "targets",
            "Targets",
            false,
            FieldKind::Multi {
                choices: vec![choice("linux", "Linux", None), choice("windows", "Windows", None), choice("macos", "macOS", None)],
                min_items: None,
                max_items: Some(2),
                default: default.into_iter().map(Into::into).collect(),
                other: other("targets_other"),
            },
        )
    }

    #[test]
    fn following_drops_a_questions_draft_previews_and_refusal_together() {
        let (one, two) = (form(vec![databases()]), form(vec![field("name", "Name", false, text(Some("Ada")))]));
        let mut questions = Questions::default();
        questions.follow([(EntryId(1), Some(&one)), (EntryId(2), Some(&two)), (EntryId(3), None)]);
        assert!(questions.draft(EntryId(1)).is_some() && questions.draft(EntryId(2)).is_some());
        assert!(questions.draft(EntryId(3)).is_none(), "no form, no draft");
        assert!(questions.preview(EntryId(1), "question_0", "pg").is_some());
        questions.draft_mut(EntryId(2)).unwrap().submitted = true;
        questions.refuse(EntryId(1), "refused".into());
        questions.follow([(EntryId(1), Some(&one)), (EntryId(2), Some(&two))]);
        assert!(questions.draft(EntryId(2)).unwrap().submitted, "a draft is kept while it waits");
        assert_eq!(questions.refusal(EntryId(1)), Some("refused"));
        questions.follow([(EntryId(2), Some(&two))]);
        assert!(questions.draft(EntryId(1)).is_none());
        assert!(questions.preview(EntryId(1), "question_0", "pg").is_none());
        assert_eq!(questions.refusal(EntryId(1)), None);
        questions.follow([]);
        assert!(questions.is_empty());
    }

    #[test]
    fn a_refusal_is_kept_only_beside_a_draft() {
        let one = form(vec![databases()]);
        let mut questions = Questions::default();
        questions.refuse(EntryId(1), "refused".into());
        assert_eq!(questions.refusal(EntryId(1)), None, "no draft to keep it beside");
        questions.follow([(EntryId(1), Some(&one))]);
        questions.refuse(EntryId(1), "refused".into());
        assert_eq!(questions.refusal(EntryId(1)), Some("refused"));
        questions.clear_refusal(EntryId(1));
        assert_eq!(questions.refusal(EntryId(1)), None, "sent again");
    }

    /// A draft starts at the defaults: text, number and integer as typed,
    /// a boolean unchecked without one, a select's default option.
    #[test]
    fn a_draft_starts_at_the_defaults() {
        let form = form(vec![
            field("name", "Name", true, text(Some("Ada"))),
            field("ratio", "Ratio", false, FieldKind::Number { minimum: None, maximum: None, default: Some(serde_json::Number::from_f64(0.5).unwrap()) }),
            field("count", "Count", false, FieldKind::Integer { minimum: Some(1), maximum: Some(10), default: Some(3) }),
            field("sure", "Sure", false, FieldKind::Boolean { default: None }),
            field("size", "Size", false, FieldKind::Single { choices: vec![choice("s", "Small", None), choice("l", "Large", None)], default: Some("l".into()), other: None }),
            targets(vec!["linux"]),
        ]);
        let draft = QuestionDraft::new(&form);
        assert_eq!(draft.fields["name"], FieldDraft::Text("Ada".into()));
        assert_eq!(draft.fields["ratio"], FieldDraft::Number("0.5".into()));
        assert_eq!(draft.fields["count"], FieldDraft::Number("3".into()));
        assert_eq!(draft.fields["sure"], FieldDraft::Boolean(false));
        assert_eq!(draft.chosen("size"), Some("l"));
        assert_eq!(draft.fields["targets"], FieldDraft::Multi { checked: BTreeSet::from(["linux".to_string()]), other: None });
        assert!(draft.touched.is_empty() && !draft.submitted && draft.focused.is_none());
    }

    /// Edits fit their field's kind; an option the select doesn't offer, an
    /// `Other` on a select without one, a note with no pick, or an unknown
    /// key change nothing.
    #[test]
    fn edits_fit_the_fields_kind() {
        let form = form(vec![field("name", "Name", true, text(None)), databases(), targets(Vec::new())]);
        let mut draft = QuestionDraft::new(&form);
        assert!(draft.edit(&form, "name", FieldEdit::Typed("Ada".into())));
        assert!(!draft.edit(&form, "name", FieldEdit::Typed("Ada".into())), "the same text");
        assert!(!draft.edit(&form, "name", FieldEdit::Checked(true)), "not a boolean");
        assert!(!draft.edit(&form, "nope", FieldEdit::Typed("x".into())), "no such field");
        assert!(!draft.edit(&form, "question_0", FieldEdit::Noted("why".into())), "a note with no pick");
        assert!(!draft.edit(&form, "question_0", FieldEdit::Picked("mysql".into())), "not offered");
        assert!(draft.edit(&form, "question_0", FieldEdit::Picked("pg".into())));
        assert!(draft.edit(&form, "question_0", FieldEdit::Noted("only for tests".into())));
        assert!(draft.edit(&form, "question_0", FieldEdit::Picked("sqlite".into())));
        let sqlite = SingleChoice::Option { value: "sqlite".into(), note: "only for tests".into() };
        assert_eq!(draft.fields["question_0"], FieldDraft::Single(Some(sqlite)), "a new pick keeps its note");
        assert!(draft.edit(&form, "question_0", FieldEdit::OtherTyped("Redis".into())), "typing chooses Other");
        assert_eq!(draft.fields["question_0"], FieldDraft::Single(Some(SingleChoice::Other("Redis".into()))));
        assert!(!draft.edit(&form, "question_0", FieldEdit::PickedOther), "already Other, its text kept");
        assert!(draft.edit(&form, "targets", FieldEdit::Toggled("linux".into())));
        assert!(draft.edit(&form, "targets", FieldEdit::OtherTyped("BSD".into())), "typing checks Other");
        assert!(draft.edit(&form, "targets", FieldEdit::Toggled("linux".into())), "unchecked again");
        assert_eq!(draft.fields["targets"], FieldDraft::Multi { checked: BTreeSet::new(), other: Some("BSD".into()) });
        assert!(draft.edit(&form, "targets", FieldEdit::OtherToggled));
        assert_eq!(draft.fields["targets"], FieldDraft::Multi { checked: BTreeSet::new(), other: None });

        let plain = self::form(vec![field("size", "Size", false, FieldKind::Single { choices: vec![choice("s", "Small", None)], default: None, other: None })]);
        let mut draft = QuestionDraft::new(&plain);
        assert!(!draft.edit(&plain, "size", FieldEdit::PickedOther), "no Other row");
        assert!(!draft.edit(&plain, "size", FieldEdit::OtherTyped("x".into())), "no Other row");
        assert!(draft.touch("size"));
        assert!(!draft.touch("size"), "touched once");
        assert!(!draft.touch("nope"));
    }

    /// The spec's "A note beside a pick" and "Typing another answer": a
    /// pick's note goes under the custom key beside the pick; `Other` alone
    /// under the custom key, with no value for the select.
    #[test]
    fn a_picks_note_and_an_other_answer_go_under_the_custom_key() {
        let form = form(vec![databases()]);
        let mut draft = QuestionDraft::new(&form);
        draft.edit(&form, "question_0", FieldEdit::Picked("pg".into()));
        assert_eq!(values(&form, &draft), BTreeMap::from([("question_0".to_string(), json!("pg"))]), "an empty note is left out");
        draft.edit(&form, "question_0", FieldEdit::Noted("only for tests".into()));
        assert_eq!(
            values(&form, &draft),
            BTreeMap::from([("question_0".to_string(), json!("pg")), ("question_0_custom".to_string(), json!("only for tests"))])
        );
        draft.edit(&form, "question_0", FieldEdit::OtherTyped("Redis".into()));
        assert_eq!(values(&form, &draft), BTreeMap::from([("question_0_custom".to_string(), json!("Redis"))]));
        assert!(can_submit(&form, &draft));
        draft.edit(&form, "question_0", FieldEdit::OtherTyped(String::new()));
        assert!(values(&form, &draft).is_empty(), "an empty Other is no answer");
        assert_eq!(problems(&form, &draft), BTreeMap::from([("question_0".to_string(), FieldProblem::Missing)]));
    }

    /// Decision 9's values: an empty optional text or number left out, a
    /// number as JSON, a boolean always, a multi-select's checked options
    /// in the form's order and its `Other` text beside them.
    #[test]
    fn the_values_a_submit_sends() {
        let form = form(vec![
            field("name", "Name", false, text(None)),
            field("count", "Count", false, FieldKind::Integer { minimum: None, maximum: None, default: None }),
            field("ratio", "Ratio", false, FieldKind::Number { minimum: None, maximum: None, default: None }),
            field("sure", "Sure", false, FieldKind::Boolean { default: None }),
            targets(Vec::new()),
        ]);
        let mut draft = QuestionDraft::new(&form);
        assert_eq!(values(&form, &draft), BTreeMap::from([("sure".to_string(), json!(false))]));
        draft.edit(&form, "count", FieldEdit::Typed(" 7 ".into()));
        draft.edit(&form, "ratio", FieldEdit::Typed("2.5".into()));
        draft.edit(&form, "targets", FieldEdit::Toggled("macos".into()));
        draft.edit(&form, "targets", FieldEdit::Toggled("linux".into()));
        draft.edit(&form, "targets", FieldEdit::OtherTyped("BSD".into()));
        let sent = values(&form, &draft);
        assert_eq!(sent["count"], json!(7));
        assert_eq!(sent["ratio"], json!(2.5));
        assert_eq!(sent["targets"], json!(["linux", "macos"]), "the form's order");
        assert_eq!(sent["targets_other"], json!("BSD"));
        assert!(!sent.contains_key("name"));
        assert_eq!(problems(&form, &draft), BTreeMap::from([("targets".to_string(), FieldProblem::TooManyChoices { max: 2 })]));
        // What the core checks is what the card sends.
        draft.edit(&form, "targets", FieldEdit::OtherToggled);
        let checked = form::check(&form, &values(&form, &draft)).unwrap();
        assert_eq!(checked["targets"], FormValue::Many(vec!["linux".into(), "macos".into()]));
    }

    /// The spec's "Out of bounds" and "Required and empty": a problem shows
    /// once the field is left or `Submit` pressed, and any problem disables
    /// `Submit`; a number that doesn't parse, and a format.
    #[test]
    fn problems_show_once_left_or_submitted() {
        let form = form(vec![
            field("count", "Count", false, FieldKind::Integer { minimum: Some(1), maximum: Some(10), default: None }),
            field("name", "Name", true, text(None)),
            field("mail", "Mail", false, FieldKind::Text { format: Some(TextFormat::Email), min_length: None, max_length: None, pattern: None, default: None }),
        ]);
        let mut draft = QuestionDraft::new(&form);
        assert_eq!(problems(&form, &draft), BTreeMap::from([("name".to_string(), FieldProblem::Missing)]));
        assert!(!can_submit(&form, &draft));
        assert!(shown_problems(&form, &draft).is_empty(), "nothing left yet");
        draft.edit(&form, "count", FieldEdit::Typed("11".into()));
        draft.touch("count");
        let above = FieldProblem::Above { max: serde_json::Number::from(10) };
        assert_eq!(shown_problems(&form, &draft), BTreeMap::from([("count".to_string(), above.clone())]));
        assert_eq!(above.to_string(), "must be at most 10");
        draft.submitted = true;
        assert_eq!(shown_problems(&form, &draft).len(), 2, "every one after Submit");
        draft.edit(&form, "count", FieldEdit::Typed("1.5".into()));
        assert_eq!(problems(&form, &draft)["count"], FieldProblem::NotAnInteger);
        draft.edit(&form, "count", FieldEdit::Typed("-".into()));
        assert_eq!(problems(&form, &draft)["count"], FieldProblem::NotAnInteger, "a half-typed number");
        draft.edit(&form, "count", FieldEdit::Typed(String::new()));
        draft.edit(&form, "name", FieldEdit::Typed("Ada".into()));
        draft.edit(&form, "mail", FieldEdit::Typed("ada@".into()));
        assert_eq!(problems(&form, &draft), BTreeMap::from([("mail".to_string(), FieldProblem::NotEmail)]));
        draft.edit(&form, "mail", FieldEdit::Typed("ada@example.org".into()));
        assert!(can_submit(&form, &draft));
    }

    /// Decision 9's preview: the focused option's, else the chosen one's,
    /// none with neither or for an option with no preview; and where it
    /// sits by the width.
    #[test]
    fn the_preview_follows_focus_then_the_choice() {
        let form = form(vec![databases(), field("name", "Name", false, text(None))]);
        assert_eq!(shown_preview(&form, "question_0", None, None), None);
        assert_eq!(shown_preview(&form, "question_0", None, Some("pg")), Some("`postgres://`"));
        assert_eq!(shown_preview(&form, "question_0", Some("sqlite"), Some("pg")), None, "the focused one has none");
        assert_eq!(shown_preview(&form, "question_0", Some("pg"), Some("sqlite")), Some("`postgres://`"));
        assert_eq!(shown_preview(&form, "name", Some("pg"), None), None, "not a select");
        assert_eq!(shown_preview(&form, "nope", Some("pg"), None), None);
        assert_eq!(placement(719.9), Placement::Below);
        assert_eq!(placement(PREVIEW_BESIDE_FROM), Placement::Beside);
        assert_eq!(placement(1200.0), Placement::Beside);
    }

    /// Decision 9: a waiting question gets a draft at its defaults, kept
    /// through edits and other changes, and dropped when it gets its
    /// outcome, here or from another client, or goes with a trim.
    #[test]
    fn drafts_are_kept_by_entry_and_dropped_on_an_outcome() {
        use super::super::harness::*;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("hi")), turn(crate::agent::transcript::TurnState::Working)]);
        zone.feed(&[added(2, question(None, "Which size?")), added(3, question(None, "Again?"))]);
        assert_eq!(zone.model.waiting_questions(), [EntryId(2), EntryId(3)]);
        assert_eq!(zone.model.question_draft(EntryId(2)).unwrap().chosen("size"), None);
        assert!(zone.model.edit_question(EntryId(2), "size", FieldEdit::Picked("l".into())));
        assert!(zone.model.edit_question(EntryId(2), "name", FieldEdit::Typed("Ada".into())));
        assert!(!zone.model.edit_question(EntryId(9), "name", FieldEdit::Typed("x".into())), "no such question");
        zone.feed(&[added(4, agent("still asking"))]);
        assert_eq!(zone.model.question_draft(EntryId(2)).unwrap().chosen("size"), Some("l"), "kept through a change");
        assert_eq!(zone.model.question_preview(EntryId(2), "size"), Some("Large preview"), "the chosen one's");
        assert!(zone.model.focus_option(EntryId(2), Some(("size".into(), "s".into()))));
        assert_eq!(zone.model.question_preview(EntryId(2), "size"), Some("Small preview"), "the focused one's");
        let rendered = zone.model.question_preview_blocks(EntryId(2), "size").unwrap();
        assert_eq!(rendered.iter().map(|block| markdown::shown_text(block)).collect::<Vec<_>>(), ["Small preview"], "rendered once");
        assert_eq!(zone.model.question_preview(EntryId(3), "size"), None, "nothing focused or chosen");
        assert_eq!(zone.model.question_preview_blocks(EntryId(3), "size"), None);

        // Another client answered question 2: its draft goes, the card with
        // it.
        let values = BTreeMap::from([("size".to_string(), FormValue::Text("s".into()))]);
        zone.feed(&[replied(2, QuestionOutcome::Answered { values })]);
        assert_eq!(zone.model.waiting_questions(), [EntryId(3)]);
        assert_eq!(zone.model.question_draft(EntryId(2)), None);
        assert_eq!(zone.model.question_summary(EntryId(2)), Some(Summary::Values(vec![("Size".into(), "Small".into())])));
        assert_eq!(zone.model.question_summary(EntryId(3)), None, "still waiting");
        assert!(!zone.model.edit_question(EntryId(2), "name", FieldEdit::Typed("x".into())), "answered");

        // A reconnect's replay keeps what was typed in the zone, which a
        // Brindle that started again never had (decision 8).
        zone.model.edit_question(EntryId(3), "name", FieldEdit::Typed("Bo".into()));
        zone.replay(&[ready(), added(1, user("hi")), added(2, agent("x")), added(3, question(None, "Again?"))]);
        assert_eq!(zone.model.question_draft(EntryId(3)).unwrap().fields["name"], FieldDraft::Text("Bo".into()));
        zone.feed(&[crate::agent::transcript::Event::Trimmed { through: EntryId(3), dropped: 3 }]);
        assert!(zone.model.waiting_questions().is_empty() && zone.model.questions.is_empty(), "trimmed");
    }

    /// A submit sends the checked values, a skip a skip; a submit while a
    /// field breaks its rules sends nothing and shows every problem;
    /// nothing goes while the session can't take it.
    #[test]
    fn a_reply_sends_the_drafts_values_or_a_skip() {
        use super::super::harness::*;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, question(None, "Which size?"))]);
        assert!(!zone.model.question_submits(EntryId(1)), "the size is required");
        assert!(zone.model.question_problems(EntryId(1)).is_empty(), "nothing left yet");
        let held = QuestionPress::Held { first: "size".into(), focus: HeldFocus::Field };
        assert_eq!(zone.model.question_reply(EntryId(1), true), Some(held), "held on a field's step");
        assert_eq!(zone.model.question_problems(EntryId(1)), BTreeMap::from([("size".to_string(), FieldProblem::Missing)]));
        zone.model.edit_question(EntryId(1), "size", FieldEdit::Picked("l".into()));
        zone.model.edit_question(EntryId(1), "name", FieldEdit::Typed("Ada Lovelace".into()));
        assert_eq!(
            zone.model.question_problems(EntryId(1)),
            BTreeMap::from([("name".to_string(), FieldProblem::TooLong { max: 8 })]),
            "shown after the press"
        );
        zone.model.edit_question(EntryId(1), "name", FieldEdit::Typed("Ada".into()));
        assert!(zone.model.leave_field(EntryId(1), "name"));
        assert!(zone.model.question_submits(EntryId(1)));
        let sent = BTreeMap::from([("name".to_string(), json!("Ada")), ("size".to_string(), json!("l"))]);
        assert_eq!(zone.model.question_reply(EntryId(1), true), Some(QuestionPress::Send(QuestionReply::Submit(sent))));
        assert_eq!(zone.model.question_reply(EntryId(1), false), Some(QuestionPress::Send(QuestionReply::Skip)));
        assert_eq!(zone.model.question_reply(EntryId(9), false), None, "no such question");
        zone.model.set_link(super::super::Link::Reconnecting);
        assert_eq!(zone.model.question_reply(EntryId(1), false), None, "the link is down");
    }

    /// Decision 11: a refused reply's reason is the waiting question's,
    /// beside its card, not the prompt input's; the next press that sends
    /// clears it, and it goes with the question's outcome. A refusal for a
    /// question no longer waiting is the prompt input's, as any request's.
    #[test]
    fn a_refused_reply_is_said_beside_its_card() {
        use super::super::harness::*;
        use super::super::ledger::Sent;
        use crate::server::agent::ReplyError;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, question(None, "Which size?")), added(2, question(None, "Again?"))]);
        let why = "session 8: question 1: field `size` is required";
        zone.model.sent(7, Sent::Reply(EntryId(1)));
        zone.model.replied(7, Err(ReplyError::Failed(why.into())));
        assert_eq!(zone.model.question_refusal(EntryId(1)), Some(why));
        assert_eq!(zone.model.question_refusal(EntryId(2)), None, "its own question's");
        assert_eq!(zone.model.refusal(), None, "not beside the prompt input");
        zone.model.edit_question(EntryId(1), "size", FieldEdit::Picked("l".into()));
        assert_eq!(zone.model.question_refusal(EntryId(1)), Some(why), "kept until it sends again");
        assert!(zone.model.question_reply(EntryId(1), true).is_some());
        assert_eq!(zone.model.question_refusal(EntryId(1)), None, "sent again");

        zone.model.sent(8, Sent::Reply(EntryId(1)));
        zone.model.replied(8, Err(ReplyError::Failed("again".into())));
        zone.feed(&[replied(1, QuestionOutcome::Skipped)]);
        assert_eq!(zone.model.question_refusal(EntryId(1)), None, "gone with its outcome");
        assert!([1, 2].into_iter().all(|id| zone.model.questions.refusal(EntryId(id)).is_none()));
        zone.model.sent(9, Sent::Reply(EntryId(1)));
        zone.model.replied(9, Err(ReplyError::Failed("session 8: question 1 was already answered".into())));
        assert_eq!(zone.model.refusal(), Some("session 8: question 1 was already answered"), "no card left to say it");
    }

    /// Decision 9's `Facts`: a waiting question stands in for the tool call
    /// it names, whose line isn't drawn while it waits and shows again once
    /// it is answered; one naming a call the zone doesn't hold stands in
    /// for none.
    #[test]
    fn a_waiting_question_stands_in_for_its_call() {
        use super::super::blocks::Place;
        use super::super::harness::*;
        use crate::agent::transcript::{ToolKind, ToolStatus};
        let mut zone = Zone::ready();
        let tool = Entry::tool("call_1".into(), "AskUserQuestion".into(), ToolKind::Other, ToolStatus::Pending);
        zone.feed(&[added(1, user("hi")), added(2, tool)]);
        let place = |zone: &Zone, id: u64| zone.model.list.place(EntryId(id), zone.model.held(EntryId(id)).unwrap());
        assert_eq!(place(&zone, 2), Place::Own);
        zone.feed(&[added(3, question(Some("call_1"), "Which size?")), added(4, question(Some("call_9"), "And?"))]);
        assert_eq!(zone.model.list.facts().questions, BTreeMap::from([(EntryId(3), Some(EntryId(2))), (EntryId(4), None)]));
        assert_eq!(place(&zone, 2), Place::Hidden { by: EntryId(3) });
        assert!(zone.model.blocks().iter().all(|block| block.entry != EntryId(2)), "the call's line isn't drawn");
        zone.feed(&[replied(3, QuestionOutcome::Skipped)]);
        assert_eq!(place(&zone, 2), Place::Own);
        assert!(zone.model.blocks().iter().any(|block| block.entry == EntryId(2)), "the call's line again");
        assert_eq!(*zone.model.list.facts(), super::super::list::facts::Facts::read(zone.model.list.entries()), "kept as read");
    }

    /// The spec's "Answered", "Withdrawn" and "A note beside a pick": the
    /// summary reads option titles, a multi-select's joined by commas, a
    /// pick with its note, and each ending.
    #[test]
    fn the_summary_of_each_outcome() {
        let form = form(vec![databases(), targets(Vec::new()), field("name", "Name", false, text(None))]);
        let values = BTreeMap::from([
            ("question_0".to_string(), FormValue::Text("pg".into())),
            ("question_0_custom".to_string(), FormValue::Text("only for tests".into())),
            ("targets".to_string(), FormValue::Many(vec!["linux".into(), "macos".into()])),
            ("name".to_string(), FormValue::Text("Ada Lovelace".into())),
        ]);
        assert_eq!(
            summary(&form, &QuestionOutcome::Answered { values }),
            Summary::Values(vec![
                ("Database".into(), "Postgres (note: only for tests)".into()),
                ("Targets".into(), "Linux, macOS".into()),
                ("Name".into(), "Ada Lovelace".into()),
            ])
        );
        assert_eq!(summary(&form, &QuestionOutcome::Skipped), Summary::Skipped);
        assert_eq!(summary(&form, &QuestionOutcome::Cancelled), Summary::Cancelled);
        assert_eq!(summary(&form, &QuestionOutcome::Withdrawn), Summary::NoLongerNeeded);
    }

    /// What the card's controls read of a draft: the typed text, the
    /// `Other` text, the note, and the row a single-select's group has
    /// focus on (the chosen option, none on `Other`, else the first).
    #[test]
    fn the_card_reads_its_controls_from_the_draft() {
        let form = form(vec![field("name", "Name", true, text(Some("Ada"))), databases(), targets(Vec::new())]);
        let mut draft = QuestionDraft::new(&form);
        assert_eq!((draft.text("name"), draft.text("question_0"), draft.text("nope")), ("Ada", "", ""));
        assert_eq!(focused_row(&form, &draft, "question_0").as_deref(), Some("pg"), "the first option");
        assert_eq!(focused_row(&form, &draft, "name"), None, "not a single-select");
        draft.edit(&form, "question_0", FieldEdit::Picked("sqlite".into()));
        draft.edit(&form, "question_0", FieldEdit::Noted("why".into()));
        assert_eq!(focused_row(&form, &draft, "question_0").as_deref(), Some("sqlite"), "the chosen one");
        assert_eq!((draft.note("question_0"), draft.other_text("question_0")), ("why", ""));
        draft.edit(&form, "question_0", FieldEdit::OtherTyped("Redis".into()));
        assert!(draft.other_chosen("question_0"));
        assert_eq!(focused_row(&form, &draft, "question_0"), None, "on the Other row");
        assert_eq!((draft.note("question_0"), draft.other_text("question_0")), ("", "Redis"));
        draft.edit(&form, "targets", FieldEdit::OtherTyped("BSD".into()));
        assert_eq!(draft.other_text("targets"), "BSD");
    }

    /// Decision 10's row: each field's `Label: value` joined by ` · `, or
    /// the ending's words.
    #[test]
    fn the_summary_rows_words() {
        let values = Summary::Values(vec![("Size".into(), "Large".into()), ("Targets".into(), "Linux, macOS".into())]);
        assert_eq!(summary_words(&values), "Size: Large \u{b7} Targets: Linux, macOS");
        assert_eq!(summary_words(&Summary::Values(Vec::new())), "Answered", "every field left empty");
        assert_eq!(summary_words(&Summary::Skipped), "Declined", "the user pressed Cancel (decision 14)");
        assert_eq!(summary_words(&Summary::Cancelled), "Cancelled");
        assert_eq!(summary_words(&Summary::NoLongerNeeded), "No longer needed");
    }

    fn untitled(key: &str, required: bool, kind: FieldKind) -> Field {
        Field { key: key.into(), title: None, description: None, required, secret: false, kind }
    }

    /// `Name` (required text), `Editor` (a single-select) and `Confirm` (a
    /// boolean): three steps and `Review`.
    fn three() -> Form {
        let editor = field(
            "editor",
            "Editor",
            false,
            FieldKind::Single { choices: vec![choice("vim", "Vim", None), choice("zed", "Zed", None)], default: None, other: None },
        );
        form(vec![field("name", "Name", true, text(None)), editor, field("confirm", "Confirm", false, FieldKind::Boolean { default: None })])
    }

    fn step(key: &str) -> QuestionStep {
        QuestionStep::Field(key.into())
    }

    /// Decision 1: a form of two fields or more has a step per field then
    /// `Review`, a form of one field has the one step, and a draft starts at
    /// the first.
    #[test]
    fn a_form_has_a_step_per_field_and_a_review_from_two_fields() {
        let one = form(vec![field("name", "Name", true, text(None))]);
        assert_eq!(steps(&one), [step("name")], "no Review for one field");
        assert_eq!(QuestionDraft::new(&one).step(), &step("name"));
        let three = three();
        assert_eq!(steps(&three), [step("name"), step("editor"), step("confirm"), QuestionStep::Review]);
        assert_eq!(QuestionDraft::new(&three).step(), &step("name"), "starts at the first field");
        assert_eq!(steps(&form(Vec::new())), [step("")], "a form of no field has one step of no field");
        let mut draft = QuestionDraft::new(&one);
        assert_eq!(jump(&one, &mut draft, QuestionStep::Review), step("name"), "Review isn't a step of one field");
        assert_eq!(neighbour(&one, &mut draft, Direction::Following), step("name"));
        assert_eq!(neighbour(&one, &mut draft, Direction::Previous), step("name"));
    }

    /// Decision 2: `next` checks the step's field alone and moves on, the
    /// last field to `Review`; `back` keeps everything and touches nothing.
    #[test]
    fn next_checks_the_step_and_back_checks_nothing() {
        let form = three();
        let mut draft = QuestionDraft::new(&form);
        assert_eq!(back(&form, &mut draft), None, "none on the first step");
        assert_eq!(next(&form, &mut draft), Next::Held { key: "name".into() }, "required and empty");
        assert_eq!(draft.step(), &step("name"));
        assert!(shown_problems(&form, &draft).contains_key("name"), "its error shows");
        draft.edit(&form, "name", FieldEdit::Typed("Ada".into()));
        assert_eq!(next(&form, &mut draft), Next::Moved(step("editor")));
        assert_eq!(next(&form, &mut draft), Next::Moved(step("confirm")), "an optional field left empty passes");
        assert_eq!(next(&form, &mut draft), Next::Moved(QuestionStep::Review), "the last field goes to Review");
        let touched = draft.touched.clone();
        assert_eq!(back(&form, &mut draft), Some(step("confirm")), "Review back to the last field");
        assert_eq!(back(&form, &mut draft), Some(step("editor")));
        assert_eq!(draft.touched, touched, "nothing touched");
        assert_eq!(draft.text("name"), "Ada", "every value kept");
        assert_eq!(back(&form, &mut draft), Some(step("name")));
        assert_eq!(back(&form, &mut draft), None);
    }

    /// Decision 2: a form of one field is its one step: `next` submits when
    /// the field passes and holds when it doesn't; `back` is none.
    #[test]
    fn next_on_a_one_field_form_submits_or_holds() {
        let form = form(vec![field("name", "Name", true, text(None))]);
        let mut draft = QuestionDraft::new(&form);
        assert_eq!(next(&form, &mut draft), Next::Held { key: "name".into() });
        draft.edit(&form, "name", FieldEdit::Typed("Ada".into()));
        assert_eq!(next(&form, &mut draft), Next::Submit);
        assert_eq!(back(&form, &mut draft), None);
        assert_eq!(draft.step(), &step("name"));
    }

    /// Decision 2: a jump and a neighbour move without a check, past an
    /// invalid field, touching the field left; the neighbour wraps.
    #[test]
    fn a_jump_and_a_neighbour_move_without_checking() {
        let form = three();
        let mut draft = QuestionDraft::new(&form);
        assert_eq!(jump(&form, &mut draft, step("confirm")), step("confirm"), "past the empty required field");
        assert!(draft.touched.contains("name"), "the field left is touched, its error shows");
        assert_eq!(jump(&form, &mut draft, QuestionStep::Review), QuestionStep::Review);
        assert_eq!(jump(&form, &mut draft, step("nope")), QuestionStep::Review, "a step the form doesn't hold");
        assert_eq!(neighbour(&form, &mut draft, Direction::Following), step("name"), "wraps to the first");
        assert_eq!(neighbour(&form, &mut draft, Direction::Previous), QuestionStep::Review, "wraps to the last");
        assert_eq!(neighbour(&form, &mut draft, Direction::Previous), step("confirm"));
        assert_eq!(draft.touched, BTreeSet::from(["name".to_string(), "confirm".to_string()]), "only the fields left");
    }

    /// Decision 2: `submit` sends every value, or holds with every error
    /// shown, naming the first invalid field and where focus goes.
    #[test]
    fn submit_sends_every_value_or_holds_on_the_first_invalid_field() {
        let form = three();
        let mut draft = QuestionDraft::new(&form);
        jump(&form, &mut draft, QuestionStep::Review);
        assert_eq!(submit(&form, &mut draft), Submit::Held { first: "name".into(), focus: HeldFocus::Row });
        assert!(draft.submitted && shown_problems(&form, &draft).contains_key("name"));
        assert_eq!(draft.step(), &QuestionStep::Review, "the step stays");
        draft.edit(&form, "name", FieldEdit::Typed("Ada".into()));
        draft.edit(&form, "editor", FieldEdit::Picked("zed".into()));
        let sent = BTreeMap::from([("name".to_string(), json!("Ada")), ("editor".to_string(), json!("zed")), ("confirm".to_string(), json!(false))]);
        assert_eq!(submit(&form, &mut draft), Submit::Send(sent));

        let one = self::form(vec![field("name", "Name", true, text(None))]);
        let mut draft = QuestionDraft::new(&one);
        assert_eq!(submit(&one, &mut draft), Submit::Held { first: "name".into(), focus: HeldFocus::Field });
    }

    /// Decision 3: a one-field form has no step tabs; a three-field form's
    /// carry the fields' titles (`Question N` for none), `Review`, and the
    /// marks, the active tab apart from its mark.
    #[test]
    fn the_step_tabs_name_each_field_and_mark_it() {
        let one = form(vec![field("name", "Name", true, text(None))]);
        assert_eq!(step_tabs(&one, &QuestionDraft::new(&one)), None, "so no counter either");

        let form = form(vec![
            field("name", "Name", true, text(None)),
            untitled("second", false, text(None)),
            field("confirm", "Confirm", false, FieldKind::Boolean { default: None }),
        ]);
        let mut draft = QuestionDraft::new(&form);
        let tabs = step_tabs(&form, &draft).unwrap();
        let titles: Vec<String> = tabs
            .tabs
            .iter()
            .map(|tab| match tab {
                StepTab::Field { title, .. } => title.clone(),
                StepTab::Review => "Review".into(),
            })
            .collect();
        assert_eq!(titles, ["Name", "Question 2", "Confirm", "Review"]);
        assert_eq!((tabs.active, tabs.counter), (0, Counter::Field { index: 1, of: 3 }));
        let mark = |draft: &QuestionDraft, at: usize| match &step_tabs(&form, draft).unwrap().tabs[at] {
            StepTab::Field { mark, .. } => *mark,
            StepTab::Review => panic!("Review has no mark"),
        };
        assert_eq!(mark(&draft, 0), StepMark::Unanswered, "required and empty, its error not shown");
        assert_eq!(mark(&draft, 1), StepMark::Unanswered, "an optional field left empty");
        assert_eq!(mark(&draft, 2), StepMark::Unanswered, "a boolean at its default");
        draft.touch("name");
        assert_eq!(mark(&draft, 0), StepMark::Invalid, "its error shows now");
        draft.edit(&form, "name", FieldEdit::Typed("Ada".into()));
        assert_eq!(mark(&draft, 0), StepMark::Answered, "the active tab keeps its mark");
        draft.edit(&form, "confirm", FieldEdit::Checked(true));
        assert_eq!(mark(&draft, 2), StepMark::Answered);
        jump(&form, &mut draft, QuestionStep::Review);
        let tabs = step_tabs(&form, &draft).unwrap();
        assert_eq!((tabs.active, tabs.counter), (3, Counter::Review { answered: 2, of: 3 }));
        assert_eq!(Counter::Field { index: 2, of: 3 }.words(), "2 of 3");
        assert_eq!(tabs.counter.words(), "2 of 3 answered");
    }

    /// Decision 3: the review reads each answer as a person does: a choice's
    /// title, `Yes` or `No`, a multi-select's titles, `Other`'s text, no
    /// answer for an optional field left empty, and the problem of a
    /// required one left untouched.
    #[test]
    fn the_review_reads_each_answer() {
        let form = form(vec![
            field("name", "Name", true, text(None)),
            databases(),
            targets(Vec::new()),
            field("confirm", "Confirm", false, FieldKind::Boolean { default: None }),
            field("token", "Token", false, text(None)),
        ]);
        let mut draft = QuestionDraft::new(&form);
        let answers = |draft: &QuestionDraft| review_rows(&form, draft).into_iter().map(|row| row.answer).collect::<Vec<_>>();
        assert_eq!(
            answers(&draft),
            [
                ReviewAnswer::Problem(FieldProblem::Missing),
                ReviewAnswer::Problem(FieldProblem::Missing),
                ReviewAnswer::NoAnswer,
                ReviewAnswer::NoAnswer,
                ReviewAnswer::NoAnswer
            ],
            "a required field left untouched is a problem, an optional one no answer"
        );
        draft.edit(&form, "name", FieldEdit::Typed("Ada".into()));
        draft.edit(&form, "question_0", FieldEdit::Picked("pg".into()));
        draft.edit(&form, "targets", FieldEdit::Toggled("linux".into()));
        draft.edit(&form, "targets", FieldEdit::Toggled("macos".into()));
        draft.edit(&form, "confirm", FieldEdit::Checked(true));
        let values = answers(&draft);
        assert_eq!(values[0], ReviewAnswer::Value("Ada".into()));
        assert_eq!(values[1], ReviewAnswer::Value("Postgres".into()), "a choice's title");
        assert_eq!(values[2], ReviewAnswer::Value("Linux, macOS".into()));
        assert_eq!(values[3], ReviewAnswer::Value("Yes".into()));
        draft.edit(&form, "confirm", FieldEdit::Checked(false));
        draft.touch("confirm");
        assert_eq!(answers(&draft)[3], ReviewAnswer::Value("No".into()), "a boolean left unchecked on purpose");
        draft.edit(&form, "question_0", FieldEdit::OtherTyped("Redis".into()));
        assert_eq!(answers(&draft)[1], ReviewAnswer::Value("Redis".into()), "Other's text");
        let rows = review_rows(&form, &draft);
        assert_eq!((rows[1].key.as_str(), rows[1].title.as_str()), ("question_0", "Database"));
    }

    /// A review row's answer as it reads: the value, `No answer`, and a
    /// problem as a capitalised phrase (`Required` for a missing answer).
    #[test]
    fn a_review_answer_reads_as_words() {
        assert_eq!(ReviewAnswer::Value("Ada".into()).words(), "Ada");
        assert_eq!(ReviewAnswer::NoAnswer.words(), "No answer");
        assert_eq!(ReviewAnswer::Problem(FieldProblem::Missing).words(), "Required");
        assert_eq!(ReviewAnswer::Problem(FieldProblem::TooLong { max: 8 }).words(), "Takes at most 8 characters");
    }

    /// Decision 3: the buttons on the first, a middle and the last field's
    /// step and on `Review`; a one-field form's `Submit` and no `Back`.
    #[test]
    fn the_buttons_follow_the_step() {
        let form = three();
        let mut draft = QuestionDraft::new(&form);
        let first = CardButtons::Field { back: Back::Disabled, forward: Forward::Next };
        assert_eq!(card_buttons(&form, &draft), first);
        jump(&form, &mut draft, step("editor"));
        assert_eq!(card_buttons(&form, &draft), CardButtons::Field { back: Back::Enabled, forward: Forward::Next });
        jump(&form, &mut draft, step("confirm"));
        assert_eq!(card_buttons(&form, &draft), CardButtons::Field { back: Back::Enabled, forward: Forward::Next }, "Next, not Submit");
        jump(&form, &mut draft, QuestionStep::Review);
        assert_eq!(card_buttons(&form, &draft), CardButtons::Review);
        let one = self::form(vec![field("name", "Name", true, text(None))]);
        let draft = QuestionDraft::new(&one);
        assert_eq!(card_buttons(&one, &draft), CardButtons::Field { back: Back::Absent, forward: Forward::Submit });
        assert_eq!(shown_fields(&one, &draft).iter().map(|field| field.key.as_str()).collect::<Vec<_>>(), ["name"]);
    }

    /// Decision 3: one field per step, none on `Review`; a key the form
    /// doesn't hold reads as the first field.
    #[test]
    fn a_step_shows_its_one_field() {
        let form = three();
        let mut draft = QuestionDraft::new(&form);
        let shown = |draft: &QuestionDraft| shown_fields(&form, draft).iter().map(|field| field.key.clone()).collect::<Vec<_>>();
        assert_eq!(shown(&draft), ["name"]);
        jump(&form, &mut draft, step("confirm"));
        assert_eq!(shown(&draft), ["confirm"]);
        jump(&form, &mut draft, QuestionStep::Review);
        assert!(shown(&draft).is_empty());
        let other = self::form(vec![field("a", "A", false, text(None))]);
        let mut stray = QuestionDraft::new(&other);
        stray.step = step("gone");
        assert_eq!(shown_fields(&other, &stray).iter().map(|field| field.key.as_str()).collect::<Vec<_>>(), ["a"]);
    }

    /// Decision 7: the first stop of a text, a checkbox, a select with and
    /// without a choice, a multi-select, and `Review`.
    #[test]
    fn the_first_stop_of_each_step() {
        let form = form(vec![
            field("name", "Name", true, text(None)),
            databases(),
            targets(Vec::new()),
            field("confirm", "Confirm", false, FieldKind::Boolean { default: None }),
        ]);
        let mut draft = QuestionDraft::new(&form);
        assert_eq!(first_stop(&form, &draft), FirstStop::Field("name".into()));
        jump(&form, &mut draft, step("question_0"));
        assert_eq!(first_stop(&form, &draft), FirstStop::Option("question_0".into(), "pg".into()), "no choice: the first option");
        draft.edit(&form, "question_0", FieldEdit::Picked("sqlite".into()));
        assert_eq!(first_stop(&form, &draft), FirstStop::Option("question_0".into(), "sqlite".into()), "the chosen option");
        jump(&form, &mut draft, step("targets"));
        assert_eq!(first_stop(&form, &draft), FirstStop::Option("targets".into(), "linux".into()));
        jump(&form, &mut draft, step("confirm"));
        assert_eq!(first_stop(&form, &draft), FirstStop::Field("confirm".into()));
        jump(&form, &mut draft, QuestionStep::Review);
        assert_eq!(first_stop(&form, &draft), FirstStop::Row("name".into()), "Review's first row");
        let empty = self::form(Vec::new());
        assert_eq!(first_stop(&empty, &QuestionDraft::new(&empty)), FirstStop::Forward);
    }

    fn key(place: KeyPlace, keystroke: &'static str) -> Option<QuestionCommand> {
        question_key(place, &Keystroke::parse(keystroke).unwrap(), false)
    }

    /// Decision 4's table, every row, and what is left to the controls.
    #[test]
    fn a_key_in_a_place_maps_to_its_command() {
        use Direction::{Following, Previous};
        use KeyPlace::*;
        use QuestionCommand::*;
        for place in [StepTabs, TextInput, Choices, Button, ReviewRow] {
            assert_eq!(key(place, "ctrl-pagedown"), Some(Step(Following)), "{place:?}");
            assert_eq!(key(place, "ctrl-pageup"), Some(Step(Previous)), "{place:?}");
            assert_eq!(key(place, "escape"), Some(Leave), "{place:?}");
            for left_alone in ["1", "9", "up", "down", "left", "right", "home", "end", "pagedown", "tab", "a"] {
                assert_eq!(key(place, left_alone), None, "{left_alone} in {place:?} is the control's");
            }
        }
        assert_eq!(key(TextInput, "enter"), Some(Next));
        assert_eq!(key(Choices, "enter"), Some(Next));
        assert_eq!(key(StepTabs, "enter"), Some(EnterStep));
        assert_eq!(key(StepTabs, "space"), Some(EnterStep));
        assert_eq!((key(Button, "enter"), key(ReviewRow, "enter")), (None, None), "the control's own press");
        assert_eq!((key(Button, "space"), key(ReviewRow, "space")), (None, None));
        assert_eq!((key(TextInput, "space"), key(Choices, "space")), (None, None));
        for modified in ["shift-enter", "ctrl-enter", "alt-enter", "cmd-enter", "ctrl-shift-pagedown", "alt-pagedown", "shift-escape"] {
            assert_eq!(key(TextInput, modified), None, "{modified}");
        }
    }

    /// While an input method composes every key is left to it.
    #[test]
    fn every_key_is_the_compositions_while_it_composes() {
        for keystroke in ["enter", "escape", "ctrl-pagedown", "space"] {
            for place in [KeyPlace::StepTabs, KeyPlace::TextInput, KeyPlace::Choices, KeyPlace::Button, KeyPlace::ReviewRow] {
                assert_eq!(question_key(place, &Keystroke::parse(keystroke).unwrap(), true), None, "{keystroke} in {place:?}");
            }
        }
    }

    /// The bound actions map as their keys do, and are the composition's
    /// while it composes.
    #[test]
    fn a_bound_action_is_the_keys_command_unless_composing() {
        use Direction::{Following, Previous};
        for (action, keystroke, command) in [
            (CardAction::NextStep, "ctrl-pagedown", QuestionCommand::Step(Following)),
            (CardAction::PreviousStep, "ctrl-pageup", QuestionCommand::Step(Previous)),
            (CardAction::Escape, "escape", QuestionCommand::Leave),
        ] {
            assert_eq!(card_action(action, false), Some(command), "{action:?}");
            assert_eq!(card_action(action, true), None, "{action:?} while composing");
            assert_eq!(key(KeyPlace::Button, keystroke), card_action(action, false), "{keystroke} is {action:?}");
        }
    }

    /// Two waiting questions step independently, a step moves only a
    /// waiting question that has a draft, and a question that collapses
    /// mid-step drops its step with its draft.
    #[test]
    fn two_waiting_questions_step_independently() {
        use super::super::harness::*;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, question(None, "Which size?")), added(2, question(None, "Again?"))]);
        let step_of = |zone: &Zone, id: u64| zone.model.question_step(EntryId(id)).cloned();
        assert_eq!((step_of(&zone, 1), step_of(&zone, 2)), (Some(step("size")), Some(step("size"))));
        assert_eq!(zone.model.question_next(EntryId(1)), Some(Next::Held { key: "size".into() }), "required and empty");
        zone.model.edit_question(EntryId(1), "size", FieldEdit::Picked("l".into()));
        assert_eq!(zone.model.question_next(EntryId(1)), Some(Next::Moved(step("name"))));
        assert_eq!((step_of(&zone, 1), step_of(&zone, 2)), (Some(step("name")), Some(step("size"))), "the other stays");
        assert_eq!(zone.model.question_back(EntryId(1)), Some(step("size")));
        assert_eq!(zone.model.question_jump(EntryId(2), QuestionStep::Review), Some(QuestionStep::Review));
        assert_eq!(zone.model.question_neighbour(EntryId(2), Direction::Following), Some(step("size")));
        assert_eq!(zone.model.question_buttons(EntryId(1)), Some(CardButtons::Field { back: Back::Disabled, forward: Forward::Next }));
        assert_eq!(zone.model.question_first_stop(EntryId(1)), Some(FirstStop::Option("size".into(), "l".into())));
        assert_eq!(zone.model.question_review(EntryId(1)).len(), 2);
        assert!(zone.model.question_step_tabs(EntryId(1)).is_some());
        let entry = EntryId(9);
        assert_eq!(zone.model.question_next(entry), None, "no draft");
        assert_eq!(zone.model.question_back(entry), None);
        assert_eq!(zone.model.question_jump(entry, QuestionStep::Review), None);
        assert_eq!(zone.model.question_neighbour(entry, Direction::Previous), None);
        assert_eq!(zone.model.question_step(entry), None);
        assert_eq!((zone.model.question_buttons(entry), zone.model.question_step_tabs(entry)), (None, None));

        // Question 1 gets its outcome mid-step: its step goes with its draft.
        zone.feed(&[replied(1, QuestionOutcome::Skipped)]);
        assert_eq!(step_of(&zone, 1), None);
        assert_eq!(zone.model.question_next(EntryId(1)), None);
        assert_eq!(step_of(&zone, 2), Some(step("size")));
    }
}
