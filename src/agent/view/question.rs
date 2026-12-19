//! A waiting question's card in an agent zone, and an answered one's row
//! (OpenSpec changes `agents-form-elicitation`, decision 10, and
//! `agents-question-steps`, decisions 7 to 9 and 14).
//!
//! The card is a `Card` holding a `FieldSet` named and titled by the
//! agent's message. Every card is one stepped card: a form of two or more
//! fields shows a tab list of its steps (a `TabTrigger` per field, then
//! `Review`) with the counter beside it, one step's panel under it, and a
//! `CardFooter` with `Cancel` at its start and `Back` and `Next` (or
//! `Submit`) at its end; a form of one field is the single-step case, with
//! no tabs, no counter, no `Back` and no `Next`. What shows is the model's
//! ([`crate::agent::model`]: `step_tabs`, `card_buttons`, `shown_fields`,
//! `review_rows`); nothing here asks how many fields there are.
//!
//! A step's field is a text, number or integer `Input` (masked for a secret
//! field; a `date` or `date-time` one with its format as the placeholder,
//! gap G29), a boolean a `Checkbox`, a single-select a `RadioGroup` (its
//! `Other` row and, once a real option is picked, an `Add a note` field
//! under it, G28), a multi-select a checkbox group (its `Other` row, G28),
//! and a select whose options carry previews sits in a `ChoicePreview`
//! (G27). `Review` is a list of `Item` buttons, one per field. Answered, the
//! question is an `Item`: `message-circle`, the message, the summary.
//!
//! The view keeps each waiting question's controls ([`QuestionCard`]): the
//! inputs, which hold what is typed, and the handles of every field's stops
//! whichever step shows, so a hidden step's text and composition survive a
//! step change. The draft, the step, its problems, the preview shown and
//! what a press sends are the model's ([`crate::agent::model::ChatModel`]):
//! every edit and every move asks the agent, which asks the model
//! (`fcis R1`). Nothing here reads or writes outside the zone
//! (`process R14`).

use gpui::{
    App, AppContext as _, Entity, FocusHandle, Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent, Keystroke,
    ParentElement as _, SharedString, Subscription, WeakEntity, Window, div,
};

use brindle_ui::a11y::{Role, Semantic as _, Semantics};
use brindle_ui::{
    Button, ButtonVariant, Card, CardContent, CardFooter, Checkbox, CheckboxOther, ChoicePreview, Field, FieldDescription,
    FieldError, FieldGroup, FieldLabel, FieldLegend, FieldLegendVariant, FieldOrientation, FieldSet, HitTargetExt as _, Icon, Input,
    Item, ItemButton, ItemGroup, Modality, PreviewPlacement, RadioGroup, RadioItem, RadioOther, TabActivate, TabList, TabPart,
    TabTrigger, TextInput, TextInputEvent,
};

use super::{AgentView, hit_name, response};
use crate::actions::{AgentCancel, QuestionNextStep, QuestionPrevStep};
use crate::agent::model::{
    self, Back, CardAction, CardButtons, FieldDraft, FieldEdit, FirstStop, Forward, HeldFocus, KeyPlace, Next, Placement, QuestionCommand,
    QuestionStep, SingleChoice, StepDirection, StepMark, StepTab,
};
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
pub const CANCEL: &str = "Cancel";
pub const BACK: &str = "Back";
pub const NEXT: &str = "Next";
pub const SUBMIT: &str = "Submit";

/// The step tabs' name, as a screen reader says the list (decision 9).
pub const STEPS: &str = "Questions";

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

/// What a step tab says to assistive technology beside its name
/// (decision 9): `answered` or `needs an answer`, nothing for a field not
/// yet answered.
pub fn mark_description(mark: StepMark) -> Option<&'static str> {
    match mark {
        StepMark::Answered => Some("answered"),
        StepMark::Invalid => Some("needs an answer"),
        StepMark::Unanswered => None,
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

impl CardField {
    /// The handle focus goes to on entering the field: a select's chosen
    /// option, else its first (`value`), else its control.
    fn entry_handle(&self, value: Option<&str>, cx: &App) -> Option<FocusHandle> {
        match &self.control {
            Control::Text(input) => Some(input.focus_handle(cx)),
            Control::Boolean(handle) => Some(handle.clone()),
            Control::Single { group, .. } => Some(group.clone()),
            Control::Multi { boxes, other } => value
                .and_then(|value| boxes.iter().find(|(own, _)| own == value))
                .or_else(|| boxes.first())
                .map(|(_, handle)| handle.clone())
                .or_else(|| other.as_ref().map(|(handle, _)| handle.clone())),
        }
    }
}

/// A waiting question's controls, kept while it waits.
pub(super) struct QuestionCard {
    pub entry: EntryId,
    pub fields: Vec<CardField>,
    /// The step tab list's one stop.
    pub tabs: FocusHandle,
    /// Each field's row on `Review`, by the field's key.
    pub rows: Vec<(String, FocusHandle)>,
    pub back: FocusHandle,
    pub next: FocusHandle,
    pub submit: FocusHandle,
    pub cancel: FocusHandle,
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
        let rows = form.fields.iter().map(|field| (field.key.clone(), cx.focus_handle())).collect();
        Self {
            entry,
            fields,
            tabs: cx.focus_handle(),
            rows,
            back: cx.focus_handle(),
            next: cx.focus_handle(),
            submit: cx.focus_handle(),
            cancel: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// The card's stops in order, each with its name (decision 7): the
    /// step tabs (one stop, on the active tab) while shown; the step's
    /// controls (a select's group, its `Other` input, the note box once a
    /// real option is picked; a multi-select's checkboxes, its `Other`
    /// checkbox and input), or on `Review` each row; `Back` while enabled;
    /// `Next` or `Submit`; then `Cancel`, which is drawn first and reached
    /// last.
    pub fn stops(&self, model: &model::ChatModel, cx: &App) -> Vec<(QuestionPart, FocusHandle)> {
        let (Some(form), Some(draft), Some(buttons)) =
            (model.question_form(self.entry), model.question_draft(self.entry), model.question_buttons(self.entry))
        else {
            return Vec::new();
        };
        let mut stops = Vec::new();
        if let Some(tabs) = model.question_step_tabs(self.entry) {
            let part = match tabs.tabs.get(tabs.active) {
                Some(StepTab::Field { key, .. }) => QuestionPart::Tab(key.clone()),
                Some(StepTab::Review) | None => QuestionPart::ReviewTab,
            };
            stops.push((part, self.tabs.clone()));
        }
        match draft.step() {
            QuestionStep::Review => {
                stops.extend(self.rows.iter().map(|(key, handle)| (QuestionPart::Row(key.clone()), handle.clone())));
            }
            QuestionStep::Field(_) => {
                let shown = model::shown_fields(form, draft);
                for field in self.fields.iter().filter(|own| shown.iter().any(|field| field.key == own.key)) {
                    self.field_stops(field, model, &mut stops, cx);
                }
            }
        }
        match buttons {
            CardButtons::Field { back, forward } => {
                if back == Back::Enabled {
                    stops.push((QuestionPart::Back, self.back.clone()));
                }
                match forward {
                    Forward::Next => stops.push((QuestionPart::Next, self.next.clone())),
                    Forward::Submit => stops.push((QuestionPart::Submit, self.submit.clone())),
                }
            }
            CardButtons::Review => {
                stops.push((QuestionPart::Back, self.back.clone()));
                stops.push((QuestionPart::Submit, self.submit.clone()));
            }
        }
        stops.push((QuestionPart::Cancel, self.cancel.clone()));
        stops
    }

    /// One field's stops.
    fn field_stops(&self, field: &CardField, model: &model::ChatModel, stops: &mut Vec<(QuestionPart, FocusHandle)>, cx: &App) {
        let draft = model.question_draft(self.entry);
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

    /// The handle for the model's first stop of the step shown
    /// (decision 7).
    fn first_handle(&self, first: &FirstStop, model: &model::ChatModel, cx: &App) -> Option<FocusHandle> {
        let field = |key: &str, value: Option<&str>| self.fields.iter().find(|own| own.key == key)?.entry_handle(value, cx);
        match first {
            FirstStop::Field(key) => field(key, None),
            FirstStop::Option(key, value) => field(key, Some(value)),
            FirstStop::Row(key) => self.row(key),
            FirstStop::Forward => match model.question_buttons(self.entry)? {
                CardButtons::Field { forward: Forward::Next, .. } => Some(self.next.clone()),
                CardButtons::Field { forward: Forward::Submit, .. } | CardButtons::Review => Some(self.submit.clone()),
            },
        }
    }

    /// Field `key`'s row on `Review`.
    fn row(&self, key: &str) -> Option<FocusHandle> {
        self.rows.iter().find(|(own, _)| own == key).map(|(_, handle)| handle.clone())
    }

    /// Where a key was pressed in the card, by the control with focus
    /// (decision 4), none when focus is on none of them.
    fn place(&self, window: &Window, cx: &App) -> Option<KeyPlace> {
        if self.tabs.is_focused(window) {
            return Some(KeyPlace::StepTabs);
        }
        if self.input_focused(window, cx) {
            return Some(KeyPlace::TextInput);
        }
        if [&self.back, &self.next, &self.submit, &self.cancel].iter().any(|handle| handle.is_focused(window)) {
            return Some(KeyPlace::Button);
        }
        if self.rows.iter().any(|(_, handle)| handle.is_focused(window)) {
            return Some(KeyPlace::ReviewRow);
        }
        let choice = self.fields.iter().any(|field| match &field.control {
            Control::Text(_) => false,
            Control::Boolean(handle) => handle.is_focused(window),
            Control::Single { group, .. } => group.is_focused(window),
            Control::Multi { boxes, other } => {
                boxes.iter().any(|(_, handle)| handle.is_focused(window)) || other.as_ref().is_some_and(|(handle, _)| handle.is_focused(window))
            }
        });
        choice.then_some(KeyPlace::Choices)
    }

    /// Whether focus is on one of the shown step's controls (not a button,
    /// a tab or a row).
    fn controls_focused(&self, window: &Window, cx: &App) -> bool {
        self.place(window, cx).is_some_and(|place| match place {
            KeyPlace::TextInput | KeyPlace::Choices => true,
            KeyPlace::StepTabs | KeyPlace::Button | KeyPlace::ReviewRow => false,
        })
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

/// What the card's fields are drawn from.
struct Drawn<'a> {
    view: &'a WeakEntity<AgentView>,
    this: &'a AgentView,
    entry: EntryId,
    model: &'a model::ChatModel,
    draft: &'a model::QuestionDraft,
    problems: &'a std::collections::BTreeMap<String, FieldProblem>,
    code_font: SharedString,
}

impl Drawn<'_> {
    /// The hit name of one of the card's parts.
    fn name(&self, part: QuestionPart) -> SharedString {
        hit_name(AgentStop::Question(self.entry.0, part))
    }

    /// One field as the step shows it.
    fn field(&self, field: &FormField, controls: &CardField) -> gpui::AnyElement {
        let (view, entry, model, draft) = (self.view, self.entry, self.model, self.draft);
        let name = |part: QuestionPart| self.name(part);
        let key = field.key.clone();
        let error_text = error_text(field, self.problems);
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
                let (chooser, focuser, digiter, named) = (view.clone(), view.clone(), view.clone(), key.clone());
                let (choose_key, focus_key, digit_key) = (key.clone(), key.clone(), key.clone());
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
                    })
                    // A digit that chose the `Other` row moves focus to its
                    // input, where its answer goes (decision 5).
                    .number_keys(move |row, window, cx| {
                        if row.as_ref() == OTHER_ROW {
                            let key = digit_key.clone();
                            digiter.update(cx, |view, cx| view.focus_other_input(entry, &key, window, cx)).ok();
                        }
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
                        response(view.clone(), id, blocks.iter().cloned(), self.code_font.clone())
                    })
                });
                let choices = match preview {
                    Some(preview) => ChoicePreview::new(field_id("agent-question-preview", entry, &key), list)
                        .preview(preview)
                        .placement(preview_placement(self.this.placement))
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
                // Down and up move between the checkboxes, and a digit
                // toggles the Nth, the `Other` row's last (decision 5).
                let mut handles: Vec<FocusHandle> = boxes.iter().map(|(_, handle)| handle.clone()).collect();
                handles.extend(other_row.is_some().then(|| other.as_ref().map(|(handle, _)| handle.clone())).flatten());
                let values: Vec<String> = boxes.iter().map(|(value, _)| value.clone()).collect();
                let toggler = view.clone();
                let toggled = key.clone();
                let group = FieldGroup::new()
                    .checkbox_group()
                    .checkbox_keys(handles, move |at, _, cx| {
                        let edit = match values.get(at) {
                            Some(value) => FieldEdit::Toggled(value.clone()),
                            None => FieldEdit::OtherToggled,
                        };
                        toggler.update(cx, |view, cx| view.edit_question(entry, &toggled, edit, cx)).ok();
                    })
                    .children(rows)
                    .children(other_row);
                let preview = previews(field).then(|| {
                    model.question_preview_blocks(entry, &key).map(|blocks| {
                        let id = gpui::ElementId::Name(format!("agent-question-preview-{}-{key}", entry.0).into());
                        response(view.clone(), id, blocks.iter().cloned(), self.code_font.clone())
                    })
                });
                let choices = match preview {
                    Some(preview) => ChoicePreview::new(field_id("agent-question-preview", entry, &key), group)
                        .preview(preview)
                        .placement(preview_placement(self.this.placement))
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
    }

    /// The step tabs, and the counter beside them (decisions 3, 8 and 9).
    fn step_tabs(&self, card: &QuestionCard, tabs: &model::StepTabs) -> gpui::AnyElement {
        let (view, entry) = (self.view.clone(), self.entry);
        let id = ("agent-question-tabs", entry.0 as usize);
        let names: Vec<SharedString> = tabs
            .tabs
            .iter()
            .map(|tab| {
                let part = match tab {
                    StepTab::Field { key, .. } => QuestionPart::Tab(key.clone()),
                    StepTab::Review => QuestionPart::ReviewTab,
                };
                self.name(part)
            })
            .collect();
        let triggers = tabs.tabs.iter().map(|tab| match tab {
            StepTab::Field { key, title, mark } => {
                let trigger = TabTrigger::new(field_id("agent-question-tab", entry, &format!("field:{key}")), title.clone())
                    .maybe_description(mark_description(*mark));
                match mark {
                    StepMark::Answered => trigger.leading_icon(Icon::Check),
                    StepMark::Invalid => trigger.leading_icon(Icon::CircleAlert),
                    StepMark::Unanswered => trigger,
                }
            }
            StepTab::Review => TabTrigger::new(field_id("agent-question-tab", entry, "review"), REVIEW_TITLE),
        });
        let list = TabList::new(id)
            .name(STEPS)
            .focus(&card.tabs)
            .active(tabs.active)
            .children(triggers)
            .hit_targets(move |part| match part {
                TabPart::Face(ix) | TabPart::Close(ix) => names.get(ix).cloned().unwrap_or_default(),
            })
            .on_activate(move |activate: &TabActivate, window, cx| {
                view.update(cx, |view, cx| view.activate_step(entry, activate.index, activate.by, window, cx)).ok();
            });
        Field::new()
            .orientation(FieldOrientation::Horizontal)
            .child(list)
            .child(FieldDescription::new(tabs.counter.words()))
            .into_any_element()
    }

    /// `Review`: each field's answer as one button that shows its step,
    /// a problem under it (decision 8).
    fn review(&self, card: &QuestionCard) -> gpui::AnyElement {
        let (entry, rows) = (self.entry, self.model.question_review(self.entry));
        let items = rows.into_iter().filter_map(|row| {
            let handle = card.row(&row.key)?;
            let words = row.answer.words();
            let (view, key) = (self.view.clone(), row.key.clone());
            let button = ItemButton::new(field_id("agent-question-row", entry, &row.key), format!("{}: {words}", row.title), &handle, move |_, window, cx| {
                let to = QuestionStep::Field(key.clone());
                view.update(cx, |view, cx| view.jump_to(entry, to, window, cx)).ok();
            });
            let item = Item::new().button(button).title(row.title.clone());
            let (item, problem) = match &row.answer {
                model::ReviewAnswer::Problem(_) => (item, Some(FieldError::new(words))),
                model::ReviewAnswer::Value(_) | model::ReviewAnswer::NoAnswer => (item.description(words), None),
            };
            Some(div().child(item.hit_target(self.name(QuestionPart::Row(row.key.clone())))).children(problem))
        });
        ItemGroup::new(("agent-question-review", entry.0 as usize)).list().children(items).into_any_element()
    }
}

/// `Review`'s tab and panel title.
const REVIEW_TITLE: &str = "Review";

/// The card of waiting question `entry` whose message is `message`, as the
/// model and the view's [`QuestionCard`] hold it now.
pub(super) fn card(view: &WeakEntity<AgentView>, this: &AgentView, entry: EntryId, message: &SharedString, cx: &App) -> gpui::AnyElement {
    let model = this.agent.read(cx).model();
    let (Some(form), Some(draft), Some(card), Some(buttons)) = (
        model.question_form(entry),
        model.question_draft(entry),
        this.questions.iter().find(|card| card.entry == entry),
        model.question_buttons(entry),
    ) else {
        return div().into_any_element();
    };
    let problems = model.question_problems(entry);
    let drawn = Drawn { view, this, entry, model, draft, problems: &problems, code_font: Settings::get(cx).font().family };
    let tabs = model.question_step_tabs(entry);
    let step: Vec<gpui::AnyElement> = match draft.step() {
        QuestionStep::Review => vec![drawn.review(card)],
        QuestionStep::Field(_) => model::shown_fields(form, draft)
            .into_iter()
            .filter_map(|field| card.fields.iter().find(|own| own.key == field.key).map(|controls| drawn.field(field, controls)))
            .collect(),
    };
    let step = FieldGroup::new().children(step);
    // Under a tab list the step is its tab panel, named by the tab and
    // read with the counter (decision 9).
    let panel = match &tabs {
        Some(tabs) => {
            let title = match tabs.tabs.get(tabs.active) {
                Some(StepTab::Field { title, .. }) => title.clone(),
                Some(StepTab::Review) | None => REVIEW_TITLE.to_string(),
            };
            let semantics = Semantics::new(Role::TabPanel).name(title).description(tabs.counter.words());
            div().id(("agent-question-panel", entry.0 as usize)).semantics(&semantics).child(step).into_any_element()
        }
        None => step.into_any_element(),
    };

    let cancel = {
        let canceller = view.clone();
        Button::new(("agent-question-cancel", entry.0 as usize), CANCEL)
            .variant(ButtonVariant::Ghost)
            .focus(&card.cancel)
            .on_click(move |_, window, cx| {
                canceller.update(cx, |view, cx| view.reply(entry, false, window, cx)).ok();
            })
            .hit_target(drawn.name(QuestionPart::Cancel))
    };
    let back = |disabled: bool| {
        let backer = view.clone();
        Button::new(("agent-question-back", entry.0 as usize), BACK)
            .variant(ButtonVariant::Outline)
            .disabled(disabled)
            .focus(&card.back)
            .on_click(move |_, window, cx| {
                backer.update(cx, |view, cx| view.step_back(entry, window, cx)).ok();
            })
            .hit_target(drawn.name(QuestionPart::Back))
    };
    let next = || {
        let nexter = view.clone();
        Button::new(("agent-question-next", entry.0 as usize), NEXT)
            .focus(&card.next)
            .on_click(move |_, window, cx| {
                nexter.update(cx, |view, cx| view.step_next(entry, window, cx)).ok();
            })
            .hit_target(drawn.name(QuestionPart::Next))
    };
    let submit = || {
        let submitter = view.clone();
        Button::new(("agent-question-submit", entry.0 as usize), SUBMIT)
            .focus(&card.submit)
            .on_click(move |_, window, cx| {
                submitter.update(cx, |view, cx| view.reply(entry, true, window, cx)).ok();
            })
            .hit_target(drawn.name(QuestionPart::Submit))
    };
    // A refused reply's reason, beside the buttons (decision 11).
    let refused = model.question_refusal(entry).map(|why| FieldError::new(why.to_string()));
    let footer = CardFooter::new().child(cancel).children(refused);
    let footer = match buttons {
        CardButtons::Field { back: Back::Absent, forward: Forward::Submit } => footer.end(submit()),
        CardButtons::Field { back: Back::Absent, forward: Forward::Next } => footer.end(next()),
        CardButtons::Field { back: Back::Disabled, forward: Forward::Submit } => footer.end(back(true)).end(submit()),
        CardButtons::Field { back: Back::Disabled, forward: Forward::Next } => footer.end(back(true)).end(next()),
        CardButtons::Field { back: Back::Enabled, forward: Forward::Submit } => footer.end(back(false)).end(submit()),
        CardButtons::Field { back: Back::Enabled, forward: Forward::Next } => footer.end(back(false)).end(next()),
        CardButtons::Review => footer.end(back(false)).end(submit()),
    };
    let set = FieldSet::new(("agent-question", entry.0 as usize))
        .name(message.clone())
        .child(FieldLegend::new(message.clone()))
        .children(form.description.clone().map(FieldDescription::new))
        .child(FieldGroup::new().children(tabs.as_ref().map(|tabs| drawn.step_tabs(card, tabs))).child(panel).child(footer));
    let (escaper, keyer, nexter, prever) = (view.clone(), view.clone(), view.clone(), view.clone());
    div()
        .debug_selector(move || format!("agent-question {}", entry.0))
        // The card's own keys (decision 4): ctrl-pagedown and ctrl-pageup
        // are the steps' while focus is in it.
        .key_context("AgentQuestion")
        .on_action(move |_: &QuestionNextStep, window, cx| {
            cx.stop_propagation();
            nexter.update(cx, |view, cx| view.card_action(entry, CardAction::NextStep, window, cx)).ok();
        })
        .on_action(move |_: &QuestionPrevStep, window, cx| {
            cx.stop_propagation();
            prever.update(cx, |view, cx| view.card_action(entry, CardAction::PreviousStep, window, cx)).ok();
        })
        // Escape inside the card leaves it for the prompt input rather than
        // stopping the turn, except while an input method composes, which
        // keeps it; nothing is sent or declined (decision 6).
        .on_action(move |_: &AgentCancel, window, cx| {
            cx.stop_propagation();
            escaper.update(cx, |view, cx| view.card_action(entry, CardAction::Escape, window, cx)).ok();
        })
        // Enter, by the place it was pressed in.
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let handled = keyer.update(cx, |view, cx| view.question_key_down(entry, &event.keystroke, window, cx)).unwrap_or(false);
            if handled {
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
    /// shows (a value, a problem, the note box, the preview, the step), its
    /// text inputs reading their errors first.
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

    /// Focuses `handle`, and brings it into view as Tab would.
    fn focus_question_control(&mut self, handle: &FocusHandle, window: &mut Window, cx: &mut gpui::Context<Self>) {
        window.focus(handle, cx);
        self.reveal_permission(handle, cx);
    }

    /// The card's step changed: the card is measured again and focus goes
    /// to the step's first control, or on `Review` its first row
    /// (decision 7).
    fn enter_step(&mut self, entry: EntryId, window: &mut Window, cx: &mut gpui::Context<Self>) {
        self.remeasure_question(entry, cx);
        let model = self.agent.read(cx).model();
        let handle = model
            .question_first_stop(entry)
            .zip(self.questions.iter().find(|card| card.entry == entry))
            .and_then(|(first, card)| card.first_handle(&first, model, cx));
        if let Some(handle) = handle {
            self.focus_question_control(&handle, window, cx);
        }
    }

    /// A move that held: its error now shows. Focus goes back to the
    /// step's first control unless it is already on one of them.
    fn keep_step(&mut self, entry: EntryId, window: &mut Window, cx: &mut gpui::Context<Self>) {
        self.remeasure_question(entry, cx);
        if !self.questions.iter().find(|card| card.entry == entry).is_some_and(|card| card.controls_focused(window, cx)) {
            self.enter_step(entry, window, cx);
        }
    }

    /// A press on question `entry`'s `Submit` (`submit`) or `Cancel`: sends
    /// the values or a decline; a submit that holds shows every problem and
    /// focuses the first field's row on `Review`, the field itself on a
    /// field's step (decision 2).
    pub(super) fn reply(&mut self, entry: EntryId, submit: bool, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let held = self.agent.update(cx, |agent, cx| agent.reply(entry, submit, cx));
        // A refused submit shows every problem.
        self.remeasure_question(entry, cx);
        let Some((first, focus)) = held else { return };
        match focus {
            HeldFocus::Row => {
                if let Some(handle) = self.questions.iter().find(|card| card.entry == entry).and_then(|card| card.row(&first)) {
                    self.focus_question_control(&handle, window, cx);
                }
            }
            HeldFocus::Field => self.keep_step(entry, window, cx),
        }
    }

    /// `Next`, and enter in a control: the step's field is checked, and the
    /// card moves on, holds, or (a one-field form) submits (decision 2).
    pub(super) fn step_next(&mut self, entry: EntryId, window: &mut Window, cx: &mut gpui::Context<Self>) {
        match self.agent.update(cx, |agent, cx| agent.question_next(entry, cx)) {
            Some(Next::Moved(_)) => self.enter_step(entry, window, cx),
            Some(Next::Held { .. }) => self.keep_step(entry, window, cx),
            Some(Next::Submit) => self.reply(entry, true, window, cx),
            None => {}
        }
    }

    /// `Back`: the previous step, with its value, focused.
    pub(super) fn step_back(&mut self, entry: EntryId, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.agent.update(cx, |agent, cx| agent.question_back(entry, cx)).is_some() {
            self.enter_step(entry, window, cx);
        }
    }

    /// The neighbouring step, wrapping, with no check, focused.
    fn step_by(&mut self, entry: EntryId, direction: StepDirection, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.agent.update(cx, |agent, cx| agent.question_neighbour(entry, direction, cx)).is_some() {
            self.enter_step(entry, window, cx);
        }
    }

    /// A review row's press: its field's step, with no check, focused.
    pub(super) fn jump_to(&mut self, entry: EntryId, to: QuestionStep, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.agent.update(cx, |agent, cx| agent.question_jump(entry, to, cx)).is_some() {
            self.enter_step(entry, window, cx);
        }
    }

    /// The step tab at `index` was activated: a press shows the step and
    /// focuses it, a key (the tab list's arrows, home and end) only shows
    /// it, focus staying on the tabs (decision 4).
    fn activate_step(&mut self, entry: EntryId, index: usize, by: Modality, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let Some(tabs) = self.agent.read(cx).model().question_step_tabs(entry) else { return };
        let to = match tabs.tabs.get(index) {
            Some(StepTab::Field { key, .. }) => QuestionStep::Field(key.clone()),
            Some(StepTab::Review) => QuestionStep::Review,
            None => return,
        };
        if self.agent.update(cx, |agent, cx| agent.question_jump(entry, to, cx)).is_none() {
            return;
        }
        match by {
            Modality::Pointer => self.enter_step(entry, window, cx),
            Modality::Keyboard => self.remeasure_question(entry, cx),
        }
    }

    /// A digit chose the `Other` row of single-select `key`: its input has
    /// focus, where the answer goes.
    fn focus_other_input(&mut self, entry: EntryId, key: &str, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let input = self
            .questions
            .iter()
            .find(|card| card.entry == entry)
            .and_then(|card| card.fields.iter().find(|field| field.key == key))
            .and_then(|field| match &field.control {
                Control::Single { other, .. } => other.as_ref().map(|(typed, _)| typed.focus_handle(cx)),
                Control::Text(_) | Control::Boolean(_) | Control::Multi { .. } => None,
            });
        if let Some(handle) = input {
            self.focus_question_control(&handle, window, cx);
        }
    }

    /// A bound action of question `entry`'s card (ctrl-pagedown, ctrl-pageup,
    /// escape): the model's command for it, run (decision 8). Escape leaves
    /// for the prompt input and the question keeps waiting, its values and
    /// step kept; while an input method composes none of them does anything
    /// but the composition's (decision 6).
    fn card_action(&mut self, entry: EntryId, action: CardAction, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let composing = self.questions.iter().find(|card| card.entry == entry).is_some_and(|card| card.composing(cx));
        if let Some(command) = model::card_action(action, composing) {
            self.run_question_command(entry, command, window, cx);
        }
    }

    /// Run the model's `command` for question `entry`'s card.
    fn run_question_command(&mut self, entry: EntryId, command: QuestionCommand, window: &mut Window, cx: &mut gpui::Context<Self>) {
        match command {
            QuestionCommand::Next => self.step_next(entry, window, cx),
            QuestionCommand::EnterStep => self.enter_step(entry, window, cx),
            QuestionCommand::Step(direction) => self.step_by(entry, direction, window, cx),
            QuestionCommand::Leave => {
                let home = self.home_focus(cx);
                window.focus(&home, cx);
            }
        }
    }

    /// A key down inside question `entry`'s card: the model's command for
    /// the place it was pressed in (decision 4). The bound actions (escape,
    /// ctrl-pagedown, ctrl-pageup) go through [`Self::card_action`] and
    /// don't come here. Whether the key was taken.
    fn question_key_down(&mut self, entry: EntryId, keystroke: &Keystroke, window: &mut Window, cx: &mut gpui::Context<Self>) -> bool {
        let Some(card) = self.questions.iter().find(|card| card.entry == entry) else { return false };
        let Some(place) = card.place(window, cx) else { return false };
        let Some(command @ (QuestionCommand::Next | QuestionCommand::EnterStep)) = model::question_key(place, keystroke, card.composing(cx))
        else {
            return false;
        };
        self.run_question_command(entry, command, window, cx);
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

/// Whether `handle` is one of `card`'s controls, a stop now or not (a
/// hidden step's field, the note box before a pick, a disabled `Back`).
fn card_holds(card: &QuestionCard, handle: &FocusHandle, cx: &App) -> bool {
    if [&card.tabs, &card.back, &card.next, &card.submit, &card.cancel].contains(&handle) || card.rows.iter().any(|(_, own)| own == handle) {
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

    /// Decision 9: a tab's mark is its description, an unanswered field's
    /// none.
    #[test]
    fn a_tabs_mark_is_its_description() {
        assert_eq!(mark_description(StepMark::Answered), Some("answered"));
        assert_eq!(mark_description(StepMark::Invalid), Some("needs an answer"));
        assert_eq!(mark_description(StepMark::Unanswered), None);
    }
}
