//! A waiting question's draft and what its card shows of it (OpenSpec
//! change `agents-form-elicitation`, decision 9): the value typed or chosen
//! for each field, the fields the person has left, the problems shown, the
//! values a submit sends, the option preview shown and where, and the
//! summary of an answered question.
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

/// A waiting question's draft: a value per field, starting from the
/// defaults, the fields the person has left (`touched`), whether `Submit`
/// was pressed, and the option the card's focus is on, which the preview
/// follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionDraft {
    pub fields: BTreeMap<String, FieldDraft>,
    pub touched: BTreeSet<String>,
    pub submitted: bool,
    /// The focused option, as its field's key and its value.
    pub focused: Option<(String, String)>,
}

impl QuestionDraft {
    /// A fresh draft of `form`: each field at its default.
    pub fn new(form: &Form) -> Self {
        let fields = form.fields.iter().map(|field| (field.key.clone(), default_of(field))).collect();
        Self { fields, touched: BTreeSet::new(), submitted: false, focused: None }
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

/// Whether `Submit` is enabled: no field breaks its rules.
pub fn can_submit(form: &Form, draft: &QuestionDraft) -> bool {
    problems(form, draft).is_empty()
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
/// `Answered` when every field was left empty, or `Skipped`, `Cancelled`
/// or `No longer needed`.
pub fn summary_words(summary: &Summary) -> String {
    match summary {
        Summary::Values(values) if values.is_empty() => "Answered".into(),
        Summary::Values(values) => {
            values.iter().map(|(label, value)| format!("{label}: {value}")).collect::<Vec<_>>().join(" \u{b7} ")
        }
        Summary::Skipped => "Skipped".into(),
        Summary::Cancelled => "Cancelled".into(),
        Summary::NoLongerNeeded => "No longer needed".into(),
    }
}

/// What a press on a question card's `Submit` or `Skip` sends: the checked
/// values, or a skip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionReply {
    Submit(BTreeMap<String, Value>),
    Skip,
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
            | Entry::Failure(_)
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
    /// `Skip` sends: none while nothing can be sent, or for a submit while
    /// a field breaks its rules, which shows every field's problem from
    /// then on.
    pub fn question_reply(&mut self, entry: EntryId, submit: bool) -> Option<QuestionReply> {
        if !self.can_send() {
            return None;
        }
        let form = self.waiting(entry).map(|(form, _)| form.clone())?;
        let reply = if submit {
            let draft = self.questions.draft_mut(entry)?;
            draft.submitted = true;
            can_submit(&form, draft).then(|| QuestionReply::Submit(values(&form, draft)))?
        } else {
            QuestionReply::Skip
        };
        // Sent again: the last refusal's reason goes.
        self.questions.clear_refusal(entry);
        Some(reply)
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
            | Entry::Failure(_)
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
        assert_eq!(zone.model.question_reply(EntryId(1), true), None);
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
        assert_eq!(zone.model.question_reply(EntryId(1), true), Some(QuestionReply::Submit(sent)));
        assert_eq!(zone.model.question_reply(EntryId(1), false), Some(QuestionReply::Skip));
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
        assert_eq!(summary_words(&Summary::Skipped), "Skipped");
        assert_eq!(summary_words(&Summary::Cancelled), "Cancelled");
        assert_eq!(summary_words(&Summary::NoLongerNeeded), "No longer needed");
    }
}
