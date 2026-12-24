//! An agent's forms as questions (OpenSpec change `agents-form-elicitation`,
//! decisions 3 to 6): `elicitation/create` in form mode for a session is
//! shown whole as a question entry and held until a person answers it, or
//! declined whole with a notice; every other mode, request scope and
//! unreadable params are refused. A question waits in `Rpc`'s map beside
//! the permission requests, and every path that cancels one cancels the
//! other by its kind.

use std::collections::BTreeSet;
use std::fmt;

use brindle_remote_protocol::client::Reply;
use brindle_remote_protocol::serde_json::{self, Value};
use brindle_transcript::form::{self, PatternCheck, pattern_check};
use brindle_transcript::{
    Choice, Entry, EntryId, Event, Field, FieldKind, Form, NoticeLevel, NoticeWeight, OtherAnswer,
    QuestionOutcome, Thread, TurnState, clean,
};
#[cfg(test)]
use brindle_transcript::Transcript;

use crate::acp::air::{AirRecord, CustomAnswer};
use crate::acp::envelope::Id;
use crate::acp::forms::{Answer, AskedForm, AskedProperty, Elicitation, KnownProperty, Refusal, Request};
use crate::acp::limits::{
    FORM_LIMIT, MAX_CHOICE_VALUE, MAX_FORM_CHOICES, MAX_FORM_DESCRIPTION, MAX_FORM_FIELDS, MAX_FORM_KEY,
    MAX_FORM_MESSAGE, MAX_FORM_PATTERN, MAX_FORM_PREVIEW, MAX_FORM_TITLE,
};
use crate::acp::rpc::{self, Ask};

use super::lifecycle::Phase;
use super::text::{bound, cut_at};
use super::{Moment, Refused, Step};

/// What becomes of an asked form (decision 4): shown whole, its message
/// cleaned beside it, or declined whole saying why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Shown {
    Show { message: String, form: Form },
    Decline(Why),
}

/// Why a form is declined, naming the field (by its key, cleaned and cut
/// for the notice) when one is at fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Why {
    /// A property of a type Brindle doesn't show.
    UnknownKind { field: String, kind: String },
    /// A field's bounds contradict each other: a minimum past its
    /// maximum, or more items required than it offers.
    Contradiction { field: String },
    /// One select offers the same value twice.
    Repeated { field: String, value: String },
    Past(Bound),
}

/// The bound of decision 6 a form passes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Bound {
    Fields,
    /// A key that is empty, past [`MAX_FORM_KEY`] or holds a control
    /// character, which an answer couldn't send back.
    Key { field: String },
    Choices { field: String },
    /// A choice's value that is empty, past [`MAX_CHOICE_VALUE`] or holds a
    /// control character.
    ChoiceValue { field: String },
    /// The form's title (no field), or a field's or one of its choices'.
    Title { field: Option<String> },
    /// The form's description (no field), or a field's, one of its
    /// choices' or its default text.
    Description { field: Option<String> },
    Pattern { field: String },
    Preview { field: String },
    Message,
    /// The whole entry, measured encoded, past [`FORM_LIMIT`].
    Form,
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownKind { field, kind } => write!(f, "field `{field}` is of type `{kind}`"),
            Self::Contradiction { field } => write!(f, "field `{field}`'s bounds contradict each other"),
            Self::Repeated { field, value } => write!(f, "field `{field}` offers `{value}` twice"),
            Self::Past(bound) => bound.fmt(f),
        }
    }
}

impl fmt::Display for Bound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fields => write!(f, "it has more than {MAX_FORM_FIELDS} fields"),
            Self::Key { field } => write!(
                f,
                "field key `{field}` is empty, longer than {MAX_FORM_KEY} bytes or holds a control character"
            ),
            Self::Choices { field } => write!(f, "field `{field}` offers more than {MAX_FORM_CHOICES} choices"),
            Self::ChoiceValue { field } => write!(
                f,
                "a choice of field `{field}` has a value that is empty, longer than {MAX_CHOICE_VALUE} bytes or holds a control character"
            ),
            Self::Title { field: Some(field) } => {
                write!(f, "field `{field}` has a title longer than {MAX_FORM_TITLE} bytes")
            }
            Self::Title { field: None } => write!(f, "its title is longer than {MAX_FORM_TITLE} bytes"),
            Self::Description { field: Some(field) } => write!(
                f,
                "field `{field}` has a description or default longer than {MAX_FORM_DESCRIPTION} bytes"
            ),
            Self::Description { field: None } => {
                write!(f, "its description is longer than {MAX_FORM_DESCRIPTION} bytes")
            }
            Self::Pattern { field } => {
                write!(f, "field `{field}`'s pattern is longer than {MAX_FORM_PATTERN} bytes")
            }
            Self::Preview { field } => write!(
                f,
                "a choice of field `{field}` has a preview longer than {MAX_FORM_PREVIEW} bytes"
            ),
            Self::Message => write!(f, "its message is longer than {MAX_FORM_MESSAGE} bytes"),
            Self::Form => write!(f, "it is larger than {} KiB", FORM_LIMIT / 1024),
        }
    }
}

/// A key or value as a notice names it: cleaned and cut short.
fn named(text: &str) -> String {
    cut_at(clean(text), 64).0
}

/// Whether `text` can be sent back as it came: non-empty, within `limit`
/// bytes, and with no control character.
fn sendable(text: &str, limit: usize) -> bool {
    !text.is_empty() && text.len() <= limit && !text.chars().any(char::is_control)
}

/// Text from the agent within `limit` bytes, cleaned; `past` when longer.
fn within(text: Option<String>, limit: usize, past: impl FnOnce() -> Bound) -> Result<Option<String>, Why> {
    match text {
        Some(text) if text.len() > limit => Err(Why::Past(past())),
        Some(text) => Ok(Some(clean(&text))),
        None => Ok(None),
    }
}

/// `asked` shown whole, or declined whole (decision 4): declined for a
/// property of an unknown type, bounds that contradict each other, a
/// select repeating a value, or past a bound of decision 6. A
/// custom-answer field whose mark names a select of the form is folded
/// into that select's "Other" answer; one naming nothing stays an ordinary
/// field. An unmarked plain text field `<select's key>_other` that directly
/// follows a select with no custom answer (Antigravity's) is folded the
/// same way when all it says is `Other` and the question. A default that
/// isn't a valid value of its field is dropped, and a `required` name that
/// isn't a property is ignored. Every text is
/// cleaned; keys and choice values, which an answer sends back, are never
/// changed.
pub(super) fn shown(asked: AskedForm) -> Shown {
    match form_of(asked) {
        Ok((message, form)) => Shown::Show { message, form },
        Err(why) => Shown::Decline(why),
    }
}

fn form_of(asked: AskedForm) -> Result<(String, Form), Why> {
    let AskedForm {
        session_id: _,
        call,
        message,
        title,
        description,
        required,
        properties,
    } = asked;
    if properties.len() > MAX_FORM_FIELDS {
        return Err(Why::Past(Bound::Fields));
    }
    if message.len() > MAX_FORM_MESSAGE {
        return Err(Why::Past(Bound::Message));
    }
    let message = clean(&message);
    let title = within(title, MAX_FORM_TITLE, || Bound::Title { field: None })?;
    let description = within(description, MAX_FORM_DESCRIPTION, || Bound::Description { field: None })?;
    let required: BTreeSet<String> = required.into_iter().collect();
    let mut fields = Vec::with_capacity(properties.len());
    // Each custom-answer field, by its index, with the select it names.
    let mut marks = Vec::new();
    // Each field that carries a mark of any shape, read or not.
    let mut marked = BTreeSet::new();
    for (key, property) in properties {
        let name = named(&key);
        if !sendable(&key, MAX_FORM_KEY) {
            return Err(Why::Past(Bound::Key { field: name }));
        }
        let KnownProperty {
            title,
            description,
            kind,
            custom,
            secret,
        } = match property {
            AskedProperty::Known(known) => known,
            AskedProperty::Unknown { kind } => {
                return Err(Why::UnknownKind {
                    field: name,
                    kind: named(&kind),
                });
            }
        };
        let title = within(title, MAX_FORM_TITLE, || Bound::Title {
            field: Some(name.clone()),
        })?;
        let description = within(description, MAX_FORM_DESCRIPTION, || Bound::Description {
            field: Some(name.clone()),
        })?;
        let kind = kind_of(kind, &name)?;
        match custom {
            AirRecord::Read(CustomAnswer { question }) => {
                marked.insert(fields.len());
                marks.push((fields.len(), question));
            }
            AirRecord::Unread { .. } => {
                marked.insert(fields.len());
            }
            AirRecord::Absent => {}
        }
        fields.push(Field {
            required: required.contains(&key),
            key,
            title,
            description,
            secret,
            kind,
        });
    }
    let fields = folded(fields, marks, &marked);
    let mut form = Form {
        title,
        description,
        fields,
    };
    for field in &mut form.fields {
        counted_choices(field)?;
        drop_invalid_default(field);
    }
    let entry = Entry::Question {
        call: call.map(|call| bound(clean(&call))),
        message,
        form,
        outcome: None,
    };
    match serde_json::to_vec(&entry) {
        Ok(encoded) if encoded.len() <= FORM_LIMIT => {}
        Ok(_) | Err(_) => return Err(Why::Past(Bound::Form)),
    }
    match entry {
        Entry::Question { message, form, .. } => Ok((message, form)),
        Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Tool { .. }
        | Entry::Permission { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
        | Entry::Compaction { .. } => Err(Why::Past(Bound::Form)),
    }
}

/// `kind` within its bounds and with its texts cleaned, or why not.
fn kind_of(kind: FieldKind, name: &str) -> Result<FieldKind, Why> {
    let contradiction = || Why::Contradiction {
        field: name.to_owned(),
    };
    match kind {
        FieldKind::Text {
            format,
            min_length,
            max_length,
            pattern,
            default,
        } => {
            if let (Some(min), Some(max)) = (min_length, max_length)
                && min > max
            {
                return Err(contradiction());
            }
            if let Some(pattern) = &pattern
                && let PatternCheck::TooLong = pattern_check(pattern)
            {
                return Err(Why::Past(Bound::Pattern {
                    field: name.to_owned(),
                }));
            }
            let default = within(default, MAX_FORM_DESCRIPTION, || Bound::Description {
                field: Some(name.to_owned()),
            })?;
            Ok(FieldKind::Text {
                format,
                min_length,
                max_length,
                pattern,
                default,
            })
        }
        FieldKind::Number {
            minimum,
            maximum,
            default,
        } => {
            if let (Some(min), Some(max)) = (&minimum, &maximum)
                && let (Some(min), Some(max)) = (min.as_f64(), max.as_f64())
                && min > max
            {
                return Err(contradiction());
            }
            Ok(FieldKind::Number {
                minimum,
                maximum,
                default,
            })
        }
        FieldKind::Integer {
            minimum,
            maximum,
            default,
        } => {
            if let (Some(min), Some(max)) = (minimum, maximum)
                && min > max
            {
                return Err(contradiction());
            }
            Ok(FieldKind::Integer {
                minimum,
                maximum,
                default,
            })
        }
        FieldKind::Boolean { default } => Ok(FieldKind::Boolean { default }),
        FieldKind::Single {
            choices,
            default,
            other,
        } => Ok(FieldKind::Single {
            choices: choices_of(choices, name)?,
            default,
            other,
        }),
        FieldKind::Multi {
            choices,
            min_items,
            max_items,
            default,
            other,
        } => {
            if let (Some(min), Some(max)) = (min_items, max_items)
                && min > max
            {
                return Err(contradiction());
            }
            Ok(FieldKind::Multi {
                choices: choices_of(choices, name)?,
                min_items,
                max_items,
                default,
                other,
            })
        }
    }
}

/// A select's choices within their bounds, none repeated, their texts
/// cleaned.
fn choices_of(choices: Vec<Choice>, name: &str) -> Result<Vec<Choice>, Why> {
    if choices.len() > MAX_FORM_CHOICES {
        return Err(Why::Past(Bound::Choices {
            field: name.to_owned(),
        }));
    }
    let mut seen = BTreeSet::new();
    let mut kept = Vec::with_capacity(choices.len());
    for Choice {
        value,
        title,
        description,
        preview,
    } in choices
    {
        if !sendable(&value, MAX_CHOICE_VALUE) {
            return Err(Why::Past(Bound::ChoiceValue {
                field: name.to_owned(),
            }));
        }
        if !seen.insert(value.clone()) {
            return Err(Why::Repeated {
                field: name.to_owned(),
                value: named(&value),
            });
        }
        let field = || Some(name.to_owned());
        let title = within(Some(title), MAX_FORM_TITLE, || Bound::Title { field: field() })?.unwrap_or_default();
        let description = within(description, MAX_FORM_DESCRIPTION, || Bound::Description { field: field() })?;
        let preview = within(preview, MAX_FORM_PREVIEW, || Bound::Preview {
            field: name.to_owned(),
        })?;
        kept.push(Choice {
            value,
            title,
            description,
            preview,
        });
    }
    Ok(kept)
}

/// `fields` with each custom-answer field whose mark names a select of the
/// form, not yet given one, folded into it as its "Other" answer, keeping
/// its own key, title and description; the rest as they were, in order.
/// A secret custom-answer field makes its select secret (decision 15), so
/// its "Other" answer is hidden with the select's.
///
/// Then each field with no mark that [`unmarked_other`] takes for the
/// "Other" answer of the select before it is folded the same way, for an
/// agent that sends its "Other" as a field of its own and marks nothing
/// (Antigravity: `q1` and `q1_other`). Its title is `Other` and its
/// description is left off: all it said was the question again. A mark
/// always wins, since the select then has its answer.
fn folded(mut fields: Vec<Field>, marks: Vec<(usize, String)>, marked: &BTreeSet<usize>) -> Vec<Field> {
    let mut gone = BTreeSet::new();
    for (index, question) in marks {
        let Some(select) = fields.iter().position(|field| field.key == question) else {
            continue;
        };
        if select == index || gone.contains(&select) {
            continue;
        }
        let (key, title, description, secret) = {
            let custom = &fields[index];
            (
                custom.key.clone(),
                custom.title.clone().unwrap_or_else(|| "Other".to_owned()),
                custom.description.clone(),
                custom.secret,
            )
        };
        let select = &mut fields[select];
        let slot = match &mut select.kind {
            FieldKind::Single { other, .. } | FieldKind::Multi { other, .. } => other,
            FieldKind::Text { .. }
            | FieldKind::Number { .. }
            | FieldKind::Integer { .. }
            | FieldKind::Boolean { .. } => continue,
        };
        if slot.is_some() {
            continue;
        }
        *slot = Some(OtherAnswer { key, title, description });
        select.secret |= secret;
        gone.insert(index);
    }
    for index in 1..fields.len() {
        if marked.contains(&index) || gone.contains(&index) {
            continue;
        }
        let (before, from) = fields.split_at_mut(index);
        let (select, other) = (&mut before[index - 1], &from[0]);
        if !unmarked_other(select, other) {
            continue;
        }
        let slot = match &mut select.kind {
            FieldKind::Single { other, .. } | FieldKind::Multi { other, .. } => other,
            FieldKind::Text { .. }
            | FieldKind::Number { .. }
            | FieldKind::Integer { .. }
            | FieldKind::Boolean { .. } => continue,
        };
        *slot = Some(OtherAnswer {
            key: other.key.clone(),
            title: OTHER.to_owned(),
            description: None,
        });
        gone.insert(index);
    }
    fields
        .into_iter()
        .enumerate()
        .filter(|(index, _)| !gone.contains(index))
        .map(|(_, field)| field)
        .collect()
}

/// What a select's "Other" row is called when its field has no title.
const OTHER: &str = "Other";

/// The suffix of the key an agent that marks nothing gives a select's own
/// text field (`q1` and `q1_other`).
const OTHER_SUFFIX: &str = "_other";

/// Whether `field`, which carries no custom-answer mark and directly
/// follows `select`, is `select`'s "Other" answer: by structure alone,
/// never by what the texts say.
/// - `select` is a single-select or multi-select with no "Other" answer yet,
///   and the key of `field` is its key and `_other`;
/// - `field` is a plain optional text: not required (by the caller), not
///   secret, with no format, length bound, pattern or default;
/// - nothing it says is lost by showing the row as `Other`: its title, when
///   it has one, is `Other` (in any case), and its description, when it has
///   one, ends with the select's title, which is all a repeat of the
///   question is. A select with no title has no question to repeat, so a
///   description of any kind keeps the field apart; so does any other
///   title, or a description that says more.
fn unmarked_other(select: &Field, field: &Field) -> bool {
    let open = match &select.kind {
        FieldKind::Single { other: None, .. } | FieldKind::Multi { other: None, .. } => true,
        FieldKind::Single { other: Some(_), .. }
        | FieldKind::Multi { other: Some(_), .. }
        | FieldKind::Text { .. }
        | FieldKind::Number { .. }
        | FieldKind::Integer { .. }
        | FieldKind::Boolean { .. } => false,
    };
    let plain = matches!(
        &field.kind,
        FieldKind::Text {
            format: None,
            min_length: None,
            max_length: None,
            pattern: None,
            default: None,
        }
    );
    let titled = field.title.as_deref().is_none_or(|title| title.trim().eq_ignore_ascii_case(OTHER));
    let repeats = match (&field.description, &select.title) {
        (None, _) => true,
        (Some(description), Some(question)) => {
            let question = question.trim();
            !question.is_empty() && description.trim_end().ends_with(question)
        }
        (Some(_), None) => false,
    };
    open && plain
        && !field.required
        && !field.secret
        && titled
        && repeats
        && field.key.strip_suffix(OTHER_SUFFIX) == Some(select.key.as_str())
}

/// A multi-select can't require more items than it offers, its "Other"
/// answer counted as one more.
fn counted_choices(field: &Field) -> Result<(), Why> {
    match &field.kind {
        FieldKind::Multi {
            choices,
            min_items: Some(min),
            other,
            ..
        } if *min as usize > choices.len() + usize::from(other.is_some()) => Err(Why::Contradiction {
            field: named(&field.key),
        }),
        FieldKind::Multi { .. }
        | FieldKind::Text { .. }
        | FieldKind::Number { .. }
        | FieldKind::Integer { .. }
        | FieldKind::Boolean { .. }
        | FieldKind::Single { .. } => Ok(()),
    }
}

/// Drops `field`'s default when it isn't a valid value of the field.
fn drop_invalid_default(field: &mut Field) {
    let default = match &field.kind {
        FieldKind::Text { default: Some(text), .. } => Value::String(text.clone()),
        FieldKind::Number { default: Some(number), .. } => Value::Number(number.clone()),
        FieldKind::Integer { default: Some(integer), .. } => Value::from(*integer),
        FieldKind::Single { default: Some(value), .. } => Value::String(value.clone()),
        FieldKind::Multi { default, .. } if !default.is_empty() => {
            Value::Array(default.iter().cloned().map(Value::String).collect())
        }
        FieldKind::Text { default: None, .. }
        | FieldKind::Number { default: None, .. }
        | FieldKind::Integer { default: None, .. }
        | FieldKind::Single { default: None, .. }
        | FieldKind::Multi { .. }
        | FieldKind::Boolean { .. } => return,
    };
    if form::check_value(field, &default).is_ok() {
        return;
    }
    match &mut field.kind {
        FieldKind::Text { default, .. } => *default = None,
        FieldKind::Number { default, .. } => *default = None,
        FieldKind::Integer { default, .. } => *default = None,
        FieldKind::Single { default, .. } => *default = None,
        FieldKind::Multi { default, .. } => default.clear(),
        FieldKind::Boolean { .. } => {}
    }
}

/// The keys of `form`'s text fields whose pattern can't be checked.
fn unchecked_patterns(form: &Form) -> Vec<String> {
    form.fields
        .iter()
        .filter(|field| match &field.kind {
            FieldKind::Text { pattern: Some(pattern), .. } => {
                matches!(pattern_check(pattern), PatternCheck::Unchecked)
            }
            FieldKind::Text { pattern: None, .. }
            | FieldKind::Number { .. }
            | FieldKind::Integer { .. }
            | FieldKind::Boolean { .. }
            | FieldKind::Single { .. }
            | FieldKind::Multi { .. } => false,
        })
        .map(|field| named(&field.key))
        .collect()
}

impl Step<'_> {
    /// `elicitation/create` `id` (decision 3): a session's form is shown or
    /// declined; any other mode is refused `-32602`, request scope
    /// `-32601`, and params that don't read `-32602` with a notice.
    pub(super) fn question(&mut self, id: Id, params: Value) {
        let refusal = match self.s.rpc.dialect().elicitation(params) {
            Ok(Elicitation::Form(asked)) => return self.asked(id, asked),
            Ok(Elicitation::Url | Elicitation::OtherMode { .. }) => Refusal::FormOnly,
            Ok(Elicitation::RequestScoped) => Refusal::MethodNotFound,
            Err(_) => {
                self.notice(
                    NoticeLevel::Warning,
                    NoticeWeight::Normal,
                    "the agent asked a question Brindle couldn't read, which was refused".to_owned(),
                );
                Refusal::InvalidParams
            }
        };
        self.out.stdin.extend(self.s.rpc.dialect().encode(Request::Error {
            id: Some(&id),
            refusal,
        }));
        self.mark(Moment::Answered);
    }

    /// A form for this session, shown whole as a question held until a
    /// person answers it, or declined whole with a notice (decision 4).
    fn asked(&mut self, id: Id, asked: AskedForm) {
        let call = asked.call.as_ref().map(|call| bound(clean(call)));
        let (message, form) = match shown(asked) {
            Shown::Show { message, form } => (message, form),
            Shown::Decline(why) => {
                self.out.stdin.extend(self.s.rpc.dialect().encode(Request::ElicitationAnswer {
                    id: &id,
                    answer: Answer::Decline,
                }));
                self.notice(
                    NoticeLevel::Warning,
                    NoticeWeight::Normal,
                    format!("the agent asked a question Brindle can't show ({why}), which was declined"),
                );
                self.mark(Moment::Answered);
                return;
            }
        };
        // The card goes beside its tool entry only when the log holds it.
        let call = call.filter(|call| self.tool(Thread::Main, call).is_some());
        let unchecked = unchecked_patterns(&form);
        let entry = self.add(Entry::Question {
            call,
            message,
            form,
            outcome: None,
        });
        for field in unchecked {
            self.notice(
                NoticeLevel::Info,
                NoticeWeight::Detail,
                format!("question {entry}: field `{field}`'s pattern can't be checked, so its answers aren't checked against it"),
            );
        }
        if *self.s.transcript.turn() == TurnState::Cancelling {
            self.cancel_question_now(entry, &id);
        } else if self.s.rpc.hold(entry, id.clone(), Ask::Question).is_err() {
            self.cancel_question_now(entry, &id);
            self.notice(
                NoticeLevel::Warning,
                NoticeWeight::Normal,
                format!(
                    "more than {} requests were waiting on a person, so question {entry} was answered cancel",
                    rpc::MAX_WAITING
                ),
            );
        } else if *self.s.transcript.turn() != TurnState::Blocked {
            self.turn(TurnState::Blocked);
        }
        self.mark(Moment::Question);
    }

    /// Answers a form `cancel` at once and records its question cancelled.
    fn cancel_question_now(&mut self, entry: EntryId, id: &Id) {
        self.out.stdin.extend(self.s.rpc.dialect().encode(Request::ElicitationAnswer {
            id,
            answer: Answer::Cancel,
        }));
        self.emit(Event::Replied {
            id: entry,
            outcome: QuestionOutcome::Cancelled,
        });
    }

    /// `AGENT_REPLY` (decision 5): refused while the agent can't take
    /// answers, for an entry that isn't a waiting question, and for a
    /// submit `form::check` refuses; else `accept` with the checked values,
    /// or `decline` for a skip, recorded and checkpointed.
    pub(super) fn reply(&mut self, entry: EntryId, reply: Reply) -> Result<(), Refused> {
        match self.s.phase {
            Phase::Restarting { .. } | Phase::Refused | Phase::Broken | Phase::Exited | Phase::Lost => {
                self.readiness()?;
            }
            Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Loading { .. }
            | Phase::Applying { .. }
            | Phase::Ready { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. } => {}
        }
        let Some(Entry::Question { form, outcome, .. }) = self.s.transcript.entry(entry) else {
            return Err(Refused::NotAQuestion { entry });
        };
        if outcome.is_some() {
            return Err(Refused::AlreadyReplied { entry });
        }
        let outcome = match reply {
            Reply::Submit { values } => {
                let values = form::check(form, &values).map_err(|(field, problem)| Refused::BadReply {
                    entry,
                    field: named(&field),
                    problem,
                })?;
                // A secret value goes to the agent and nowhere else: the
                // log records it hidden (decision 15).
                let recorded = form::recorded(form, values.clone());
                let Some(answer) = self.s.rpc.answer_question(entry, Answer::Accept(&values)) else {
                    return Err(Refused::AlreadyReplied { entry });
                };
                self.out.stdin.extend(answer);
                QuestionOutcome::Answered { values: recorded }
            }
            Reply::Skip => {
                let Some(answer) = self.s.rpc.answer_question(entry, Answer::Decline) else {
                    return Err(Refused::AlreadyReplied { entry });
                };
                self.out.stdin.extend(answer);
                QuestionOutcome::Skipped
            }
        };
        self.emit(Event::Replied { id: entry, outcome });
        self.unblock();
        self.mark(Moment::Question);
        Ok(())
    }
}

/// The log's questions still waiting for an answer, in entry order: the
/// other side of the invariant `Rpc::waiting_entries` is checked against
/// after every step.
#[cfg(test)]
pub(in crate::acp) fn waiting_questions(transcript: &Transcript) -> Vec<EntryId> {
    transcript
        .entries()
        .filter(|(_, entry)| matches!(entry, Entry::Question { outcome: None, .. }))
        .map(|(id, _)| id)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{FormValue, PermissionOutcome, StopReason};

    use super::super::harness::*;
    use super::super::*;
    use super::*;
    use crate::acp::dialect::Dialect;

    /// An `elicitation/create` line with request id `id` and `params`.
    fn elicit(id: Value, params: Value) -> String {
        json!({"jsonrpc": "2.0", "id": id, "method": "elicitation/create", "params": params}).to_string()
    }

    /// The agent's `$/cancel_request` for its request `id`.
    fn cancel_request(id: Value) -> String {
        json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"requestId": id}}).to_string()
    }

    /// A session's form asking `properties`, `required` named.
    fn form_params(properties: Value, required: &[&str]) -> Value {
        json!({"sessionId": "s1", "mode": "form", "message": "Pick one",
               "requestedSchema": {"type": "object", "properties": properties, "required": required}})
    }

    /// A form of one required single-select `fruit`.
    fn fruit() -> Value {
        form_params(
            json!({"fruit": {"type": "string", "title": "Fruit",
                             "oneOf": [{"const": "apple", "title": "Apple"}, {"const": "pear", "title": "Pear"}]}}),
            &["fruit"],
        )
    }

    /// `params`' form as the decoder reads it and `shown` shows or
    /// declines it.
    fn show(params: Value) -> Shown {
        match Dialect::newest().elicitation(params) {
            Ok(Elicitation::Form(asked)) => shown(asked),
            other => panic!("not a form: {other:?}"),
        }
    }

    fn shown_form(params: Value) -> Form {
        match show(params) {
            Shown::Show { form, .. } => form,
            Shown::Decline(why) => panic!("declined: {why}"),
        }
    }

    fn declined(params: Value) -> Why {
        match show(params) {
            Shown::Decline(why) => why,
            Shown::Show { form, .. } => panic!("shown: {form:?}"),
        }
    }

    /// Asks the form of `params` as request `id`; its entry.
    fn ask_form(agent: &mut Agent, id: Value, params: Value) -> EntryId {
        agent.feed(&elicit(id, params));
        agent.last_question().0
    }

    fn outcome(agent: &Agent, entry: EntryId) -> Option<QuestionOutcome> {
        match agent.s.transcript.entry(entry) {
            Some(Entry::Question { outcome, .. }) => outcome.clone(),
            other => panic!("not a question: {other:?}"),
        }
    }

    fn submit(values: Value) -> Reply {
        let Value::Object(values) = values else {
            panic!("not an object");
        };
        Reply::Submit {
            values: values.into_iter().collect(),
        }
    }

    impl Agent {
        fn last_question(&self) -> (EntryId, Entry) {
            self.s
                .transcript
                .entries()
                .rfind(|(_, entry)| matches!(entry, Entry::Question { .. }))
                .map(|(id, entry)| (id, entry.clone()))
                .expect("a question entry")
        }
    }

    // --- shown ----------------------------------------------------------

    #[test]
    fn a_form_is_shown_with_its_texts_cleaned_and_its_required_fields() {
        let form = shown_form(json!({"sessionId": "s1", "mode": "form", "message": "Pick\u{1b}",
            "requestedSchema": {"type": "object", "title": "T\u{7}", "description": "D",
                "properties": {"a": {"type": "string", "title": "A\u{1b}"}, "b": {"type": "boolean"}},
                "required": ["b", "nobody"]}}));
        assert_eq!(form.title.as_deref(), Some("T\u{fffd}"));
        assert_eq!(form.description.as_deref(), Some("D"));
        assert_eq!(form.fields.len(), 2);
        assert_eq!(form.fields[0].title.as_deref(), Some("A\u{fffd}"));
        assert!(!form.fields[0].required);
        assert!(form.fields[1].required, "a required name that isn't a property is ignored");
        match show(fruit()) {
            Shown::Show { message, .. } => assert_eq!(message, "Pick one"),
            Shown::Decline(why) => panic!("declined: {why}"),
        }
    }

    #[test]
    fn an_unknown_property_type_declines_the_form_naming_the_field_and_type() {
        let why = declined(form_params(json!({"colour": {"type": "color"}}), &[]));
        assert_eq!(
            why,
            Why::UnknownKind {
                field: "colour".into(),
                kind: "color".into()
            }
        );
        assert_eq!(why.to_string(), "field `colour` is of type `color`");
    }

    #[test]
    fn contradicting_bounds_decline_the_form() {
        let contradictions = [
            json!({"type": "string", "minLength": 5, "maxLength": 2}),
            json!({"type": "number", "minimum": 2.5, "maximum": 1}),
            json!({"type": "integer", "minimum": 3, "maximum": 1}),
            json!({"type": "array", "minItems": 3, "maxItems": 2, "items": {"type": "string", "enum": ["a", "b", "c"]}}),
            json!({"type": "array", "minItems": 3, "items": {"type": "string", "enum": ["a", "b"]}}),
        ];
        for property in contradictions {
            assert_eq!(
                declined(form_params(json!({"x": property}), &[])),
                Why::Contradiction { field: "x".into() },
                "{property}"
            );
        }
        // An "Other" answer counts as one more choice.
        let other = form_params(
            json!({"x": {"type": "array", "minItems": 3, "items": {"type": "string", "enum": ["a", "b"]}},
                   "x_custom": {"type": "string", "title": "Other",
                                "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "x", "isCustomAnswer": true}}}}),
            &[],
        );
        assert_eq!(shown_form(other).fields.len(), 1);
    }

    #[test]
    fn a_select_repeating_a_value_declines_the_form() {
        let why = declined(form_params(json!({"x": {"type": "string", "enum": ["a", "b", "a"]}}), &[]));
        assert_eq!(
            why,
            Why::Repeated {
                field: "x".into(),
                value: "a".into()
            }
        );
        assert_eq!(why.to_string(), "field `x` offers `a` twice");
    }

    #[test]
    fn each_bound_declines_the_form_past_it() {
        let many: serde_json::Map<String, Value> =
            (0..=MAX_FORM_FIELDS).map(|n| (format!("f{n}"), json!({"type": "boolean"}))).collect();
        assert_eq!(declined(form_params(Value::Object(many), &[])), Why::Past(Bound::Fields));
        let key = "k".repeat(MAX_FORM_KEY + 1);
        for bad in [key.as_str(), "", "a\tb"] {
            assert!(
                matches!(declined(form_params(json!({bad: {"type": "boolean"}}), &[])), Why::Past(Bound::Key { .. })),
                "{bad:?}"
            );
        }
        let choices: Vec<String> = (0..=MAX_FORM_CHOICES).map(|n| format!("c{n}")).collect();
        assert_eq!(
            declined(form_params(json!({"x": {"type": "string", "enum": choices}}), &[])),
            Why::Past(Bound::Choices { field: "x".into() })
        );
        let long_value = "v".repeat(MAX_CHOICE_VALUE + 1);
        for bad in [long_value.as_str(), "", "a\nb"] {
            assert_eq!(
                declined(form_params(json!({"x": {"type": "string", "enum": [bad]}}), &[])),
                Why::Past(Bound::ChoiceValue { field: "x".into() }),
                "{bad:?}"
            );
        }
        let title = "t".repeat(MAX_FORM_TITLE + 1);
        assert_eq!(
            declined(form_params(json!({"x": {"type": "boolean", "title": title}}), &[])),
            Why::Past(Bound::Title { field: Some("x".into()) })
        );
        assert_eq!(
            declined(form_params(
                json!({"x": {"type": "string", "oneOf": [{"const": "a", "title": title}]}}),
                &[]
            )),
            Why::Past(Bound::Title { field: Some("x".into()) })
        );
        let description = "d".repeat(MAX_FORM_DESCRIPTION + 1);
        assert_eq!(
            declined(form_params(json!({"x": {"type": "boolean", "description": description}}), &[])),
            Why::Past(Bound::Description { field: Some("x".into()) })
        );
        assert_eq!(
            declined(form_params(json!({"x": {"type": "string", "default": description}}), &[])),
            Why::Past(Bound::Description { field: Some("x".into()) })
        );
        let pattern = "a".repeat(MAX_FORM_PATTERN + 1);
        assert_eq!(
            declined(form_params(json!({"x": {"type": "string", "pattern": pattern}}), &[])),
            Why::Past(Bound::Pattern { field: "x".into() })
        );
        let preview = "p".repeat(MAX_FORM_PREVIEW + 1);
        assert_eq!(
            declined(form_params(
                json!({"x": {"type": "string", "oneOf": [{"const": "a", "title": "A",
                    "_meta": {"_claude/askUserQuestionOption": {"preview": preview}}}]}}),
                &[]
            )),
            Why::Past(Bound::Preview { field: "x".into() })
        );
        let mut message = form_params(json!({}), &[]);
        message["message"] = json!("m".repeat(MAX_FORM_MESSAGE + 1));
        assert_eq!(declined(message), Why::Past(Bound::Message));
        let mut title_of_form = form_params(json!({}), &[]);
        title_of_form["requestedSchema"]["title"] = json!(title);
        assert_eq!(declined(title_of_form), Why::Past(Bound::Title { field: None }));
        // Every field within its own bounds, and the whole past the
        // entry's.
        let previews: Vec<Value> = (0..MAX_FORM_CHOICES)
            .map(|n| json!({"const": format!("c{n}"), "title": "C",
                            "_meta": {"_claude/askUserQuestionOption": {"preview": "p".repeat(MAX_FORM_PREVIEW)}}}))
            .collect();
        let why = declined(form_params(json!({"x": {"type": "string", "oneOf": previews}}), &[]));
        assert_eq!(why, Why::Past(Bound::Form));
        assert_eq!(why.to_string(), "it is larger than 192 KiB");
    }

    #[test]
    fn a_custom_answer_field_folds_into_the_select_it_names_in_either_shape() {
        // Claude's object, in the root spelling.
        let claude = shown_form(form_params(
            json!({"question_0": {"type": "string", "title": "Fruit", "oneOf": [{"const": "a", "title": "A"}]},
                   "question_0_custom": {"type": "string", "title": "Other",
                       "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "question_0", "isCustomAnswer": true}}}}),
            &["question_0"],
        ));
        assert_eq!(claude.fields.len(), 1);
        assert!(matches!(
            &claude.fields[0].kind,
            FieldKind::Single { other: Some(OtherAnswer { key, title, description: None }), .. }
                if key == "question_0_custom" && title == "Other"
        ));
        // Codex's `true`, its select from `_meta.codex.questionId`, on a
        // multi-select, in the namespace spelling.
        let codex = shown_form(form_params(
            json!({"fruit": {"type": "array", "items": {"type": "string", "enum": ["a", "b"]}},
                   "fruit_note": {"type": "string", "title": "Additional answer or note", "description": "Say more",
                       "_meta": {"codex": {"questionId": "fruit", "role": "user_note"},
                                 "jetbrains": {"air": {"version": 1, "customAnswer": true}}}}}),
            &[],
        ));
        assert_eq!(codex.fields.len(), 1);
        assert!(matches!(
            &codex.fields[0].kind,
            FieldKind::Multi { other: Some(OtherAnswer { key, title, description: Some(description) }), .. }
                if key == "fruit_note" && title == "Additional answer or note" && description == "Say more"
        ));
        // A mark naming no select of the form, or naming a text field,
        // leaves the field ordinary.
        let nothing = shown_form(form_params(
            json!({"name": {"type": "string"},
                   "a": {"type": "string", "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "nobody", "isCustomAnswer": true}}},
                   "b": {"type": "string", "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "name", "isCustomAnswer": true}}},
                   "c": {"type": "string", "_meta": {"_askUserQuestionCustomAnswer": true}}}),
            &[],
        ));
        assert_eq!(nothing.fields.len(), 4);
        // A second mark for the same select stays ordinary.
        let twice = shown_form(form_params(
            json!({"q": {"type": "string", "enum": ["a"]},
                   "q1": {"type": "string", "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "q", "isCustomAnswer": true}}},
                   "q2": {"type": "string", "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "q", "isCustomAnswer": true}}}}),
            &[],
        ));
        assert_eq!(
            twice.fields.iter().map(|field| field.key.as_str()).collect::<Vec<_>>(),
            ["q", "q2"]
        );
    }

    /// A select `q` offering `a` and `b`, titled `Fruit`, and a text field
    /// `q_other` after it, as Antigravity sends its "Other" (the capture
    /// `antigravity-1.6.1-question-form-*`), `other` merged into the text
    /// field's own properties.
    fn unmarked_pair(other: Value) -> Value {
        let mut text = json!({"type": "string", "title": "Other", "description": "Optional free-form answer to: Fruit"});
        if let (Value::Object(text), Value::Object(other)) = (&mut text, other) {
            text.extend(other);
        }
        json!({"q": {"type": "string", "title": "Fruit", "oneOf": [{"const": "1", "title": "A"}, {"const": "2", "title": "B"}]},
               "q_other": text})
    }

    fn keys_of(form: &Form) -> Vec<&str> {
        form.fields.iter().map(|field| field.key.as_str()).collect()
    }

    /// The captured form's own words: Antigravity's `Other` is a string
    /// field of its own with no mark, and each is shown as its select's
    /// `Other` row, with the key it was sent under and the title `Other`
    /// and no description (the one it sent only repeats the question).
    #[test]
    fn an_unmarked_other_field_that_follows_its_select_folds_into_it() {
        for (name, log) in [
            ("1", include_str!("../../../tests/fixtures/acp/antigravity-1.6.1-question-form-1.log")),
            ("2", include_str!("../../../tests/fixtures/acp/antigravity-1.6.1-question-form-2.log")),
            ("3", include_str!("../../../tests/fixtures/acp/antigravity-1.6.1-question-form-3.log")),
        ] {
            let params = log
                .lines()
                .filter_map(|line| line.split_once('\t'))
                .filter_map(|(_, json)| serde_json::from_str::<Value>(json).ok())
                .find(|line| line["method"] == json!("elicitation/create"))
                .map(|line| line["params"].clone())
                .expect("the capture's form");
            let form = shown_form(params);
            assert_eq!(keys_of(&form), ["q1", "q2"], "{name}");
            let other = |key: &str| Some(OtherAnswer { key: key.into(), title: "Other".into(), description: None });
            assert!(matches!(&form.fields[0].kind, FieldKind::Single { other: o, .. } if *o == other("q1_other")), "{name}");
            assert!(matches!(&form.fields[1].kind, FieldKind::Multi { other: o, .. } if *o == other("q2_other")), "{name}");
            assert_eq!(form.fields[0].label(), "What is your favourite color?", "{name}");
            assert!(form.fields.iter().all(|field| !field.required && !field.secret), "{name}");
        }
    }

    /// Six questions, as the user's Antigravity asked: six selects, each
    /// with its `Other`, in the order sent, not twelve fields.
    #[test]
    fn six_unmarked_pairs_are_six_fields() {
        let mut properties = serde_json::Map::new();
        for n in 1..=6 {
            let one = unmarked_pair(json!({}));
            let (select, other) = (one["q"].clone(), one["q_other"].clone());
            let mut select = select;
            if n % 3 == 0 {
                select = json!({"type": "array", "title": "Fruit", "items": {"anyOf": [{"const": "1", "title": "A"}]}});
            }
            properties.insert(format!("q{n}"), select);
            properties.insert(format!("q{n}_other"), other);
        }
        let form = shown_form(form_params(Value::Object(properties), &[]));
        assert_eq!(keys_of(&form), ["q1", "q2", "q3", "q4", "q5", "q6"]);
        for field in &form.fields {
            let other = match &field.kind {
                FieldKind::Single { other, .. } | FieldKind::Multi { other, .. } => other.as_ref().map(|other| other.key.as_str()),
                _ => None,
            };
            assert_eq!(other, Some(format!("{}_other", field.key).as_str()));
        }
    }

    /// A field that only looks like an `Other` stays an ordinary field,
    /// each condition of the rule broken in turn; one that keeps them is
    /// folded whatever its words are (never by the title's wording alone).
    #[test]
    fn a_look_alike_stays_an_ordinary_field() {
        let folds = |form: &Form| keys_of(form) == ["q"];
        let plain = |other: Value| shown_form(form_params(unmarked_pair(other), &[]));
        assert!(folds(&plain(json!({}))));
        // No title or description at all is still plain.
        assert!(folds(&shown_form(form_params(json!({
            "q": {"type": "string", "oneOf": [{"const": "1", "title": "A"}]}, "q_other": {"type": "string"}}), &[]))));
        for (why, other) in [
            ("a bounded text", json!({"maxLength": 40})),
            ("a text with a minimum", json!({"minLength": 1})),
            ("a pattern", json!({"pattern": "^[a-z]+$"})),
            ("a format", json!({"format": "email"})),
            ("a default", json!({"default": "teal"})),
            ("a choice list", json!({"enum": ["x", "y"]})),
            ("a secret", json!({"_meta": {"codex": {"isSecret": true}}})),
            ("a boolean", json!({"type": "boolean"})),
            ("a number", json!({"type": "number"})),
            ("a mark naming nothing", json!({"_meta": {"_askUserQuestionCustomAnswer": {"questionId": "nobody", "isCustomAnswer": true}}})),
        ] {
            let form = plain(other);
            assert_eq!(keys_of(&form), ["q", "q_other"], "{why}");
            assert!(matches!(&form.fields[0].kind, FieldKind::Single { other: None, .. }), "{why}");
        }
        // Required, by the form's own list.
        let required = shown_form(form_params(unmarked_pair(json!({})), &["q_other"]));
        assert_eq!(keys_of(&required), ["q", "q_other"], "a required text");
        // Not the select's key and `_other`.
        for key in ["q_Other", "q_note", "q_other2", "q-other", "other"] {
            let pair = unmarked_pair(json!({}));
            let properties = json!({"q": pair["q"], key: pair["q_other"]});
            let form = shown_form(form_params(properties, &[]));
            assert_eq!(form.fields.len(), 2, "{key}");
        }
        // Not directly after its select, and before it.
        let mut apart = unmarked_pair(json!({}));
        apart["between"] = json!({"type": "boolean"});
        let mut properties = serde_json::Map::new();
        for key in ["q", "between", "q_other"] {
            properties.insert(key.to_owned(), apart[key].clone());
        }
        assert_eq!(keys_of(&shown_form(form_params(Value::Object(properties), &[]))), ["q", "between", "q_other"]);
        let mut properties = serde_json::Map::new();
        for key in ["q_other", "q"] {
            properties.insert(key.to_owned(), unmarked_pair(json!({}))[key].clone());
        }
        assert_eq!(keys_of(&shown_form(form_params(Value::Object(properties), &[]))), ["q_other", "q"]);
        // A text field after a field that isn't a select.
        let form = shown_form(form_params(json!({"q": {"type": "string"}, "q_other": {"type": "string"}}), &[]));
        assert_eq!(keys_of(&form), ["q", "q_other"]);
    }

    /// The person must be able to see what a field asks: a title that says
    /// more than `Other`, or a description that says more than the
    /// question it repeats, leaves it a field of its own, shown whole;
    /// the question repeated (as Antigravity does) is folded.
    #[test]
    fn a_field_that_says_more_than_other_is_not_folded() {
        let kept = |other: Value| keys_of(&shown_form(form_params(unmarked_pair(other), &[]))) == ["q", "q_other"];
        assert!(kept(json!({"title": "Which citrus, exactly?"})));
        assert!(kept(json!({"title": "Other", "description": "Name a fruit we don't stock; it may take a week"})));
        assert!(kept(json!({"description": "Not the question's words"})));
        // The question repeated, however it is introduced, or `Other` in
        // any case, or no title.
        for other in [
            json!({}),
            json!({"description": "Fruit"}),
            json!({"description": "Optional free-form answer to: Fruit"}),
            json!({"title": "other"}),
            json!({"title": " Other "}),
        ] {
            assert!(!kept(other.clone()), "{other}");
        }
        let mut untitled = unmarked_pair(json!({"title": "Other", "description": "Optional free-form answer to: Fruit"}));
        untitled["q"]["title"] = Value::Null;
        assert_eq!(
            keys_of(&shown_form(form_params(untitled, &[]))),
            ["q", "q_other"],
            "a select with no title has no question to repeat"
        );
    }

    /// A mark always wins: the marked field is the select's `Other`, and an
    /// unmarked `_other` beside it stays a field of its own, as does a
    /// second `_other` for a select that already has one.
    #[test]
    fn a_marked_field_wins_over_an_unmarked_other() {
        let mut properties = unmarked_pair(json!({}));
        properties["q_custom"] = json!({"type": "string", "title": "Other",
            "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "q", "isCustomAnswer": true}}});
        let form = shown_form(form_params(properties, &[]));
        assert_eq!(keys_of(&form), ["q", "q_other"]);
        assert!(matches!(&form.fields[0].kind, FieldKind::Single { other: Some(OtherAnswer { key, .. }), .. } if key == "q_custom"));
        // Claude's own order and Codex's marked note are as they were.
        let mut properties = serde_json::Map::new();
        let pair = unmarked_pair(json!({}));
        properties.insert("q".into(), pair["q"].clone());
        properties.insert("q_custom".into(), json!({"type": "string", "title": "Other",
            "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "q", "isCustomAnswer": true}}}));
        properties.insert("q_other".into(), pair["q_other"].clone());
        assert_eq!(keys_of(&shown_form(form_params(Value::Object(properties), &[]))), ["q", "q_other"]);
    }

    /// The captured replies: picks alone, `Other` alone with no pick, a
    /// pick beside the `Other` of a single choice and a multi-select's
    /// picks beside its `Other`. `play` holds each reply the core sends
    /// to the capture's own line, so what goes back is what Antigravity
    /// took, under both fields' own keys.
    #[test]
    fn the_captured_antigravity_replies_are_sent_as_the_capture_has_them() {
        let many = |values: &[&str]| FormValue::Many(values.iter().map(|value| (*value).to_owned()).collect());
        let text = |value: &str| FormValue::Text(value.into());
        for (name, first) in [
            ("agy-picks", answered(&[("q1", text("1")), ("q2", many(&["1", "2"]))])),
            (
                "agy-other-alone",
                answered(&[("q1_other", text("teal")), ("q2", many(&["1"])), ("q2_other", text("otter"))]),
            ),
            (
                "agy-pick-and-other",
                answered(&[("q1", text("1")), ("q1_other", text("teal")), ("q2", many(&["1"]))]),
            ),
        ] {
            let (agent, played) = play(capture(name), |_, _| {});
            assert_eq!(outcomes(&agent, &played), [first], "{name}");
        }
        // An empty `Other` is no answer.
        let mut agent = Agent::ready();
        agent.turn("one");
        let params = form_params(
            json!({"q": unmarked_pair(json!({}))["q"], "q_other": unmarked_pair(json!({}))["q_other"]}),
            &[],
        );
        let entry = ask_form(&mut agent, json!(1), params);
        let out = agent.cmd(Command::Reply { entry, reply: submit(json!({"q": "1", "q_other": ""})) });
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"action\":\"accept\",\"content\":{\"q\":\"1\"}}}\n"
        );
    }

    #[test]
    fn a_default_that_isnt_a_valid_value_is_dropped_and_a_valid_one_kept() {
        let form = shown_form(form_params(
            json!({"t": {"type": "string", "maxLength": 2, "default": "long"},
                   "e": {"type": "string", "format": "email", "default": "a@b.c"},
                   "n": {"type": "number", "maximum": 1, "default": 2.5},
                   "i": {"type": "integer", "minimum": 0, "default": 3},
                   "s": {"type": "string", "enum": ["a"], "default": "z"},
                   "m": {"type": "array", "minItems": 2, "items": {"type": "string", "enum": ["a", "b"]}, "default": ["a"]},
                   "k": {"type": "array", "items": {"type": "string", "enum": ["a", "b"]}, "default": ["b"]}}),
            &[],
        ));
        let defaults: Vec<String> = form
            .fields
            .iter()
            .map(|field| match &field.kind {
                FieldKind::Text { default, .. } => format!("{default:?}"),
                FieldKind::Number { default, .. } => format!("{default:?}"),
                FieldKind::Integer { default, .. } => format!("{default:?}"),
                FieldKind::Single { default, .. } => format!("{default:?}"),
                FieldKind::Multi { default, .. } => format!("{default:?}"),
                FieldKind::Boolean { default } => format!("{default:?}"),
            })
            .collect();
        assert_eq!(
            defaults,
            ["None", "Some(\"a@b.c\")", "None", "Some(3)", "None", "[]", "[\"b\"]"]
        );
    }

    // --- holding --------------------------------------------------------

    #[test]
    fn a_form_is_held_as_a_question_that_blocks_the_turn_and_checkpoints() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let out = agent.feed(&elicit(json!(7), fruit()));
        assert_eq!(shape(&out.events), ["added question", "turn blocked"]);
        assert_eq!(out.checkpoint, Some(Moment::Question));
        assert!(out.stdin.is_empty(), "never answered on its own");
        let (entry, question) = agent.last_question();
        assert!(matches!(question, Entry::Question { call: None, outcome: None, .. }));
        assert_eq!(agent.s.rpc.waiting_entries(Ask::Question), [entry]);
    }

    #[test]
    fn the_question_names_its_tool_call_only_when_the_log_holds_it() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&tool_call("call_1", "AskUserQuestion", "pending"));
        let mut params = fruit();
        params["toolCallId"] = json!("call_1");
        ask_form(&mut agent, json!(1), params.clone());
        assert!(matches!(agent.last_question().1, Entry::Question { call: Some(call), .. } if call == "call_1"));
        params["toolCallId"] = json!("call_9");
        ask_form(&mut agent, json!(2), params);
        assert!(matches!(agent.last_question().1, Entry::Question { call: None, .. }));
    }

    #[test]
    fn a_declined_form_is_answered_decline_with_a_notice_and_no_entry() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let out = agent.feed(&elicit(json!("e1"), form_params(json!({"colour": {"type": "color"}}), &[])));
        assert_eq!(shape(&out.events), ["added notice"]);
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":\"e1\",\"result\":{\"action\":\"decline\"}}\n"
        );
        assert_eq!(
            agent.notices(),
            ["the agent asked a question Brindle can't show (field `colour` is of type `color`), which was declined"]
        );
        assert_eq!(*agent.turn_state(), TurnState::Working);
        assert_eq!(out.checkpoint, Some(Moment::Answered));
    }

    #[test]
    fn other_modes_request_scope_and_unreadable_params_are_refused() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let url = json!({"sessionId": "s1", "mode": "url", "message": "Open", "url": "https://example.com", "elicitationId": "x"});
        let other = json!({"sessionId": "s1", "mode": "telepathy", "message": "Think"});
        let scoped = json!({"requestId": 4, "mode": "form", "message": "Pick", "requestedSchema": {"type": "object"}});
        let unreadable = json!({"sessionId": "s1", "mode": 7});
        for (params, code, message) in [
            (url, -32602, "Brindle offers form elicitation only"),
            (other, -32602, "Brindle offers form elicitation only"),
            (scoped, -32601, "Method not found"),
            (unreadable, -32602, "Invalid params"),
        ] {
            let sent = agent.sent.len();
            let out = agent.feed(&elicit(json!(3), params.clone()));
            assert_eq!(out.checkpoint, Some(Moment::Answered), "{params}");
            let answer = &agent.sent_since(sent)[0];
            assert_eq!(answer["id"], json!(3));
            assert_eq!(answer["error"]["code"], json!(code), "{params}");
            assert_eq!(answer["error"]["message"], json!(message), "{params}");
        }
        assert_eq!(
            agent.notices(),
            ["the agent asked a question Brindle couldn't read, which was refused"],
            "only unreadable params add a notice"
        );
        assert!(agent.s.rpc.waiting().is_empty());
    }

    #[test]
    fn a_pattern_that_cant_be_checked_gets_a_detail_notice() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = ask_form(&mut agent, json!(1), form_params(json!({"x": {"type": "string", "pattern": "(?=a)"}}), &[]));
        assert_eq!(
            agent.notices(),
            [format!("question {entry}: field `x`'s pattern can't be checked, so its answers aren't checked against it")]
        );
    }

    #[test]
    fn a_form_past_the_cap_is_answered_cancel_with_a_notice() {
        let mut agent = Agent::ready();
        agent.turn("one");
        for n in 0..16 {
            agent.ask(json!(n), &ALLOW_REJECT);
        }
        let out = agent.feed(&elicit(json!("q"), fruit()));
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":\"q\",\"result\":{\"action\":\"cancel\"}}\n"
        );
        let (entry, _) = agent.last_question();
        assert_eq!(outcome(&agent, entry), Some(QuestionOutcome::Cancelled));
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some(format!("more than 16 requests were waiting on a person, so question {entry} was answered cancel").as_str())
        );
    }

    #[test]
    fn a_form_while_cancelling_is_answered_cancel_at_once() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.cmd(Command::Cancel);
        let out = agent.feed(&elicit(json!(5), fruit()));
        assert_eq!(out.stdin, b"{\"jsonrpc\":\"2.0\",\"id\":5,\"result\":{\"action\":\"cancel\"}}\n");
        let (entry, _) = agent.last_question();
        assert_eq!(outcome(&agent, entry), Some(QuestionOutcome::Cancelled));
        assert_eq!(*agent.turn_state(), TurnState::Cancelling);
    }

    #[test]
    fn two_identical_forms_are_two_questions_answered_separately() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let first = ask_form(&mut agent, json!(1), fruit());
        let second = ask_form(&mut agent, json!(2), fruit());
        assert_ne!(first, second);
        assert_eq!(agent.s.rpc.waiting_entries(Ask::Question), [first, second]);
        let out = agent.cmd(Command::Reply {
            entry: second,
            reply: submit(json!({"fruit": "pear"})),
        });
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"action\":\"accept\",\"content\":{\"fruit\":\"pear\"}}}\n"
        );
        assert_eq!(outcome(&agent, first), None);
        assert_eq!(*agent.turn_state(), TurnState::Blocked, "the first still waits");
        let out = agent.cmd(Command::Reply {
            entry: first,
            reply: Reply::Skip,
        });
        assert_eq!(out.stdin, b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"action\":\"decline\"}}\n");
        assert_eq!(outcome(&agent, first), Some(QuestionOutcome::Skipped));
        assert_eq!(*agent.turn_state(), TurnState::Working);
    }

    #[test]
    fn a_prompts_end_turn_with_a_form_waiting_ends_the_turn_and_leaves_the_question_waiting() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        let entry = ask_form(&mut agent, json!("async"), fruit());
        agent.end(id, "end_turn");
        assert_eq!(*agent.turn_state(), ended(StopReason::EndTurn));
        assert_eq!(outcome(&agent, entry), None);
        assert_eq!(agent.s.rpc.waiting_entries(Ask::Question), [entry]);
        // A prompt goes at once, with no turn running.
        assert_eq!(agent.prompt("two").reply, Some(Ok(())));
        assert_eq!(*agent.turn_state(), TurnState::Working);
        // A late answer is still sent.
        let out = agent.cmd(Command::Reply {
            entry,
            reply: submit(json!({"fruit": "apple"})),
        });
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(*agent.turn_state(), TurnState::Working);
    }

    // --- replies --------------------------------------------------------

    #[test]
    fn a_submit_is_checked_and_sent_as_accept_with_the_checked_values() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = ask_form(
            &mut agent,
            json!(1),
            form_params(
                json!({"n": {"type": "integer"}, "q": {"type": "string", "enum": ["a", "b"]},
                       "q_custom": {"type": "string", "title": "Other",
                           "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "q", "isCustomAnswer": true}}}}),
                &["n"],
            ),
        );
        let out = agent.cmd(Command::Reply {
            entry,
            reply: submit(json!({"n": 3, "q_custom": "c"})),
        });
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(shape(&out.events), ["replied", "turn working"]);
        assert_eq!(out.checkpoint, Some(Moment::Question));
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"action\":\"accept\",\"content\":{\"n\":3,\"q_custom\":\"c\"}}}\n"
        );
        assert_eq!(
            outcome(&agent, entry),
            Some(QuestionOutcome::Answered {
                values: BTreeMap::from([
                    ("n".to_owned(), FormValue::Integer(3)),
                    ("q_custom".to_owned(), FormValue::Text("c".into())),
                ])
            })
        );
    }

    /// Codex's secret question (decision 15): the select and its note both
    /// marked `isSecret`, as Codex sends them.
    fn secret_params() -> Value {
        form_params(
            json!({
                "fruit": {"type": "string", "title": "Fruit", "oneOf": [{"const": "Apples", "title": "Apples"}],
                          "_meta": {"codex": {"isOther": true, "isSecret": true}}},
                "fruit_note": {"type": "string", "title": "Additional answer or note",
                               "_meta": {"codex": {"questionId": "fruit", "role": "user_note", "isSecret": true},
                                         "_askUserQuestionCustomAnswer": true,
                                         "jetbrains": {"air": {"customAnswer": true}}}},
                "pin": {"type": "string", "_meta": {"codex": {"isSecret": true}}},
                "name": {"type": "string", "_meta": {"codex": {"isSecret": false}}}
            }),
            &[],
        )
    }

    #[test]
    fn a_field_codex_marks_secret_is_shown_secret_with_its_note_folded_in() {
        let form = shown_form(secret_params());
        let secret: Vec<(&str, bool)> = form.fields.iter().map(|field| (field.key.as_str(), field.secret)).collect();
        assert_eq!(secret, [("fruit", true), ("pin", true), ("name", false)]);
        assert!(matches!(&form.fields[0].kind, FieldKind::Single { other: Some(other), .. } if other.key == "fruit_note"));
    }

    /// Decision 15: a secret answer goes to the agent whole and nowhere
    /// else: the event, the log, and so every replay and page, hold it
    /// hidden.
    #[test]
    fn a_secret_answer_is_sent_to_the_agent_and_recorded_hidden() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = ask_form(&mut agent, json!(1), secret_params());
        let out = agent.cmd(Command::Reply {
            entry,
            reply: submit(json!({"fruit_note": "quinces", "pin": "hunter2", "name": "Ada"})),
        });
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(
            agent.sent.last().expect("an answer")["result"]["content"],
            json!({"fruit_note": "quinces", "pin": "hunter2", "name": "Ada"})
        );
        let recorded = Some(QuestionOutcome::Answered {
            values: BTreeMap::from([
                ("fruit_note".to_owned(), FormValue::Hidden),
                ("pin".to_owned(), FormValue::Hidden),
                ("name".to_owned(), FormValue::Text("Ada".into())),
            ]),
        });
        assert_eq!(outcome(&agent, entry), recorded);
        for event in &out.events {
            let encoded = serde_json::to_string(event).expect("it encodes");
            assert!(!encoded.contains("hunter2") && !encoded.contains("quinces"), "{encoded}");
        }
        let log = serde_json::to_string(&agent.entries()).expect("it encodes");
        assert!(!log.contains("hunter2") && !log.contains("quinces"));
    }

    #[test]
    fn a_reply_is_refused_saying_why() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let permission = agent.ask(json!(0), &ALLOW_REJECT);
        let entry = ask_form(&mut agent, json!(1), fruit());
        let refused = |agent: &mut Agent, entry, reply| agent.cmd(Command::Reply { entry, reply }).reply;
        let missing = refused(&mut agent, entry, submit(json!({})));
        assert_eq!(
            missing,
            Some(Err(Refused::BadReply {
                entry,
                field: "fruit".into(),
                problem: form::FieldProblem::Missing
            }))
        );
        assert_eq!(
            Refused::BadReply {
                entry,
                field: "fruit".into(),
                problem: form::FieldProblem::Missing
            }
            .to_string(),
            format!("question {entry}: field `fruit` is required")
        );
        assert_eq!(
            refused(&mut agent, entry, submit(json!({"fruit": "plum"}))),
            Some(Err(Refused::BadReply {
                entry,
                field: "fruit".into(),
                problem: form::FieldProblem::NotAChoice
            }))
        );
        assert_eq!(
            refused(&mut agent, permission, Reply::Skip),
            Some(Err(Refused::NotAQuestion { entry: permission }))
        );
        assert_eq!(
            Refused::NotAQuestion { entry: permission }.to_string(),
            format!("entry {permission} isn't a question")
        );
        assert_eq!(refused(&mut agent, entry, Reply::Skip), Some(Ok(())));
        assert_eq!(
            refused(&mut agent, entry, Reply::Skip),
            Some(Err(Refused::AlreadyReplied { entry }))
        );
        assert_eq!(
            Refused::AlreadyReplied { entry }.to_string(),
            format!("question {entry} was already answered")
        );
        // A refused reply writes nothing.
        let sent = agent.sent.len();
        refused(&mut agent, entry, Reply::Skip);
        assert!(agent.sent_since(sent).is_empty());
    }

    // --- cancelling -----------------------------------------------------

    #[test]
    fn a_cancel_answers_a_waiting_form_cancel_and_records_it_cancelled() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let permission = agent.ask(json!(0), &ALLOW_REJECT);
        let entry = ask_form(&mut agent, json!(1), fruit());
        let out = agent.cmd(Command::Cancel);
        assert_eq!(shape(&out.events), ["answered", "replied", "turn cancelling"]);
        let lines: Vec<&[u8]> = out.stdin.split(|b| *b == b'\n').filter(|l| !l.is_empty()).collect();
        assert_eq!(lines.len(), 3, "session/cancel and two answers");
        assert_eq!(lines[2], b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"action\":\"cancel\"}}");
        assert_eq!(outcome(&agent, entry), Some(QuestionOutcome::Cancelled));
        assert!(matches!(
            agent.s.transcript.entry(permission),
            Some(Entry::Permission { outcome: Some(PermissionOutcome::Cancelled), .. })
        ));
    }

    #[test]
    fn a_withdrawn_form_is_answered_cancel_and_recorded_withdrawn() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = ask_form(&mut agent, json!("w"), fruit());
        let out = agent.feed(&cancel_request(json!("w")));
        assert_eq!(shape(&out.events), ["replied", "turn working"]);
        assert_eq!(out.stdin, b"{\"jsonrpc\":\"2.0\",\"id\":\"w\",\"result\":{\"action\":\"cancel\"}}\n");
        assert_eq!(out.checkpoint, Some(Moment::Question));
        assert_eq!(outcome(&agent, entry), Some(QuestionOutcome::Withdrawn));
    }

    #[test]
    fn a_cancel_request_after_a_cancel_answered_the_form_is_ignored() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = ask_form(&mut agent, json!(4), fruit());
        agent.cmd(Command::Cancel);
        let sent = agent.sent.len();
        let out = agent.feed(&cancel_request(json!(4)));
        assert!(out.events.is_empty() && out.stdin.is_empty());
        assert!(agent.sent_since(sent).is_empty());
        assert_eq!(outcome(&agent, entry), Some(QuestionOutcome::Cancelled));
    }

    #[test]
    fn an_exit_records_a_waiting_question_cancelled_and_answers_no_one() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = ask_form(&mut agent, json!(1), fruit());
        let out = agent.step(Input::Exited {
            code: Some(1),
            stderr: b"",
        });
        assert!(out.stdin.is_empty());
        assert_eq!(shape(&out.events), ["replied", "turn failed", "agent exited"]);
        assert_eq!(outcome(&agent, entry), Some(QuestionOutcome::Cancelled));
    }

    #[test]
    fn a_handling_fault_answers_a_waiting_form_cancel() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = ask_form(&mut agent, json!("f"), fruit());
        let sent = agent.sent.len();
        let out = agent.step(Input::Fault {
            reason: "panicked".into(),
        });
        assert_eq!(shape(&out.events), ["replied", "turn failed", "agent failed"]);
        let answers = agent.sent_since(sent);
        assert_eq!(answers.len(), 1, "{answers:?}");
        assert_eq!(answers[0]["id"], json!("f"));
        assert_eq!(answers[0]["result"]["action"], json!("cancel"));
        assert_eq!(outcome(&agent, entry), Some(QuestionOutcome::Cancelled));
    }

    #[test]
    fn a_hang_up_at_a_login_restart_records_a_waiting_question_cancelled() {
        let mut agent = Agent::ready_with_methods();
        let id = agent.turn("one");
        let entry = ask_form(&mut agent, json!("h"), fruit());
        agent.feed(&error(id, AUTH_REQUIRED, "expired"));
        let out = agent.step(Input::Restart);
        assert!(out.release.is_some());
        assert!(out.stdin.is_empty(), "nothing goes to an agent being hung up");
        assert_eq!(outcome(&agent, entry), Some(QuestionOutcome::Cancelled));
        // The agent is starting again, which takes no answers.
        assert_eq!(
            agent.cmd(Command::Reply { entry, reply: Reply::Skip }).reply,
            Some(Err(Refused::NotReady))
        );
    }

    // --- the captures (task 2.8) ----------------------------------------

    /// The elicitation captures (task 1.1), the decoder's list again: the
    /// reducer names no version's module (`ports R14`).
    const CAPTURES: [(&str, &[u8]); 11] = [
        ("single", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-elicitation-single.log")),
        ("multi", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-elicitation-multi.log")),
        ("two", include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.117.1-elicitation-two.log")),
        ("codex-plan", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-codex-plan.log")),
        ("codex-default", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-codex-default.log")),
        ("late-cancel", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-late-cancel.log")),
        ("late-prompt", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-late-prompt.log")),
        ("two-forms", include_bytes!("../../../tests/fixtures/acp/codex-acp-2.14.0-elicitation-two-forms.log")),
        ("agy-picks", include_bytes!("../../../tests/fixtures/acp/antigravity-1.6.1-question-form-1.log")),
        ("agy-other-alone", include_bytes!("../../../tests/fixtures/acp/antigravity-1.6.1-question-form-2.log")),
        ("agy-pick-and-other", include_bytes!("../../../tests/fixtures/acp/antigravity-1.6.1-question-form-3.log")),
    ];

    /// The capture `elicitation-<name>`.
    fn capture(name: &str) -> &'static [u8] {
        let name = name.strip_prefix("elicitation-").unwrap_or(name);
        CAPTURES
            .iter()
            .find(|(capture, _)| *capture == name)
            .map(|(_, log)| *log)
            .unwrap_or_else(|| panic!("no capture {name}"))
    }

    /// What a replay saw: the questions by the agent's request id, every
    /// change of the agent's own turn in order, and the core's answers to
    /// the agent's requests.
    #[derive(Default)]
    struct Played {
        questions: Vec<(Value, EntryId)>,
        agent_turns: Vec<AgentTurn>,
    }

    impl Played {
        fn entry(&self, id: &Value) -> EntryId {
            self.questions
                .iter()
                .find(|(asked, _)| asked == id)
                .map(|(_, entry)| *entry)
                .unwrap_or_else(|| panic!("no question {id}"))
        }
    }

    /// Plays `log` through the reducer: the client's prompts, sets, cancels
    /// and answers to forms sent as commands (an answer the client gave as
    /// an error is the core's own to give, and is checked as given), the
    /// core's own requests matched by method, and the agent's answers
    /// renumbered to the latest request of that method the core sent.
    /// `after` sees the agent after each line.
    fn play(log: &[u8], mut after: impl FnMut(&Agent, &Value)) -> (Agent, Played) {
        let mut agent = Agent::in_dir("/home/user/scratch");
        agent.spawned();
        let mut played = Played::default();
        let mut methods: Vec<(Value, String)> = Vec::new();
        for line in log.split(|b| *b == b'\n') {
            let (ours, json) = match (line.strip_prefix(b"c>a\t"), line.strip_prefix(b"a>c\t")) {
                (Some(json), _) => (true, json),
                (None, Some(json)) => (false, json),
                (None, None) => continue,
            };
            let captured: Value = brindle_remote_protocol::serde_json::from_slice(json).expect("a JSON line");
            let mut message = captured.clone();
            match (ours, message.get("method").and_then(Value::as_str).map(str::to_owned)) {
                (true, Some(method)) => {
                    match method.as_str() {
                        "session/prompt" => {
                            let text = message["params"]["prompt"][0]["text"].as_str().expect("text");
                            assert_eq!(agent.prompt(text).reply, Some(Ok(())));
                        }
                        "session/set_config_option" => {
                            let set = Command::SetOption {
                                option: message["params"]["configId"].as_str().expect("an id").into(),
                                value: brindle_remote_protocol::client::OptionValue::Choice {
                                    value: message["params"]["value"].as_str().expect("a value").into(),
                                },
                            };
                            assert_eq!(agent.cmd(set).reply, Some(Ok(())));
                        }
                        "session/cancel" => {
                            let sent = agent.sent.len();
                            agent.cmd(Command::Cancel);
                            assert_eq!(agent.sent_since(sent)[0]["method"], json!("session/cancel"));
                        }
                        "initialize" | "session/new" => {}
                        other => panic!("the capture's client sent {other}"),
                    }
                    if let Some(id) = message.get("id") {
                        methods.push((id.clone(), method));
                    }
                }
                (true, None) => {
                    let entry = played.entry(&message["id"]);
                    if message.get("error").is_some() {
                        let answer = agent
                            .sent
                            .iter()
                            .rfind(|sent| sent["id"] == message["id"] && sent.get("method").is_none())
                            .expect("the core answered the request itself");
                        assert_eq!(answer["result"]["action"], json!("cancel"));
                    } else {
                        let reply = match message["result"]["action"].as_str() {
                            Some("accept") => submit(message["result"]["content"].clone()),
                            Some("decline") => Reply::Skip,
                            other => panic!("the capture's client answered {other:?}"),
                        };
                        assert_eq!(agent.cmd(Command::Reply { entry, reply }).reply, Some(Ok(())));
                        // The core sends what the client did.
                        let answer = agent.sent.iter().rfind(|sent| sent["id"] == message["id"]).expect("answered");
                        assert_eq!(*answer, message);
                    }
                }
                (false, Some(method)) => {
                    agent.feed(&message.to_string());
                    if method == "elicitation/create" {
                        played.questions.push((message["id"].clone(), agent.last_question().0));
                    }
                }
                (false, None) => {
                    let method = methods
                        .iter()
                        .find(|(id, _)| *id == message["id"])
                        .map(|(_, method)| method.clone())
                        .expect("a request answered");
                    message["id"] = agent.last(&method)["id"].clone();
                    agent.feed(&message.to_string());
                }
            }
            if played.agent_turns.last().copied().unwrap_or(AgentTurn::Idle) != agent.s.transcript.agent_turn() {
                played.agent_turns.push(agent.s.transcript.agent_turn());
            }
            after(&agent, &captured);
        }
        (agent, played)
    }

    fn sent_count(agent: &Agent, method: &str) -> usize {
        agent.sent_methods().iter().filter(|sent| **sent == method).count()
    }

    fn outcomes(agent: &Agent, played: &Played) -> Vec<Option<QuestionOutcome>> {
        played.questions.iter().map(|(_, entry)| outcome(agent, *entry)).collect()
    }

    fn answered(pairs: &[(&str, FormValue)]) -> Option<QuestionOutcome> {
        Some(QuestionOutcome::Answered {
            values: pairs.iter().map(|(key, value)| ((*key).to_owned(), value.clone())).collect(),
        })
    }

    /// Claude's three forms: one answered, one declined, and one the
    /// user's cancel answered `cancel`, which the agent's later
    /// `$/cancel_request` leaves `Cancelled`. Claude reports no thread
    /// status, so its own turn never runs.
    #[test]
    fn claudes_captured_forms_replay_as_questions_answered_skipped_and_cancelled() {
        let custom = |text: &str| ("question_0_custom", FormValue::Text(text.into()));
        let rows = [
            ("single", answered(&[custom("env_logger, actually")])),
            (
                "multi",
                answered(&[
                    ("question_0", FormValue::Many(vec!["Apples".into(), "Pears".into()])),
                    custom("quinces"),
                ]),
            ),
            ("two", None),
        ];
        for (name, first) in rows {
            let (agent, played) = play(capture(&format!("elicitation-{name}")), |_, _| {});
            let got = outcomes(&agent, &played);
            assert_eq!(got.len(), 3, "{name}");
            if first.is_some() {
                assert_eq!(got[0], first, "{name}");
            } else {
                assert!(matches!(got[0], Some(QuestionOutcome::Answered { .. })), "{name}");
            }
            assert_eq!(got[1..], [Some(QuestionOutcome::Skipped), Some(QuestionOutcome::Cancelled)], "{name}");
            assert_eq!(*agent.turn_state(), TurnState::Ended { stop: StopReason::EndTurn }, "{name}");
            assert!(played.agent_turns.is_empty(), "{name}");
            assert!(agent.s.rpc.waiting().is_empty(), "{name}");
            assert!(agent.notices().iter().all(|notice| !notice.contains("question")), "{name}: {:?}", agent.notices());
        }
    }

    /// Codex's plan-mode forms are answered within their turns.
    #[test]
    fn codexs_captured_plan_forms_replay_as_answered_questions() {
        let (agent, played) = play(capture("elicitation-codex-plan"), |_, _| {});
        let fruit = |value: &str| answered(&[("fruit", FormValue::Text(value.into()))]);
        assert_eq!(outcomes(&agent, &played), [fruit("Apples"), fruit("Figs")]);
        assert!(agent.s.rpc.waiting().is_empty());
    }

    /// Codex's default-mode form outlives its turn: the prompt ends
    /// `end_turn` with the question waiting, and its late answer starts the
    /// agent's own turn.
    #[test]
    fn codexs_captured_default_form_outlives_its_turn() {
        let mut outlived = false;
        let (agent, played) = play(capture("elicitation-codex-default"), |agent, line| {
            if line["result"]["stopReason"] == json!("end_turn") && agent.s.rpc.waiting().len() == 1 {
                assert_eq!(*agent.turn_state(), TurnState::Ended { stop: StopReason::EndTurn });
                outlived = true;
            }
        });
        assert!(outlived);
        let question = |value: &str| answered(&[("question_0", FormValue::Text(value.into()))]);
        assert_eq!(outcomes(&agent, &played), [question("Apples"), question("Figs")]);
        assert_eq!(played.agent_turns, [AgentTurn::Running, AgentTurn::Idle]);
    }

    /// late-cancel: the late answer starts the agent's own turn, the
    /// user's stop sends `session/cancel` with no prompt out, answers the
    /// second form `cancel` (decision 14: a stop answers every waiting
    /// ask), and leaves the turn stopping until `idle`; the next prompt
    /// goes at once.
    #[test]
    fn the_captured_late_cancel_stops_the_agents_own_turn() {
        let (agent, played) = play(capture("elicitation-late-cancel"), |_, _| {});
        assert_eq!(played.agent_turns, [AgentTurn::Running, AgentTurn::Stopping, AgentTurn::Idle]);
        let [first, second] = <[_; 2]>::try_from(outcomes(&agent, &played)).expect("two questions");
        assert!(matches!(first, Some(QuestionOutcome::Answered { .. })));
        assert_eq!(second, Some(QuestionOutcome::Cancelled));
        assert_eq!(sent_count(&agent, "session/prompt"), 2);
        assert_eq!(*agent.turn_state(), TurnState::Ended { stop: StopReason::EndTurn });
    }

    /// late-prompt: a prompt sent during the agent's own turn waits in the
    /// slot and is sent when `idle` ends it; the second form still waits.
    #[test]
    fn the_captured_late_prompt_waits_for_the_agents_own_turn() {
        let mut waited = false;
        let (agent, played) = play(capture("elicitation-late-prompt"), |agent, line| {
            if line["method"] == json!("session/prompt") && agent.s.transcript.agent_turn() == AgentTurn::Running {
                assert!(matches!(agent.slot(), Slot::Waiting { .. }));
                assert_eq!(sent_count(agent, "session/prompt"), 1);
                waited = true;
            }
        });
        assert!(waited);
        assert_eq!(played.agent_turns, [AgentTurn::Running, AgentTurn::Idle]);
        assert_eq!(sent_count(&agent, "session/prompt"), 2);
        assert_eq!(*agent.slot(), Slot::Empty);
        let [first, second] = <[_; 2]>::try_from(outcomes(&agent, &played)).expect("two questions");
        assert!(matches!(first, Some(QuestionOutcome::Answered { .. })));
        assert_eq!(second, None, "the second form still waits");
        assert_eq!(*agent.turn_state(), TurnState::Ended { stop: StopReason::EndTurn });
    }

    /// two-forms: two forms answered late, in reverse order, each start an
    /// agent's own turn of their own.
    #[test]
    fn the_captured_two_late_answers_are_two_spans() {
        let (agent, played) = play(capture("elicitation-two-forms"), |_, _| {});
        assert_eq!(
            played.agent_turns,
            [AgentTurn::Running, AgentTurn::Idle, AgentTurn::Running, AgentTurn::Idle]
        );
        let question = |value: &str| answered(&[("question_0", FormValue::Text(value.into()))]);
        assert_eq!(outcomes(&agent, &played), [question("plums"), question("kale")]);
    }
}
