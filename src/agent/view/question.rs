//! A waiting question's card in an agent zone, and an answered one's row
//! (OpenSpec change `agents-form-elicitation`, decision 10).
//!
//! The card is a `Card` holding a `FieldSet` named and titled by the
//! agent's message, a `Field` per field, then `Skip` (outline) and `Submit`
//! (default, disabled while a field breaks its rules). A text, number or
//! integer field is an `Input` (masked for a secret field; a `date` or
//! `date-time` one with its format as the placeholder, gap G29), a boolean
//! a `Checkbox`, a single-select a `RadioGroup` (its `Other` row and, once
//! a real option is picked, an `Add a note` field under it, G28), a
//! multi-select a checkbox group (its `Other` row, G28), and a select whose
//! options carry previews sits in a `ChoicePreview` (G27). Answered, the
//! question is an `Item`: `message-circle`, the message, the summary.
//!
//! The view keeps each waiting question's controls ([`QuestionCard`]): the
//! inputs, which hold what is typed, and the handles of its stops. The
//! draft, its problems, the preview shown and what a press sends are the
//! model's ([`crate::agent::model::ChatModel`]): every edit asks the agent,
//! which asks the model (`fcis R1`). Nothing here reads or writes outside
//! the zone (`process R14`).

use gpui::{
    App, AppContext as _, Entity, FocusHandle, Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, SharedString, Subscription, WeakEntity, Window, div,
};

use brindle_ui::{
    Button, ButtonVariant, Card, CardContent, Checkbox, CheckboxOther, ChoicePreview, Field, FieldDescription, FieldError,
    FieldGroup, FieldLabel, FieldLegend, FieldLegendVariant, FieldOrientation, FieldSet, HitTargetExt as _, Icon, Input, Item,
    PreviewPlacement, RadioGroup, RadioItem, RadioOther, TextInput, TextInputEvent,
};

use super::{AgentView, hit_name, response};
use crate::actions::AgentCancel;
use crate::agent::model::{self, FieldDraft, FieldEdit, Placement, SingleChoice};
use crate::agent::transcript::form::{FieldProblem, MAX_ANSWER_TEXT};
use crate::agent::transcript::{EntryId, Field as FormField, FieldKind, Form, TextFormat};
use crate::pointer_hook::{AgentStop, QuestionPart};
use crate::settings::Settings;

/// The `Other` row's key in a single-select's radio group: no option's
/// value, which never holds a control character (`acp/limits.rs`).
const OTHER_ROW: &str = "\u{1}other";

/// The key the `Other` row's input is named by through the group's namer.
const OTHER_INPUT: &str = "\u{1}other-input";

/// The note box's label (G28, "a note beside a pick").
pub const ADD_A_NOTE: &str = "Add a note";

/// The card's buttons' labels.
pub const SKIP: &str = "Skip";
pub const SUBMIT: &str = "Submit";

/// A `date` field's placeholder, its format (G29).
pub const DATE_FORMAT: &str = "YYYY-MM-DD";

/// A `date-time` field's placeholder, its format (G29).
pub const DATE_TIME_FORMAT: &str = "YYYY-MM-DDThh:mm:ssZ";

/// A text field's placeholder: a date's or a date and time's format (G29),
/// else none.
pub fn text_placeholder(format: Option<TextFormat>) -> Option<&'static str> {
    match format? {
        TextFormat::Date => Some(DATE_FORMAT),
        TextFormat::DateTime => Some(DATE_TIME_FORMAT),
        TextFormat::Email | TextFormat::Uri => None,
    }
}

/// The preview's place as the card lays it out.
pub fn preview_placement(placement: Placement) -> PreviewPlacement {
    match placement {
        Placement::Beside => PreviewPlacement::Beside,
        Placement::Below => PreviewPlacement::Below,
    }
}

/// One field's controls.
pub(super) enum Control {
    /// A text, number or integer field's input.
    Text(Entity<TextInput>),
    /// A boolean's checkbox.
    Boolean(FocusHandle),
    /// A single-select's group, one stop, and with an `Other` answer the
    /// `Other` row's input and the note box's.
    Single { group: FocusHandle, other: Option<(Entity<TextInput>, Entity<TextInput>)> },
    /// A multi-select's checkboxes by option value, and with an `Other`
    /// answer the `Other` row's checkbox and input.
    Multi { boxes: Vec<(String, FocusHandle)>, other: Option<(FocusHandle, Entity<TextInput>)> },
}

/// One field of a card: its key and its controls.
pub(super) struct CardField {
    pub key: String,
    pub control: Control,
}

/// A waiting question's controls, kept while it waits.
pub(super) struct QuestionCard {
    pub entry: EntryId,
    pub fields: Vec<CardField>,
    pub skip: FocusHandle,
    pub submit: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl QuestionCard {
    /// The card of waiting question `entry` with form `form`, its inputs
    /// holding `draft`'s text, each control telling the view what changed.
    pub fn new(
        entry: EntryId,
        form: &Form,
        draft: &model::QuestionDraft,
        window: &mut Window,
        cx: &mut gpui::Context<AgentView>,
    ) -> Self {
        let mut subscriptions = Vec::new();
        let mut fields = Vec::new();
        for field in &form.fields {
            let key = field.key.clone();
            let control = match &field.kind {
                FieldKind::Text { format, .. } => {
                    let text = draft.text(&key);
                    let input = text_input(text, field.label(), text_placeholder(*format), field.secret, field.required, cx);
                    watch_text(&input, entry, &key, FieldEdit::Typed, &mut subscriptions, cx);
                    leave_on_blur(&input.focus_handle(cx), entry, &key, &mut subscriptions, window, cx);
                    Control::Text(input)
                }
                FieldKind::Number { .. } | FieldKind::Integer { .. } => {
                    let input = text_input(draft.text(&key), field.label(), None, field.secret, field.required, cx);
                    watch_text(&input, entry, &key, FieldEdit::Typed, &mut subscriptions, cx);
                    leave_on_blur(&input.focus_handle(cx), entry, &key, &mut subscriptions, window, cx);
                    Control::Text(input)
                }
                FieldKind::Boolean { .. } => {
                    let handle = cx.focus_handle();
                    leave_on_blur(&handle, entry, &key, &mut subscriptions, window, cx);
                    Control::Boolean(handle)
                }
                FieldKind::Single { other, .. } => {
                    let group = cx.focus_handle();
                    // The preview follows the group's focused row.
                    let (focus_key, blur_key) = (key.clone(), key.clone());
                    subscriptions.push(cx.on_focus(&group, window, move |_, window, cx| {
                        let key = focus_key.clone();
                        after_draw(window, cx, move |view, cx| {
                            let value = view.agent.read(cx).model().question_focused_row(entry, &key);
                            view.focus_option(entry, value.map(|value| (key, value)), cx);
                        });
                    }));
                    subscriptions.push(cx.on_blur(&group, window, move |_, window, cx| {
                        let key = blur_key.clone();
                        after_draw(window, cx, move |view, cx| {
                            view.focus_option(entry, None, cx);
                            view.leave_field(entry, &key, cx);
                        });
                    }));
                    let other = other.as_ref().map(|other| {
                        let typed = text_input(draft.other_text(&key), &other.title, None, field.secret, false, cx);
                        watch_text(&typed, entry, &key, FieldEdit::OtherTyped, &mut subscriptions, cx);
                        leave_on_blur(&typed.focus_handle(cx), entry, &key, &mut subscriptions, window, cx);
                        let note = text_input(draft.note(&key), ADD_A_NOTE, None, field.secret, false, cx);
                        watch_text(&note, entry, &key, FieldEdit::Noted, &mut subscriptions, cx);
                        (typed, note)
                    });
                    Control::Single { group, other }
                }
                FieldKind::Multi { choices, other, .. } => {
                    let boxes: Vec<(String, FocusHandle)> =
                        choices.iter().map(|choice| (choice.value.clone(), cx.focus_handle())).collect();
                    for (value, handle) in &boxes {
                        let (focus_key, value) = (key.clone(), value.clone());
                        subscriptions.push(cx.on_focus(handle, window, move |_, window, cx| {
                            let focused = Some((focus_key.clone(), value.clone()));
                            after_draw(window, cx, move |view, cx| view.focus_option(entry, focused, cx));
                        }));
                        let blur_key = key.clone();
                        subscriptions.push(cx.on_blur(handle, window, move |_, window, cx| {
                            let key = blur_key.clone();
                            after_draw(window, cx, move |view, cx| {
                                view.focus_option(entry, None, cx);
                                view.leave_field(entry, &key, cx);
                            });
                        }));
                    }
                    let other = other.as_ref().map(|other| {
                        let handle = cx.focus_handle();
                        leave_on_blur(&handle, entry, &key, &mut subscriptions, window, cx);
                        let typed = text_input(draft.other_text(&key), &other.title, None, field.secret, false, cx);
                        watch_text(&typed, entry, &key, FieldEdit::OtherTyped, &mut subscriptions, cx);
                        leave_on_blur(&typed.focus_handle(cx), entry, &key, &mut subscriptions, window, cx);
                        (handle, typed)
                    });
                    Control::Multi { boxes, other }
                }
            };
            fields.push(CardField { key, control });
        }
        Self { entry, fields, skip: cx.focus_handle(), submit: cx.focus_handle(), _subscriptions: subscriptions }
    }

    /// The card's stops in order, each with its name: each field's controls
    /// (a select's group, its `Other` input, the note box once a real
    /// option is picked; a multi-select's checkboxes, its `Other` checkbox
    /// and input), then `Skip`, then `Submit` while it is enabled.
    pub fn stops(&self, model: &model::ChatModel, cx: &App) -> Vec<(QuestionPart, FocusHandle)> {
        let draft = model.question_draft(self.entry);
        let mut stops = Vec::new();
        for field in &self.fields {
            let key = field.key.clone();
            match &field.control {
                Control::Text(input) => stops.push((QuestionPart::Field(key), input.focus_handle(cx))),
                Control::Boolean(handle) => stops.push((QuestionPart::Field(key), handle.clone())),
                Control::Single { group, other } => {
                    let row = model.question_focused_row(self.entry, &key);
                    let part = match row {
                        Some(value) => QuestionPart::Option(key.clone(), value),
                        None if draft.is_some_and(|draft| draft.other_chosen(&key)) => QuestionPart::OtherRow(key.clone()),
                        None => QuestionPart::Field(key.clone()),
                    };
                    stops.push((part, group.clone()));
                    if let Some((typed, note)) = other {
                        stops.push((QuestionPart::Other(key.clone()), typed.focus_handle(cx)));
                        if draft.is_some_and(|draft| draft.chosen(&key).is_some()) {
                            stops.push((QuestionPart::Note(key.clone()), note.focus_handle(cx)));
                        }
                    }
                }
                Control::Multi { boxes, other } => {
                    for (value, handle) in boxes {
                        stops.push((QuestionPart::Option(key.clone(), value.clone()), handle.clone()));
                    }
                    if let Some((handle, typed)) = other {
                        stops.push((QuestionPart::OtherRow(key.clone()), handle.clone()));
                        stops.push((QuestionPart::Other(key.clone()), typed.focus_handle(cx)));
                    }
                }
            }
        }
        stops.push((QuestionPart::Cancel, self.skip.clone()));
        if model.question_submits(self.entry) {
            stops.push((QuestionPart::Submit, self.submit.clone()));
        }
        stops
    }

    /// Whether an input method composes in one of the card's inputs.
    fn composing(&self, cx: &App) -> bool {
        self.inputs().any(|input| input.read(cx).composing())
    }

    /// Whether one of the card's text inputs (a text field's, an `Other`
    /// input or the note box) has focus.
    fn input_focused(&self, window: &Window, cx: &App) -> bool {
        self.inputs().any(|input| input.focus_handle(cx).is_focused(window))
    }

    fn inputs(&self) -> impl Iterator<Item = &Entity<TextInput>> {
        self.fields.iter().flat_map(|field| match &field.control {
            Control::Text(input) => vec![input],
            Control::Boolean(_) => Vec::new(),
            Control::Single { other, .. } => other.iter().flat_map(|(typed, note)| [typed, note]).collect(),
            Control::Multi { other, .. } => other.iter().map(|(_, typed)| typed).collect(),
        })
    }
}

/// A text input named `name`, holding `text`, with `placeholder`, masked
/// for a secret field, read as required for a required one, stopping at
/// [`MAX_ANSWER_TEXT`] (decision 6: the core refuses a longer value, so the
/// input never holds one).
fn text_input(
    text: &str,
    name: &str,
    placeholder: Option<&'static str>,
    secret: bool,
    required: bool,
    cx: &mut gpui::Context<AgentView>,
) -> Entity<TextInput> {
    let (text, name) = (text.to_string(), name.to_string());
    cx.new(|cx| {
        let input = TextInput::new(&text, cx).with_name(name).required(required).max_len(MAX_ANSWER_TEXT);
        let input = if secret { input.masked() } else { input };
        match placeholder {
            Some(placeholder) => input.with_placeholder(placeholder),
            None => input,
        }
    })
}

/// Each change of `input`'s text asks the agent to edit field `key` of
/// question `entry` with `edit` of the text.
fn watch_text(
    input: &Entity<TextInput>,
    entry: EntryId,
    key: &str,
    edit: fn(String) -> FieldEdit,
    subscriptions: &mut Vec<Subscription>,
    cx: &mut gpui::Context<AgentView>,
) {
    let key = key.to_string();
    subscriptions.push(cx.subscribe(input, move |view, input, _: &TextInputEvent, cx| {
        let text = input.read(cx).text().to_string();
        view.edit_question(entry, &key, edit(text), cx);
    }));
}

/// Focus leaving `handle` marks field `key` of question `entry` left: its
/// problem shows from then on.
fn leave_on_blur(
    handle: &FocusHandle,
    entry: EntryId,
    key: &str,
    subscriptions: &mut Vec<Subscription>,
    window: &mut Window,
    cx: &mut gpui::Context<AgentView>,
) {
    let key = key.to_string();
    subscriptions.push(cx.on_blur(handle, window, move |_, window, cx| {
        let key = key.clone();
        after_draw(window, cx, move |view, cx| view.leave_field(entry, &key, cx));
    }));
}

/// Runs `f` once the draw that told a focus listener is over: GPUI tells
/// them inside the draw, where a `notify` marks nothing dirty, so what
/// they change would wait for some other frame to show.
fn after_draw(
    window: &Window,
    cx: &mut gpui::Context<AgentView>,
    f: impl FnOnce(&mut AgentView, &mut gpui::Context<AgentView>) + 'static,
) {
    cx.defer_in(window, move |view, _, cx| f(view, cx));
}

/// The id of field `key`'s `part` in question `entry`'s card: keyed by the
/// field, since gpui rejects two nodes with one id among siblings.
fn field_id(part: &str, entry: EntryId, key: &str) -> gpui::ElementId {
    gpui::ElementId::Name(format!("{part}-{}-{key}", entry.0).into())
}

/// A field's label, required or not.
fn label(field: &FormField) -> FieldLabel {
    FieldLabel::new(field.label().to_string()).required(field.required)
}

/// A field's error: its label, then why (`Name is required`), shown under
/// the field and read in its control's description (decision 10).
fn error_text(field: &FormField, problems: &std::collections::BTreeMap<String, FieldProblem>) -> Option<SharedString> {
    problems.get(&field.key).map(|problem| format!("{} {problem}", field.label()).into())
}

/// The card of waiting question `entry` whose message is `message`, as the
/// model and the view's [`QuestionCard`] hold it now.
pub(super) fn card(view: &WeakEntity<AgentView>, this: &AgentView, entry: EntryId, message: &SharedString, cx: &App) -> gpui::AnyElement {
    let model = this.agent.read(cx).model();
    let (Some(form), Some(draft), Some(card)) =
        (model.question_form(entry), model.question_draft(entry), this.questions.iter().find(|card| card.entry == entry))
    else {
        return div().into_any_element();
    };
    let problems = model.question_problems(entry);
    let code_font = Settings::get(cx).font().family;
    let name = |part: QuestionPart| hit_name(AgentStop::Question(entry.0, part));
    let fields = form.fields.iter().zip(&card.fields).map(|(field, controls)| {
        let key = field.key.clone();
        let error_text = error_text(field, &problems);
        let error = error_text.clone().map(FieldError::new);
        let invalid = error.is_some();
        let description = field.description.clone().map(FieldDescription::new);
        match &controls.control {
            Control::Text(input) => Field::new()
                .child(label(field))
                .children(description)
                .child(Input::new(input).invalid(invalid).hit_target(name(QuestionPart::Field(key))))
                .children(error)
                .into_any_element(),
            Control::Boolean(handle) => {
                let checked = matches!(draft.fields.get(&key), Some(FieldDraft::Boolean(true)));
                let (view, edited) = (view.clone(), key.clone());
                let checkbox = Checkbox::new(field_id("agent-question-check", entry, &key), field.label().to_string(), checked)
                    .description(field.description.clone())
                    .required(field.required)
                    .error(error_text)
                    .focus(handle)
                    .on_click(move |value, _, cx| {
                        let value = *value;
                        view.update(cx, |view, cx| view.edit_question(entry, &edited, FieldEdit::Checked(value), cx)).ok();
                    });
                Field::new()
                    .orientation(FieldOrientation::Horizontal)
                    .child(checkbox.hit_target(name(QuestionPart::Field(key))))
                    .child(Field::new().child(label(field)).children(description).children(error))
                    .into_any_element()
            }
            Control::Single { group, other } => {
                let FieldKind::Single { choices, other: answer, .. } = &field.kind else { return div().into_any_element() };
                let items = choices
                    .iter()
                    .map(|choice| RadioItem {
                        key: choice.value.clone().into(),
                        label: choice.title.clone().into(),
                        description: choice.description.clone().map(Into::into),
                        disabled: false,
                    })
                    .collect();
                let chosen = match draft.fields.get(&key) {
                    Some(FieldDraft::Single(Some(SingleChoice::Option { value, .. }))) => Some(SharedString::from(value.clone())),
                    Some(FieldDraft::Single(Some(SingleChoice::Other(_)))) => Some(OTHER_ROW.into()),
                    Some(FieldDraft::Single(None) | FieldDraft::Text(_) | FieldDraft::Number(_) | FieldDraft::Boolean(_) | FieldDraft::Multi { .. })
                    | None => None,
                };
                let (chooser, focuser, named) = (view.clone(), view.clone(), key.clone());
                let (choose_key, focus_key) = (key.clone(), key.clone());
                let mut radio = RadioGroup::new(field_id("agent-question-group", entry, &key), field.label().to_string(), group, items)
                    .chosen(chosen)
                    .required(field.required)
                    .error(error_text)
                    .hit_targets(move |row| {
                        let part = match row.as_ref() {
                            OTHER_ROW => QuestionPart::OtherRow(named.clone()),
                            OTHER_INPUT => QuestionPart::Other(named.clone()),
                            value => QuestionPart::Option(named.clone(), value.to_string()),
                        };
                        hit_name(AgentStop::Question(entry.0, part))
                    })
                    .on_choose(move |row, _, cx| {
                        let edit = if row.as_ref() == OTHER_ROW { FieldEdit::PickedOther } else { FieldEdit::Picked(row.to_string()) };
                        chooser.update(cx, |view, cx| view.edit_question(entry, &choose_key, edit, cx)).ok();
                    })
                    .on_focus_row(move |row, _, cx| {
                        let focused = (row.as_ref() != OTHER_ROW).then(|| (focus_key.clone(), row.to_string()));
                        focuser.update(cx, |view, cx| view.focus_option(entry, focused, cx)).ok();
                    });
                if let (Some((typed, _)), Some(answer)) = (other, answer) {
                    radio = radio.other(RadioOther {
                        key: OTHER_ROW.into(),
                        label: answer.title.clone().into(),
                        input: typed.clone(),
                        input_key: OTHER_INPUT.into(),
                    });
                }
                let list = radio;
                let preview = previews(field).then(|| {
                    model.question_preview_blocks(entry, &key).map(|blocks| {
                        let id = gpui::ElementId::Name(format!("agent-question-preview-{}-{key}", entry.0).into());
                        response(view.clone(), id, blocks.iter().cloned(), code_font.clone())
                    })
                });
                let choices = match preview {
                    Some(preview) => ChoicePreview::new(field_id("agent-question-preview", entry, &key), list)
                        .preview(preview)
                        .placement(preview_placement(this.placement))
                        .into_any_element(),
                    None => list.into_any_element(),
                };
                // The note box once a real option is picked (G28, widened).
                let note = other.as_ref().filter(|_| draft.chosen(&key).is_some()).map(|(_, note)| {
                    Field::new()
                        .child(FieldLabel::new(ADD_A_NOTE))
                        .child(Input::new(note).hit_target(name(QuestionPart::Note(key.clone()))))
                });
                FieldSet::new(field_id("agent-question-set", entry, &key))
                    .name(field.label().to_string())
                    .choices(true)
                    .child(FieldLegend::new(field.label().to_string()).variant(FieldLegendVariant::Label))
                    .children(description)
                    .child(choices)
                    .children(note)
                    .children(error)
                    .into_any_element()
            }
            Control::Multi { boxes, other } => {
                let FieldKind::Multi { choices, other: answer, .. } = &field.kind else { return div().into_any_element() };
                let (checked, typed_on) = match draft.fields.get(&key) {
                    Some(FieldDraft::Multi { checked, other }) => (checked.clone(), other.is_some()),
                    Some(FieldDraft::Text(_) | FieldDraft::Number(_) | FieldDraft::Boolean(_) | FieldDraft::Single(_)) | None => {
                        (Default::default(), false)
                    }
                };
                let rows = choices.iter().zip(boxes).map(|(choice, (value, handle))| {
                    let (view, edited, value) = (view.clone(), key.clone(), value.clone());
                    let id = gpui::ElementId::Name(format!("agent-question-box-{}-{key}-{value}", entry.0).into());
                    let part = QuestionPart::Option(key.clone(), value.clone());
                    let checkbox = Checkbox::new(id, choice.title.clone(), checked.contains(&value))
                        .description(choice.description.clone())
                        .focus(handle)
                        .on_click(move |_, _, cx| {
                            let edit = FieldEdit::Toggled(value.clone());
                            view.update(cx, |view, cx| view.edit_question(entry, &edited, edit, cx)).ok();
                        });
                    Field::new()
                        .orientation(FieldOrientation::Horizontal)
                        .child(checkbox.hit_target(name(part)))
                        .child(
                            Field::new()
                                .child(FieldLabel::new(choice.title.clone()))
                                .children(choice.description.clone().map(FieldDescription::new)),
                        )
                        .into_any_element()
                });
                let other_row = match (other, answer) {
                    (Some((handle, typed)), Some(answer)) => {
                        let (view, edited) = (view.clone(), key.clone());
                        let id = gpui::ElementId::Name(format!("agent-question-other-{}-{key}", entry.0).into());
                        let checkbox = Checkbox::new(id, answer.title.clone(), typed_on).focus(handle).on_click(move |_, _, cx| {
                            view.update(cx, |view, cx| view.edit_question(entry, &edited, FieldEdit::OtherToggled, cx)).ok();
                        });
                        Some(
                            CheckboxOther::new(checkbox, answer.title.clone(), typed)
                                .hit_targets(name(QuestionPart::OtherRow(key.clone())), name(QuestionPart::Other(key.clone())))
                                .into_any_element(),
                        )
                    }
                    (Some(_) | None, Some(_) | None) => None,
                };
                let group = FieldGroup::new().checkbox_group().children(rows).children(other_row);
                let preview = previews(field).then(|| {
                    model.question_preview_blocks(entry, &key).map(|blocks| {
                        let id = gpui::ElementId::Name(format!("agent-question-preview-{}-{key}", entry.0).into());
                        response(view.clone(), id, blocks.iter().cloned(), code_font.clone())
                    })
                });
                let choices = match preview {
                    Some(preview) => ChoicePreview::new(field_id("agent-question-preview", entry, &key), group)
                        .preview(preview)
                        .placement(preview_placement(this.placement))
                        .into_any_element(),
                    None => group.into_any_element(),
                };
                FieldSet::new(field_id("agent-question-set", entry, &key))
                    .name(field.label().to_string())
                    .required(field.required)
                    .error(error_text)
                    .choices(true)
                    .child(FieldLegend::new(field.label().to_string()).variant(FieldLegendVariant::Label))
                    .children(description)
                    .child(choices)
                    .children(error)
                    .into_any_element()
            }
        }
    });
    let (skipper, submitter) = (view.clone(), view.clone());
    let skip = Button::new(("agent-question-skip", entry.0 as usize), SKIP)
        .variant(ButtonVariant::Outline)
        .focus(&card.skip)
        .on_click(move |_, _, cx| {
            skipper.update(cx, |view, cx| view.reply(entry, false, cx)).ok();
        });
    let submit = Button::new(("agent-question-submit", entry.0 as usize), SUBMIT)
        .disabled(!model.question_submits(entry))
        .focus(&card.submit)
        .on_click(move |_, _, cx| {
            submitter.update(cx, |view, cx| view.reply(entry, true, cx)).ok();
        });
    // A refused reply's reason, beside the buttons (decision 11).
    let refused = model.question_refusal(entry).map(|why| FieldError::new(why.to_string()));
    let buttons = Field::new()
        .orientation(FieldOrientation::Horizontal)
        .child(skip.hit_target(name(QuestionPart::Cancel)))
        .child(submit.hit_target(name(QuestionPart::Submit)))
        .children(refused);
    let set = FieldSet::new(("agent-question", entry.0 as usize))
        .name(message.clone())
        .child(FieldLegend::new(message.clone()))
        .children(form.description.clone().map(FieldDescription::new))
        .child(FieldGroup::new().children(fields).child(buttons));
    let (escaper, enterer) = (view.clone(), view.clone());
    div()
        .debug_selector(move || format!("agent-question {}", entry.0))
        // Escape inside the card skips the question rather than stopping
        // the turn, except while an input method composes, which keeps it.
        .on_action(move |_: &AgentCancel, _, cx| {
            cx.stop_propagation();
            escaper.update(cx, |view, cx| view.escape_question(entry, cx)).ok();
        })
        // Enter in one of its text inputs submits when it can.
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let keystroke = &event.keystroke;
            if keystroke.key != "enter" || keystroke.modifiers.modified() {
                return;
            }
            let pressed = enterer.update(cx, |view, cx| view.enter_question(entry, window, cx)).unwrap_or(false);
            if pressed {
                cx.stop_propagation();
            }
        })
        .child(Card::new(("agent-question-card", entry.0 as usize)).child(CardContent::new().child(set)))
        .into_any_element()
}

/// Whether a select's options carry previews.
fn previews(field: &FormField) -> bool {
    match &field.kind {
        FieldKind::Single { choices, .. } | FieldKind::Multi { choices, .. } => choices.iter().any(|choice| choice.preview.is_some()),
        FieldKind::Text { .. } | FieldKind::Number { .. } | FieldKind::Integer { .. } | FieldKind::Boolean { .. } => false,
    }
}

/// An answered question's row (decision 10): an `Item` with
/// `message-circle`, the message as its title and the summary wrapping
/// under it.
pub(super) fn summary_row(entry: EntryId, message: &SharedString, summary: &SharedString) -> gpui::AnyElement {
    Item::new()
        .media(Icon::MessageCircle, None)
        .title(message.clone())
        .description(summary.clone())
        .debug_selector("agent-question-summary")
        .into_any_element()
        .hit_target(hit_name(crate::pointer_hook::AgentHit::Entry(entry.0)))
        .into_any_element()
}

impl AgentView {
    /// The waiting questions' cards follow the model's waiting questions:
    /// a card is kept by entry while its question waits, made when one
    /// starts waiting, and dropped with its handles when it is answered.
    pub(super) fn sync_questions(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let waiting = self.agent.read(cx).model().waiting_questions();
        if waiting.iter().eq(self.questions.iter().map(|card| &card.entry)) {
            return;
        }
        let mut kept = std::mem::take(&mut self.questions);
        for entry in waiting {
            if let Some(at) = kept.iter().position(|card| card.entry == entry) {
                self.questions.push(kept.swap_remove(at));
                continue;
            }
            let model = self.agent.read(cx).model();
            let (Some(form), Some(draft)) = (model.question_form(entry).cloned(), model.question_draft(entry).cloned()) else {
                continue;
            };
            let card = QuestionCard::new(entry, &form, &draft, window, cx);
            self.questions.push(card);
            self.read_question_errors(entry, cx);
        }
    }

    /// Question `entry`'s text inputs read their fields' shown errors in
    /// their descriptions (decision 10); the other controls take theirs as
    /// the card draws them.
    fn read_question_errors(&mut self, entry: EntryId, cx: &mut gpui::Context<Self>) {
        let model = self.agent.read(cx).model();
        let (Some(form), Some(card)) = (model.question_form(entry), self.questions.iter().find(|card| card.entry == entry)) else {
            return;
        };
        let problems = model.question_problems(entry);
        let errors: Vec<(Entity<TextInput>, Option<SharedString>)> = form
            .fields
            .iter()
            .zip(&card.fields)
            .filter_map(|(field, controls)| match &controls.control {
                Control::Text(input) => Some((input.clone(), error_text(field, &problems))),
                Control::Boolean(_) | Control::Single { .. } | Control::Multi { .. } => None,
            })
            .collect();
        for (input, error) in errors {
            input.update(cx, |input, cx| input.set_error(error, cx));
        }
    }

    /// The waiting questions' stops in the conversation's order, each with
    /// its name.
    pub(super) fn question_stops(&self, cx: &App) -> Vec<(AgentStop, FocusHandle)> {
        let model = self.agent.read(cx).model();
        self.questions
            .iter()
            .flat_map(|card| card.stops(model, cx).into_iter().map(|(part, handle)| (AgentStop::Question(card.entry.0, part), handle)))
            .collect()
    }

    /// The waiting question one of whose stops `handle` is, if any.
    pub(super) fn question_of(&self, handle: &FocusHandle, cx: &App) -> Option<EntryId> {
        let model = self.agent.read(cx).model();
        self.questions
            .iter()
            .find(|card| card.stops(model, cx).iter().any(|(_, own)| own == handle) || card_holds(card, handle, cx))
            .map(|card| card.entry)
    }

    /// Measures question `entry`'s card again, after a change of what it
    /// shows (a value, a problem, the note box, the preview), its text
    /// inputs reading their errors first.
    pub(super) fn remeasure_question(&mut self, entry: EntryId, cx: &mut gpui::Context<Self>) {
        self.read_question_errors(entry, cx);
        if let Some(ix) = self.agent.read(cx).model().question_block(entry) {
            self.scroller.update(cx, |scroller, cx| scroller.splice(ix..ix + 1, 1, cx));
        }
    }

    /// Measures every waiting question's card again (the previews' place
    /// changed).
    pub(super) fn remeasure_questions(&mut self, cx: &mut gpui::Context<Self>) {
        for entry in self.questions.iter().map(|card| card.entry).collect::<Vec<_>>() {
            self.remeasure_question(entry, cx);
        }
    }

    /// The card edited field `key` of question `entry`.
    pub(super) fn edit_question(&mut self, entry: EntryId, key: &str, edit: FieldEdit, cx: &mut gpui::Context<Self>) {
        if self.agent.update(cx, |agent, cx| agent.edit_question(entry, key, edit, cx)) {
            self.remeasure_question(entry, cx);
        }
    }

    /// Focus left field `key` of question `entry`.
    pub(super) fn leave_field(&mut self, entry: EntryId, key: &str, cx: &mut gpui::Context<Self>) {
        if self.agent.update(cx, |agent, cx| agent.leave_field(entry, key, cx)) {
            self.remeasure_question(entry, cx);
        }
    }

    /// The card's focus moved onto an option, or off them.
    pub(super) fn focus_option(&mut self, entry: EntryId, focused: Option<(String, String)>, cx: &mut gpui::Context<Self>) {
        if self.agent.update(cx, |agent, cx| agent.focus_option(entry, focused, cx)) {
            self.remeasure_question(entry, cx);
        }
    }

    /// A press on question `entry`'s `Submit` (`submit`) or `Skip`.
    pub(super) fn reply(&mut self, entry: EntryId, submit: bool, cx: &mut gpui::Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.reply(entry, submit, cx));
        // A refused submit shows every problem.
        self.remeasure_question(entry, cx);
    }

    /// Escape inside question `entry`'s card: `Skip`, unless an input
    /// method composes in one of its inputs.
    fn escape_question(&mut self, entry: EntryId, cx: &mut gpui::Context<Self>) {
        let composing = self.questions.iter().find(|card| card.entry == entry).is_some_and(|card| card.composing(cx));
        if !composing {
            self.reply(entry, false, cx);
        }
    }

    /// Enter inside question `entry`'s card: `Submit`, when focus is in one
    /// of its text inputs, nothing composes, and it can be sent. Whether
    /// it was pressed.
    fn enter_question(&mut self, entry: EntryId, window: &Window, cx: &mut gpui::Context<Self>) -> bool {
        let Some(card) = self.questions.iter().find(|card| card.entry == entry) else { return false };
        if !card.input_focused(window, cx) || card.composing(cx) || !self.agent.read(cx).model().question_submits(entry) {
            return false;
        }
        self.reply(entry, true, cx);
        true
    }

    /// The previews' place for the conversation's new `width`: when it
    /// changed, the cards are measured again.
    pub(super) fn follow_placement(&mut self, width: gpui::Pixels, cx: &mut gpui::Context<Self>) {
        let placement = model::placement(f32::from(width));
        if placement != self.placement {
            self.placement = placement;
            self.remeasure_questions(cx);
            cx.notify();
        }
    }
}

#[cfg(test)]
impl AgentView {
    /// Question `entry`'s stop named `part`, while it is one.
    pub fn question_handle(&self, entry: EntryId, part: &QuestionPart, cx: &App) -> Option<FocusHandle> {
        self.question_stops(cx)
            .into_iter()
            .find(|(stop, _)| *stop == AgentStop::Question(entry.0, part.clone()))
            .map(|(_, handle)| handle)
    }

    /// Question `entry`'s inputs for field `key`: a text field's input, or
    /// a select's `Other` input and its note box (`None` for the note of a
    /// multi-select).
    pub fn question_inputs(&self, entry: EntryId, key: &str) -> (Option<Entity<TextInput>>, Option<Entity<TextInput>>) {
        let Some(field) = self.questions.iter().find(|card| card.entry == entry).and_then(|card| card.fields.iter().find(|field| field.key == key))
        else {
            return (None, None);
        };
        match &field.control {
            Control::Text(input) => (Some(input.clone()), None),
            Control::Boolean(_) => (None, None),
            Control::Single { other, .. } => other.clone().map_or((None, None), |(typed, note)| (Some(typed), Some(note))),
            Control::Multi { other, .. } => (other.as_ref().map(|(_, typed)| typed.clone()), None),
        }
    }
}

/// Whether `handle` is one of `card`'s controls, a stop now or not (the
/// note box before a pick, `Submit` while disabled).
fn card_holds(card: &QuestionCard, handle: &FocusHandle, cx: &App) -> bool {
    if card.skip == *handle || card.submit == *handle {
        return true;
    }
    card.fields.iter().any(|field| match &field.control {
        Control::Text(input) => input.focus_handle(cx) == *handle,
        Control::Boolean(own) => own == handle,
        Control::Single { group, other } => {
            group == handle
                || other.as_ref().is_some_and(|(typed, note)| typed.focus_handle(cx) == *handle || note.focus_handle(cx) == *handle)
        }
        Control::Multi { boxes, other } => {
            boxes.iter().any(|(_, own)| own == handle)
                || other.as_ref().is_some_and(|(own, typed)| own == handle || typed.focus_handle(cx) == *handle)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G29: a date's and a date and time's format as the placeholder, none
    /// for any other text.
    #[test]
    fn a_dates_format_is_its_placeholder() {
        assert_eq!(text_placeholder(Some(TextFormat::Date)), Some("YYYY-MM-DD"));
        assert_eq!(text_placeholder(Some(TextFormat::DateTime)), Some("YYYY-MM-DDThh:mm:ssZ"));
        assert_eq!(text_placeholder(Some(TextFormat::Email)), None);
        assert_eq!(text_placeholder(Some(TextFormat::Uri)), None);
        assert_eq!(text_placeholder(None), None);
    }

    #[test]
    fn the_previews_place_follows_the_models() {
        assert_eq!(preview_placement(Placement::Beside), PreviewPlacement::Beside);
        assert_eq!(preview_placement(Placement::Below), PreviewPlacement::Below);
    }
}
