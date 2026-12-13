//! A question's answer, checked against its form, and the words both sides
//! show for it (OpenSpec change `agents-form-elicitation`, decisions 5 and
//! 9). Pure: the core checks a client's submit with [`check`] before it
//! answers the agent, and Brindle checks its draft with the same function,
//! so a field's problem reads the same on both sides.
//!
//! - [`check`] takes the values as JSON, as `AGENT_REPLY` carries them, and
//!   returns them in Brindle's own [`FormValue`]s, or the first field that
//!   fails with its [`FieldProblem`].
//! - The formats are checked by hand (`email`, `uri`, RFC 3339's `date` and
//!   `date-time`), and a pattern with the `regex` crate, as a search, under
//!   [`MAX_PATTERN_PROGRAM`]. A pattern `regex` can't compile is left
//!   unchecked ([`pattern_check`]); one past [`MAX_FORM_PATTERN`] is past a
//!   bound, and the core declines its form.
//! - [`summary`] is what an answered question shows: each answered field's
//!   label and value, with option titles for choices.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;

use serde_json::{Number, Value};

use crate::{Choice, Field, FieldKind, Form, FormValue, OtherAnswer, QuestionOutcome, TextFormat};

/// The most one typed value of an answer holds, in bytes (decision 6): a
/// text field's or an "Other" answer's. A submit past it is refused, and
/// Brindle's input stops there.
pub const MAX_ANSWER_TEXT: usize = 4 * 1024;

/// The longest pattern a text field may carry, in bytes (decision 6): a
/// form with a longer one is declined.
pub const MAX_FORM_PATTERN: usize = 1024;

/// The most a compiled pattern may take ([`regex::RegexBuilder::size_limit`]):
/// past it, the field is left unchecked, as for a pattern `regex` can't
/// compile.
pub const MAX_PATTERN_PROGRAM: usize = 1024 * 1024;

/// Why a field's value isn't an answer to it (decision 9): a closed set,
/// with its words ([`fmt::Display`]) beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldProblem {
    /// A required field with no answer (or an empty text, or no choice).
    Missing,
    /// Fewer characters than the field's `min_length`.
    TooShort { min: u32 },
    /// More characters than the field's `max_length`, or past
    /// [`MAX_ANSWER_TEXT`]'s bytes.
    TooLong { max: u32 },
    /// A text field's (or an "Other" answer's) value that isn't a string.
    NotText,
    NotANumber,
    NotAnInteger,
    NotABoolean,
    Below { min: Number },
    Above { max: Number },
    NotEmail,
    NotUri,
    NotDate,
    NotDateTime,
    NoPatternMatch,
    /// A select's value that isn't one of its choices, or repeats one.
    NotAChoice,
    TooFewChoices { min: u32 },
    TooManyChoices { max: u32 },
    /// A key the form doesn't hold.
    UnknownField,
}

impl fmt::Display for FieldProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("is required"),
            Self::TooShort { min } => write!(f, "needs at least {min} {}", plural(*min, "character")),
            Self::TooLong { max } => write!(f, "takes at most {max} {}", plural(*max, "character")),
            Self::NotText => f.write_str("takes text"),
            Self::NotANumber => f.write_str("takes a number"),
            Self::NotAnInteger => f.write_str("takes a whole number"),
            Self::NotABoolean => f.write_str("takes yes or no"),
            Self::Below { min } => write!(f, "must be at least {min}"),
            Self::Above { max } => write!(f, "must be at most {max}"),
            Self::NotEmail => f.write_str("isn't an email address"),
            Self::NotUri => f.write_str("isn't a URI"),
            Self::NotDate => f.write_str("isn't a date (YYYY-MM-DD)"),
            Self::NotDateTime => f.write_str("isn't a date and time (YYYY-MM-DDThh:mm:ssZ)"),
            Self::NoPatternMatch => f.write_str("doesn't match the form's pattern"),
            Self::NotAChoice => f.write_str("isn't one of its choices"),
            Self::TooFewChoices { min } => write!(f, "needs at least {min} {}", plural(*min, "choice")),
            Self::TooManyChoices { max } => write!(f, "takes at most {max} {}", plural(*max, "choice")),
            Self::UnknownField => f.write_str("isn't a field of the question"),
        }
    }
}

fn plural(count: u32, word: &str) -> String {
    if count == 1 { word.to_owned() } else { format!("{word}s") }
}

/// What can be done with a text field's pattern.
#[derive(Debug, Clone)]
pub enum PatternCheck {
    /// Compiled: an answer must match it somewhere (a search, as JSON
    /// Schema's `pattern` is; `^…$` in the pattern anchors it).
    Checked(regex::Regex),
    /// `regex` can't compile it (lookaround, backreferences) or it passes
    /// [`MAX_PATTERN_PROGRAM`]: the field is left unchecked, with a notice.
    Unchecked,
    /// Longer than [`MAX_FORM_PATTERN`]: the form is declined.
    TooLong,
}

/// How `pattern` is checked.
pub fn pattern_check(pattern: &str) -> PatternCheck {
    if pattern.len() > MAX_FORM_PATTERN {
        return PatternCheck::TooLong;
    }
    match regex::RegexBuilder::new(pattern)
        .size_limit(MAX_PATTERN_PROGRAM)
        .dfa_size_limit(MAX_PATTERN_PROGRAM)
        .build()
    {
        Ok(compiled) => PatternCheck::Checked(compiled),
        Err(_) => PatternCheck::Unchecked,
    }
}

/// The values a submit sends, checked against `form` (decision 5): every
/// required field answered, each value of its field's kind and within its
/// bounds, formats, pattern and choices, a typed value within
/// [`MAX_ANSWER_TEXT`], and no key the form doesn't hold. A select's
/// "Other" answer goes under its own key: alone for a single-select, beside
/// the choices for a multi-select, where it counts as one more choice. An
/// optional multi-select with nothing chosen is left out. The first
/// failing field (in the form's order, then an unknown key) is the error.
pub fn check(
    form: &Form,
    values: &BTreeMap<String, Value>,
) -> Result<BTreeMap<String, FormValue>, (String, FieldProblem)> {
    let mut checked = BTreeMap::new();
    for field in &form.fields {
        check_field(field, values, &mut checked)?;
    }
    if let Some(unknown) = values.keys().find(|key| !form_holds(form, key)) {
        return Err((unknown.clone(), FieldProblem::UnknownField));
    }
    Ok(checked)
}

/// `field`'s answer and its "Other" answer from `values`, checked into
/// `checked`.
fn check_field(
    field: &Field,
    values: &BTreeMap<String, Value>,
    checked: &mut BTreeMap<String, FormValue>,
) -> Result<(), (String, FieldProblem)> {
    let own = values.get(&field.key);
    let at = |problem| (field.key.clone(), problem);
    let other = match other_of(field) {
        Some(other) => match values.get(&other.key) {
            Some(value) => {
                let text = answer_text(value).map_err(|problem| (other.key.clone(), problem))?;
                // An empty "Other" box is no answer.
                (!text.is_empty()).then(|| (other.key.clone(), text.to_owned()))
            }
            None => None,
        },
        None => None,
    };
    match &field.kind {
        // A single-select's custom text alone is the answer; beside a pick
        // it is a note on the pick (the user's "a note beside a pick").
        FieldKind::Single { choices, .. } => match (own, other) {
            (Some(value), note) => {
                checked.insert(field.key.clone(), single(choices, value).map_err(at)?);
                if let Some((key, text)) = note {
                    checked.insert(key, FormValue::Text(text));
                }
            }
            (None, Some((key, text))) => {
                checked.insert(key, FormValue::Text(text));
            }
            (None, None) if field.required => return Err(at(FieldProblem::Missing)),
            (None, None) => {}
        },
        FieldKind::Multi {
            choices,
            min_items,
            max_items,
            ..
        } => {
            let picks = match own {
                Some(value) => picks(choices, value).map_err(at)?,
                None => Vec::new(),
            };
            let count = picks.len() + usize::from(other.is_some());
            if count == 0 {
                return if field.required { Err(at(FieldProblem::Missing)) } else { Ok(()) };
            }
            counted(count, *min_items, *max_items).map_err(at)?;
            if own.is_some() {
                checked.insert(field.key.clone(), FormValue::Many(picks));
            }
            if let Some((key, text)) = other {
                checked.insert(key, FormValue::Text(text));
            }
        }
        FieldKind::Text { .. }
        | FieldKind::Number { .. }
        | FieldKind::Integer { .. }
        | FieldKind::Boolean { .. } => match own {
            // An empty required text is no answer.
            Some(Value::String(text))
                if text.is_empty() && field.required && matches!(field.kind, FieldKind::Text { .. }) =>
            {
                return Err(at(FieldProblem::Missing));
            }
            Some(value) => {
                checked.insert(field.key.clone(), check_value(field, value).map_err(at)?);
            }
            None if field.required => return Err(at(FieldProblem::Missing)),
            None => {}
        },
    }
    Ok(())
}

/// Whether `key` is one of `form`'s fields or "Other" answers.
fn form_holds(form: &Form, key: &str) -> bool {
    form.fields
        .iter()
        .any(|field| field.key == key || other_of(field).is_some_and(|other| other.key == key))
}

/// A select's "Other" answer; none for any other kind.
fn other_of(field: &Field) -> Option<&OtherAnswer> {
    match &field.kind {
        FieldKind::Single { other, .. } | FieldKind::Multi { other, .. } => other.as_ref(),
        FieldKind::Text { .. }
        | FieldKind::Number { .. }
        | FieldKind::Integer { .. }
        | FieldKind::Boolean { .. } => None,
    }
}

/// `value` as an answer to `field` itself (its "Other" answer aside): of
/// the field's kind, within its bounds, formats, pattern and choices. The
/// reducer checks a default with it too.
pub fn check_value(field: &Field, value: &Value) -> Result<FormValue, FieldProblem> {
    match &field.kind {
        FieldKind::Text {
            format,
            min_length,
            max_length,
            pattern,
            ..
        } => {
            let text = answer_text(value)?;
            let chars = text.chars().count();
            if let Some(min) = min_length
                && chars < *min as usize
            {
                return Err(FieldProblem::TooShort { min: *min });
            }
            if let Some(max) = max_length
                && chars > *max as usize
            {
                return Err(FieldProblem::TooLong { max: *max });
            }
            if let Some(format) = format {
                formatted(*format, text)?;
            }
            if let Some(pattern) = pattern
                && let PatternCheck::Checked(compiled) = pattern_check(pattern)
                && !compiled.is_match(text)
            {
                return Err(FieldProblem::NoPatternMatch);
            }
            Ok(FormValue::Text(text.to_owned()))
        }
        FieldKind::Number { minimum, maximum, .. } => {
            let Value::Number(number) = value else {
                return Err(FieldProblem::NotANumber);
            };
            if let Some(min) = minimum
                && compare(number, min) == Some(Ordering::Less)
            {
                return Err(FieldProblem::Below { min: min.clone() });
            }
            if let Some(max) = maximum
                && compare(number, max) == Some(Ordering::Greater)
            {
                return Err(FieldProblem::Above { max: max.clone() });
            }
            Ok(FormValue::Number(number.clone()))
        }
        FieldKind::Integer { minimum, maximum, .. } => {
            let Some(integer) = value.as_i64() else {
                return Err(FieldProblem::NotAnInteger);
            };
            if let Some(min) = minimum
                && integer < *min
            {
                return Err(FieldProblem::Below { min: Number::from(*min) });
            }
            if let Some(max) = maximum
                && integer > *max
            {
                return Err(FieldProblem::Above { max: Number::from(*max) });
            }
            Ok(FormValue::Integer(integer))
        }
        FieldKind::Boolean { .. } => value.as_bool().map(FormValue::Boolean).ok_or(FieldProblem::NotABoolean),
        FieldKind::Single { choices, .. } => single(choices, value),
        FieldKind::Multi {
            choices,
            min_items,
            max_items,
            ..
        } => {
            let picks = picks(choices, value)?;
            counted(picks.len(), *min_items, *max_items)?;
            Ok(FormValue::Many(picks))
        }
    }
}

/// A typed value: a string within [`MAX_ANSWER_TEXT`].
fn answer_text(value: &Value) -> Result<&str, FieldProblem> {
    let Value::String(text) = value else {
        return Err(FieldProblem::NotText);
    };
    if text.len() > MAX_ANSWER_TEXT {
        return Err(FieldProblem::TooLong {
            max: MAX_ANSWER_TEXT as u32,
        });
    }
    Ok(text)
}

/// A single-select's value: one of its choices.
fn single(choices: &[Choice], value: &Value) -> Result<FormValue, FieldProblem> {
    match value {
        Value::String(text) if choices.iter().any(|choice| choice.value == *text) => {
            Ok(FormValue::Text(text.clone()))
        }
        Value::String(_) | Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
            Err(FieldProblem::NotAChoice)
        }
    }
}

/// A multi-select's values, as sent: an array of its choices, none twice.
fn picks(choices: &[Choice], value: &Value) -> Result<Vec<String>, FieldProblem> {
    let Value::Array(items) = value else {
        return Err(FieldProblem::NotAChoice);
    };
    let mut picks: Vec<String> = Vec::with_capacity(items.len().min(choices.len()));
    for item in items {
        match item {
            Value::String(text)
                if choices.iter().any(|choice| choice.value == *text) && !picks.contains(text) =>
            {
                picks.push(text.clone());
            }
            Value::String(_) | Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
                return Err(FieldProblem::NotAChoice);
            }
        }
    }
    Ok(picks)
}

/// `count` choices within a multi-select's item bounds.
fn counted(count: usize, min: Option<u32>, max: Option<u32>) -> Result<(), FieldProblem> {
    if let Some(min) = min
        && count < min as usize
    {
        return Err(FieldProblem::TooFewChoices { min });
    }
    if let Some(max) = max
        && count > max as usize
    {
        return Err(FieldProblem::TooManyChoices { max });
    }
    Ok(())
}

/// Two JSON numbers compared exactly when both are integers, else as
/// floats.
fn compare(a: &Number, b: &Number) -> Option<Ordering> {
    if let (Some(a), Some(b)) = (a.as_i64(), b.as_i64()) {
        return Some(a.cmp(&b));
    }
    if let (Some(a), Some(b)) = (a.as_u64(), b.as_u64()) {
        return Some(a.cmp(&b));
    }
    // A negative integer and one past `i64::MAX`.
    if a.as_i64().is_some_and(|a| a < 0) && b.as_u64().is_some() {
        return Some(Ordering::Less);
    }
    if a.as_u64().is_some() && b.as_i64().is_some_and(|b| b < 0) {
        return Some(Ordering::Greater);
    }
    a.as_f64()?.partial_cmp(&b.as_f64()?)
}

fn formatted(format: TextFormat, text: &str) -> Result<(), FieldProblem> {
    let (valid, problem) = match format {
        TextFormat::Email => (is_email(text), FieldProblem::NotEmail),
        TextFormat::Uri => (is_uri(text), FieldProblem::NotUri),
        TextFormat::Date => (full_date(text.as_bytes()), FieldProblem::NotDate),
        TextFormat::DateTime => (date_time(text.as_bytes()), FieldProblem::NotDateTime),
    };
    if valid { Ok(()) } else { Err(problem) }
}

fn spaced(text: &str) -> bool {
    text.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// One `@` between a non-empty local part and a domain of non-empty
/// labels, with no whitespace or control character.
fn is_email(text: &str) -> bool {
    if spaced(text) {
        return false;
    }
    let mut parts = text.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty() && !domain.is_empty() && domain.split('.').all(|label| !label.is_empty())
}

/// An RFC 3986 scheme (a letter, then letters, digits, `+`, `-` or `.`),
/// a `:`, and no whitespace or control character.
fn is_uri(text: &str) -> bool {
    if spaced(text) {
        return false;
    }
    let Some((scheme, _)) = text.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// The number the ASCII digits `bytes` spell; none for anything else.
fn digits(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(bytes.iter().fold(0, |n, digit| n * 10 + u32::from(digit - b'0')))
}

fn days_in(year: u32, month: u32) -> u32 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// RFC 3339's `full-date`: `YYYY-MM-DD`, with the month's real last day.
fn full_date(bytes: &[u8]) -> bool {
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let (Some(year), Some(month), Some(day)) = (digits(&bytes[..4]), digits(&bytes[5..7]), digits(&bytes[8..])) else {
        return false;
    };
    (1..=12).contains(&month) && (1..=days_in(year, month)).contains(&day)
}

/// `hh:mm` with the hour at most 23 and the minute at most 59.
fn hours_minutes(bytes: &[u8]) -> bool {
    bytes.len() == 5
        && bytes[2] == b':'
        && digits(&bytes[..2]).is_some_and(|hour| hour <= 23)
        && digits(&bytes[3..]).is_some_and(|minute| minute <= 59)
}

/// RFC 3339's `date-time`: a full date, `T`, `hh:mm:ss` (a leap second
/// allowed), an optional fraction, and `Z` or an offset `±hh:mm`.
fn date_time(bytes: &[u8]) -> bool {
    if bytes.len() < 20 || !full_date(&bytes[..10]) || !matches!(bytes[10], b'T' | b't') {
        return false;
    }
    if !hours_minutes(&bytes[11..16]) || bytes[16] != b':' || !digits(&bytes[17..19]).is_some_and(|second| second <= 60) {
        return false;
    }
    let mut rest = &bytes[19..];
    if let Some(fraction) = rest.strip_prefix(b".") {
        let count = fraction.iter().take_while(|byte| byte.is_ascii_digit()).count();
        if count == 0 {
            return false;
        }
        rest = &fraction[count..];
    }
    match rest {
        [b'Z' | b'z'] => true,
        [b'+' | b'-', offset @ ..] => hours_minutes(offset),
        _ => false,
    }
}

/// What an answered or ended question shows (decision 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Summary {
    /// Each answered field's label and value, in the form's order: a
    /// choice by its title, a multi-select's titles joined by `, ` (its
    /// "Other" answer last), a single-select's pick with its note as
    /// `Postgres (note: only for tests)`, typed text whole, a boolean as
    /// `Yes` or `No`, and a secret field's answer as `answered, hidden`.
    Values(Vec<(String, String)>),
    Skipped,
    Cancelled,
    NoLongerNeeded,
}

/// What a secret field's answer reads as in a summary (decision 15).
pub const HIDDEN: &str = "answered, hidden";

/// `values`, checked against `form`, as the log records them: each secret
/// field's answer and "Other" answer [`FormValue::Hidden`] (decision 15),
/// every other value whole.
pub fn recorded(form: &Form, mut values: BTreeMap<String, FormValue>) -> BTreeMap<String, FormValue> {
    for field in form.fields.iter().filter(|field| field.secret) {
        let other = other_of(field).map(|other| other.key.as_str());
        for key in std::iter::once(field.key.as_str()).chain(other) {
            if let Some(value) = values.get_mut(key) {
                *value = FormValue::Hidden;
            }
        }
    }
    values
}

/// The summary of `form` ended with `outcome`.
pub fn summary(form: &Form, outcome: &QuestionOutcome) -> Summary {
    let values = match outcome {
        QuestionOutcome::Answered { values } => values,
        QuestionOutcome::Skipped => return Summary::Skipped,
        QuestionOutcome::Cancelled => return Summary::Cancelled,
        QuestionOutcome::Withdrawn => return Summary::NoLongerNeeded,
    };
    let lines = form
        .fields
        .iter()
        .filter_map(|field| {
            let own = values.get(&field.key);
            let other = other_of(field).and_then(|other| values.get(&other.key));
            if own == Some(&FormValue::Hidden) || other == Some(&FormValue::Hidden) {
                return Some((field.label().to_owned(), HIDDEN.to_owned()));
            }
            let single = matches!(field.kind, FieldKind::Single { .. });
            let line = if let (true, Some(value), Some(note)) = (single, own, other) {
                // A single-select's pick with a note.
                format!("{} (note: {})", shown(field, value), plain(note))
            } else {
                let parts: Vec<String> =
                    own.map(|value| shown(field, value)).into_iter().chain(other.map(plain)).collect();
                if parts.is_empty() {
                    return None;
                }
                parts.join(", ")
            };
            Some((field.label().to_owned(), line))
        })
        .collect();
    Summary::Values(lines)
}

/// A value of `field` as it reads: choices by their titles.
fn shown(field: &Field, value: &FormValue) -> String {
    let title = |choices: &[Choice], value: &str| {
        choices
            .iter()
            .find(|choice| choice.value == value)
            .map_or_else(|| value.to_owned(), |choice| choice.title.clone())
    };
    match (&field.kind, value) {
        (FieldKind::Single { choices, .. }, FormValue::Text(text)) => title(choices, text),
        (FieldKind::Multi { choices, .. }, FormValue::Many(picks)) => picks
            .iter()
            .map(|pick| title(choices, pick))
            .collect::<Vec<_>>()
            .join(", "),
        (
            FieldKind::Single { .. }
            | FieldKind::Multi { .. }
            | FieldKind::Text { .. }
            | FieldKind::Number { .. }
            | FieldKind::Integer { .. }
            | FieldKind::Boolean { .. },
            _,
        ) => plain(value),
    }
}

/// A value as it reads with no field to name its choices.
fn plain(value: &FormValue) -> String {
    match value {
        FormValue::Text(text) => text.clone(),
        FormValue::Number(number) => number.to_string(),
        FormValue::Integer(integer) => integer.to_string(),
        FormValue::Boolean(true) => "Yes".to_owned(),
        FormValue::Boolean(false) => "No".to_owned(),
        FormValue::Many(values) => values.join(", "),
        FormValue::Hidden => HIDDEN.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn field(key: &str, required: bool, kind: FieldKind) -> Field {
        Field {
            key: key.into(),
            title: None,
            description: None,
            required,
            secret: false,
            kind,
        }
    }

    fn text_kind() -> FieldKind {
        FieldKind::Text {
            format: None,
            min_length: None,
            max_length: None,
            pattern: None,
            default: None,
        }
    }

    fn text_with(format: Option<TextFormat>, pattern: Option<&str>) -> FieldKind {
        FieldKind::Text {
            format,
            min_length: None,
            max_length: None,
            pattern: pattern.map(Into::into),
            default: None,
        }
    }

    fn choice(value: &str, title: &str) -> Choice {
        Choice {
            value: value.into(),
            title: title.into(),
            description: None,
            preview: None,
        }
    }

    fn other(key: &str) -> Option<OtherAnswer> {
        Some(OtherAnswer {
            key: key.into(),
            title: "Other".into(),
            description: None,
        })
    }

    fn single_kind(other_key: Option<&str>) -> FieldKind {
        FieldKind::Single {
            choices: vec![choice("pg", "PostgreSQL"), choice("lite", "SQLite")],
            default: None,
            other: other_key.and_then(other),
        }
    }

    fn multi_kind(min: Option<u32>, max: Option<u32>, other_key: Option<&str>) -> FieldKind {
        FieldKind::Multi {
            choices: vec![choice("a", "Alpha"), choice("b", "Beta"), choice("c", "Gamma")],
            min_items: min,
            max_items: max,
            default: Vec::new(),
            other: other_key.and_then(other),
        }
    }

    fn form(fields: Vec<Field>) -> Form {
        Form {
            title: None,
            description: None,
            fields,
        }
    }

    fn values(value: Value) -> BTreeMap<String, Value> {
        match value {
            Value::Object(map) => map.into_iter().collect(),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
                panic!("not an object")
            }
        }
    }

    /// One field's check of `value`.
    fn one(kind: FieldKind, value: Value) -> Result<FormValue, FieldProblem> {
        check_value(&field("f", false, kind), &value)
    }

    #[test]
    fn a_text_field_checks_its_type_and_lengths_in_characters() {
        let bounded = FieldKind::Text {
            format: None,
            min_length: Some(2),
            max_length: Some(3),
            pattern: None,
            default: None,
        };
        assert_eq!(one(bounded.clone(), json!("ab")), Ok(FormValue::Text("ab".into())));
        // Three characters, nine bytes.
        assert_eq!(one(bounded.clone(), json!("€€€")), Ok(FormValue::Text("€€€".into())));
        assert_eq!(one(bounded.clone(), json!("a")), Err(FieldProblem::TooShort { min: 2 }));
        assert_eq!(one(bounded.clone(), json!("abcd")), Err(FieldProblem::TooLong { max: 3 }));
        assert_eq!(one(bounded, json!(3)), Err(FieldProblem::NotText));
        assert_eq!(one(text_kind(), json!(null)), Err(FieldProblem::NotText));
    }

    #[test]
    fn a_text_answer_past_the_answer_bound_is_refused() {
        let at = "x".repeat(MAX_ANSWER_TEXT);
        assert_eq!(one(text_kind(), json!(at)), Ok(FormValue::Text(at.clone())));
        assert_eq!(
            one(text_kind(), json!(format!("{at}x"))),
            Err(FieldProblem::TooLong { max: MAX_ANSWER_TEXT as u32 })
        );
        // So is an "Other" answer.
        let form = form(vec![field("q", true, single_kind(Some("q_custom")))]);
        assert_eq!(
            check(&form, &values(json!({"q_custom": format!("{at}x")}))),
            Err(("q_custom".into(), FieldProblem::TooLong { max: MAX_ANSWER_TEXT as u32 }))
        );
    }

    #[test]
    fn email_and_uri_formats() {
        let email = || text_with(Some(TextFormat::Email), None);
        for good in ["ada@example.com", "a@b", "a.b+c@x.y.z"] {
            assert!(one(email(), json!(good)).is_ok(), "{good}");
        }
        for bad in ["", "ada", "@example.com", "ada@", "a@b@c", "a b@c", "a@b..c", "a@.b", "a@b.", "a\t@b"] {
            assert_eq!(one(email(), json!(bad)), Err(FieldProblem::NotEmail), "{bad}");
        }
        let uri = || text_with(Some(TextFormat::Uri), None);
        for good in ["https://example.com/a?b", "mailto:ada@example.com", "urn:isbn:0451450523", "a+b-c.d:"] {
            assert!(one(uri(), json!(good)).is_ok(), "{good}");
        }
        for bad in ["", "example.com", "://x", "1http://x", "ht tp://x", "https://x y", "h_t:x", "https://x\n"] {
            assert_eq!(one(uri(), json!(bad)), Err(FieldProblem::NotUri), "{bad}");
        }
    }

    #[test]
    fn dates_have_the_months_real_last_day() {
        let date = || text_with(Some(TextFormat::Date), None);
        for good in ["2024-02-29", "2000-02-29", "2026-12-31", "2026-04-30", "0001-01-01"] {
            assert!(one(date(), json!(good)).is_ok(), "{good}");
        }
        for bad in [
            "2026-02-30", "2026-02-29", "1900-02-29", "2026-04-31", "2026-13-01", "2026-00-10", "2026-01-00",
            "2026-1-01", "26-01-01", "2026/01/01", "2026-01-01T00:00:00Z", "２０２６-01-01", "",
        ] {
            assert_eq!(one(date(), json!(bad)), Err(FieldProblem::NotDate), "{bad}");
        }
    }

    #[test]
    fn date_times_take_z_or_an_offset_and_a_fraction() {
        let date_time = || text_with(Some(TextFormat::DateTime), None);
        for good in [
            "2026-12-12T09:30:00Z",
            "2026-12-12T09:30:00+01:00",
            "2026-12-12T23:59:60-05:30",
            "2026-12-12T09:30:00.123456Z",
            "2026-12-12t09:30:00z",
            "2024-02-29T00:00:00+00:00",
        ] {
            assert!(one(date_time(), json!(good)).is_ok(), "{good}");
        }
        for bad in [
            "2026-12-12",
            "2026-12-12 09:30:00Z",
            "2026-12-12T09:30Z",
            "2026-12-12T09:30:00",
            "2026-12-12T24:00:00Z",
            "2026-12-12T09:60:00Z",
            "2026-12-12T09:30:61Z",
            "2026-12-12T09:30:00.Z",
            "2026-12-12T09:30:00+0100",
            "2026-12-12T09:30:00+24:00",
            "2026-02-30T09:30:00Z",
            "2026-12-12T09:30:00ZZ",
        ] {
            assert_eq!(one(date_time(), json!(bad)), Err(FieldProblem::NotDateTime), "{bad}");
        }
    }

    #[test]
    fn a_pattern_is_a_search_unless_it_anchors_itself() {
        let unanchored = || text_with(None, Some("[0-9]+"));
        assert!(one(unanchored(), json!("abc123def")).is_ok());
        assert_eq!(one(unanchored(), json!("abc")), Err(FieldProblem::NoPatternMatch));
        let anchored = || text_with(None, Some("^[a-z_][a-z0-9_]*$"));
        assert!(one(anchored(), json!("my_name2")).is_ok());
        assert_eq!(one(anchored(), json!("9lives")), Err(FieldProblem::NoPatternMatch));
        assert_eq!(one(anchored(), json!("ok but spaced")), Err(FieldProblem::NoPatternMatch));
    }

    #[test]
    fn a_pattern_regex_cant_compile_is_left_unchecked() {
        for pattern in ["^(?!admin).*$", "(a)\\1", "(?<=x)y", "[unclosed"] {
            assert!(matches!(pattern_check(pattern), PatternCheck::Unchecked), "{pattern}");
            assert_eq!(
                one(text_with(None, Some(pattern)), json!("admin")),
                Ok(FormValue::Text("admin".into())),
                "{pattern}"
            );
        }
        // Past the program's size limit.
        assert!(matches!(pattern_check("\\w{1000}\\w{1000}\\w{1000}"), PatternCheck::Unchecked));
        assert!(matches!(pattern_check("^a+$"), PatternCheck::Checked(_)));
    }

    #[test]
    fn a_pattern_past_its_bound_declines_the_form() {
        let at = "a".repeat(MAX_FORM_PATTERN);
        assert!(matches!(pattern_check(&at), PatternCheck::Checked(_)));
        assert!(matches!(pattern_check(&format!("{at}a")), PatternCheck::TooLong));
    }

    #[test]
    fn numbers_check_their_bounds_and_come_back_as_sent() {
        let kind = || FieldKind::Number {
            minimum: Some(Number::from(-1)),
            maximum: Number::from_f64(2.5),
            default: None,
        };
        for sent in [json!(-1), json!(0), json!(2.5), json!(1.25), json!(2)] {
            let Value::Number(number) = sent.clone() else { unreachable!() };
            assert_eq!(one(kind(), sent), Ok(FormValue::Number(number)));
        }
        assert_eq!(one(kind(), json!(-1.5)), Err(FieldProblem::Below { min: Number::from(-1) }));
        assert_eq!(
            one(kind(), json!(3)),
            Err(FieldProblem::Above { max: Number::from_f64(2.5).unwrap() })
        );
        assert_eq!(one(kind(), json!("1")), Err(FieldProblem::NotANumber));
        // Integers past i64 compare exactly.
        let huge = FieldKind::Number {
            minimum: Some(Number::from(u64::MAX - 1)),
            maximum: None,
            default: None,
        };
        assert!(one(huge.clone(), json!(u64::MAX)).is_ok());
        assert!(one(huge, json!(-5)).is_err());
        assert_eq!(compare(&Number::from(u64::MAX), &Number::from(-1)), Some(Ordering::Greater));
    }

    #[test]
    fn integers_check_their_type_and_bounds() {
        let kind = || FieldKind::Integer {
            minimum: Some(1),
            maximum: Some(10),
            default: None,
        };
        assert_eq!(one(kind(), json!(1)), Ok(FormValue::Integer(1)));
        assert_eq!(one(kind(), json!(10)), Ok(FormValue::Integer(10)));
        assert_eq!(one(kind(), json!(0)), Err(FieldProblem::Below { min: Number::from(1) }));
        assert_eq!(one(kind(), json!(11)), Err(FieldProblem::Above { max: Number::from(10) }));
        for bad in [json!(2.5), json!(3.0), json!("3"), json!(u64::MAX), json!(true)] {
            assert_eq!(one(kind(), bad.clone()), Err(FieldProblem::NotAnInteger), "{bad}");
        }
    }

    #[test]
    fn booleans_take_true_or_false() {
        let kind = || FieldKind::Boolean { default: None };
        assert_eq!(one(kind(), json!(false)), Ok(FormValue::Boolean(false)));
        assert_eq!(one(kind(), json!("true")), Err(FieldProblem::NotABoolean));
    }

    #[test]
    fn selects_take_their_choices_only() {
        assert_eq!(one(single_kind(None), json!("pg")), Ok(FormValue::Text("pg".into())));
        for bad in [json!("PostgreSQL"), json!(["pg"]), json!(1)] {
            assert_eq!(one(single_kind(None), bad.clone()), Err(FieldProblem::NotAChoice), "{bad}");
        }
        let multi = || multi_kind(Some(1), Some(2), None);
        assert_eq!(one(multi(), json!(["b", "a"])), Ok(FormValue::Many(vec!["b".into(), "a".into()])));
        assert_eq!(one(multi(), json!([])), Err(FieldProblem::TooFewChoices { min: 1 }));
        assert_eq!(one(multi(), json!(["a", "b", "c"])), Err(FieldProblem::TooManyChoices { max: 2 }));
        for bad in [json!(["a", "a"]), json!(["z"]), json!("a"), json!([1])] {
            assert_eq!(one(multi(), bad.clone()), Err(FieldProblem::NotAChoice), "{bad}");
        }
    }

    #[test]
    fn a_required_field_missing_is_named() {
        let form = form(vec![
            field("name", true, text_kind()),
            field("age", false, FieldKind::Integer { minimum: None, maximum: None, default: None }),
            field("db", true, single_kind(None)),
            field("tags", true, multi_kind(None, None, None)),
        ]);
        let all = json!({"name": "Ada", "age": 36, "db": "pg", "tags": ["a"]});
        assert_eq!(
            check(&form, &values(all)),
            Ok(BTreeMap::from([
                ("name".into(), FormValue::Text("Ada".into())),
                ("age".into(), FormValue::Integer(36)),
                ("db".into(), FormValue::Text("pg".into())),
                ("tags".into(), FormValue::Many(vec!["a".into()])),
            ]))
        );
        let rows = [
            (json!({"db": "pg", "tags": ["a"]}), "name"),
            (json!({"name": "", "db": "pg", "tags": ["a"]}), "name"),
            (json!({"name": "Ada", "tags": ["a"]}), "db"),
            (json!({"name": "Ada", "db": "pg"}), "tags"),
            (json!({"name": "Ada", "db": "pg", "tags": []}), "tags"),
        ];
        for (sent, missing) in rows {
            assert_eq!(check(&form, &values(sent.clone())), Err((missing.into(), FieldProblem::Missing)), "{sent}");
        }
        // The first failing field in the form's order is named.
        assert_eq!(check(&form, &values(json!({}))), Err(("name".into(), FieldProblem::Missing)));
        // An optional field left out is left out.
        assert!(check(&form, &values(json!({"name": "Ada", "db": "pg", "tags": ["a"]}))).is_ok());
    }

    #[test]
    fn an_unknown_key_is_refused() {
        let form = form(vec![field("name", false, text_kind())]);
        assert_eq!(
            check(&form, &values(json!({"name": "Ada", "colour": "red"}))),
            Err(("colour".into(), FieldProblem::UnknownField))
        );
        assert_eq!(
            check(&form, &values(json!({"name_custom": "x"}))),
            Err(("name_custom".into(), FieldProblem::UnknownField))
        );
    }

    #[test]
    fn a_single_selects_other_answer_goes_alone_or_as_a_note_beside_a_pick() {
        let form = form(vec![field("question_0", true, single_kind(Some("question_0_custom")))]);
        assert_eq!(
            check(&form, &values(json!({"question_0_custom": "Redis"}))),
            Ok(BTreeMap::from([("question_0_custom".into(), FormValue::Text("Redis".into()))]))
        );
        // Beside a pick, it is a note on the pick, sent under both keys.
        assert_eq!(
            check(&form, &values(json!({"question_0": "pg", "question_0_custom": "only for tests"}))),
            Ok(BTreeMap::from([
                ("question_0".into(), FormValue::Text("pg".into())),
                ("question_0_custom".into(), FormValue::Text("only for tests".into())),
            ]))
        );
        assert_eq!(
            check(&form, &values(json!({"question_0": "nope", "question_0_custom": "x"}))),
            Err(("question_0".into(), FieldProblem::NotAChoice))
        );
        // An empty "Other" box is no answer.
        assert_eq!(
            check(&form, &values(json!({"question_0_custom": ""}))),
            Err(("question_0".into(), FieldProblem::Missing))
        );
        assert_eq!(
            check(&form, &values(json!({"question_0": "pg", "question_0_custom": ""}))),
            Ok(BTreeMap::from([("question_0".into(), FormValue::Text("pg".into()))]))
        );
        assert_eq!(
            check(&form, &values(json!({"question_0_custom": 3}))),
            Err(("question_0_custom".into(), FieldProblem::NotText))
        );
    }

    #[test]
    fn a_multi_selects_other_answer_goes_beside_its_picks_and_counts() {
        let form = form(vec![field("q", true, multi_kind(Some(2), Some(2), Some("q_custom")))]);
        assert_eq!(
            check(&form, &values(json!({"q": ["a"], "q_custom": "Delta"}))),
            Ok(BTreeMap::from([
                ("q".into(), FormValue::Many(vec!["a".into()])),
                ("q_custom".into(), FormValue::Text("Delta".into())),
            ]))
        );
        assert_eq!(
            check(&form, &values(json!({"q": ["a", "b"], "q_custom": "Delta"}))),
            Err(("q".into(), FieldProblem::TooManyChoices { max: 2 }))
        );
        assert_eq!(
            check(&form, &values(json!({"q_custom": "Delta"}))),
            Err(("q".into(), FieldProblem::TooFewChoices { min: 2 }))
        );
        let loose = Form {
            fields: vec![field("q", false, multi_kind(None, None, Some("q_custom")))],
            ..Form::default()
        };
        assert_eq!(
            check(&loose, &values(json!({"q_custom": "Delta"}))),
            Ok(BTreeMap::from([("q_custom".into(), FormValue::Text("Delta".into()))]))
        );
        // Nothing chosen in an optional multi-select is left out.
        assert_eq!(check(&loose, &values(json!({"q": []}))), Ok(BTreeMap::new()));
    }

    #[test]
    fn each_problem_has_its_words() {
        let rows = [
            (FieldProblem::Missing, "is required"),
            (FieldProblem::TooShort { min: 1 }, "needs at least 1 character"),
            (FieldProblem::TooShort { min: 3 }, "needs at least 3 characters"),
            (FieldProblem::TooLong { max: 10 }, "takes at most 10 characters"),
            (FieldProblem::NotText, "takes text"),
            (FieldProblem::NotANumber, "takes a number"),
            (FieldProblem::NotAnInteger, "takes a whole number"),
            (FieldProblem::NotABoolean, "takes yes or no"),
            (FieldProblem::Below { min: Number::from(1) }, "must be at least 1"),
            (FieldProblem::Above { max: Number::from_f64(2.5).unwrap() }, "must be at most 2.5"),
            (FieldProblem::NotEmail, "isn't an email address"),
            (FieldProblem::NotUri, "isn't a URI"),
            (FieldProblem::NotDate, "isn't a date (YYYY-MM-DD)"),
            (FieldProblem::NotDateTime, "isn't a date and time (YYYY-MM-DDThh:mm:ssZ)"),
            (FieldProblem::NoPatternMatch, "doesn't match the form's pattern"),
            (FieldProblem::NotAChoice, "isn't one of its choices"),
            (FieldProblem::TooFewChoices { min: 2 }, "needs at least 2 choices"),
            (FieldProblem::TooManyChoices { max: 1 }, "takes at most 1 choice"),
            (FieldProblem::UnknownField, "isn't a field of the question"),
        ];
        for (problem, words) in rows {
            assert_eq!(problem.to_string(), words);
        }
    }

    #[test]
    fn the_summary_of_each_outcome() {
        let mut db = field("db", true, single_kind(Some("db_custom")));
        db.title = Some("Database".into());
        let form = form(vec![
            db,
            field("tags", false, multi_kind(None, None, Some("tags_custom"))),
            field("name", false, text_kind()),
            field("ok", false, FieldKind::Boolean { default: None }),
            field("ratio", false, FieldKind::Number { minimum: None, maximum: None, default: None }),
            field("count", false, FieldKind::Integer { minimum: None, maximum: None, default: None }),
            field("unanswered", false, text_kind()),
        ]);
        let answered = QuestionOutcome::Answered {
            values: BTreeMap::from([
                ("db".into(), FormValue::Text("lite".into())),
                ("tags".into(), FormValue::Many(vec!["c".into(), "a".into()])),
                ("tags_custom".into(), FormValue::Text("Delta".into())),
                ("name".into(), FormValue::Text("Ada\nLovelace".into())),
                ("ok".into(), FormValue::Boolean(true)),
                ("ratio".into(), FormValue::Number(Number::from_f64(0.5).unwrap())),
                ("count".into(), FormValue::Integer(-3)),
            ]),
        };
        let line = |label: &str, value: &str| (label.to_owned(), value.to_owned());
        assert_eq!(
            summary(&form, &answered),
            Summary::Values(vec![
                line("Database", "SQLite"),
                line("tags", "Gamma, Alpha, Delta"),
                line("name", "Ada\nLovelace"),
                line("ok", "Yes"),
                line("ratio", "0.5"),
                line("count", "-3"),
            ])
        );
        let other = QuestionOutcome::Answered {
            values: BTreeMap::from([
                ("db_custom".into(), FormValue::Text("Redis".into())),
                ("ok".into(), FormValue::Boolean(false)),
            ]),
        };
        assert_eq!(
            summary(&form, &other),
            Summary::Values(vec![line("Database", "Redis"), line("ok", "No")])
        );
        // A pick with a note (the user's "a note beside a pick").
        let noted = QuestionOutcome::Answered {
            values: BTreeMap::from([
                ("db".into(), FormValue::Text("pg".into())),
                ("db_custom".into(), FormValue::Text("only for tests".into())),
            ]),
        };
        assert_eq!(
            summary(&form, &noted),
            Summary::Values(vec![line("Database", "PostgreSQL (note: only for tests)")])
        );
        assert_eq!(summary(&form, &QuestionOutcome::Skipped), Summary::Skipped);
        assert_eq!(summary(&form, &QuestionOutcome::Cancelled), Summary::Cancelled);
        assert_eq!(summary(&form, &QuestionOutcome::Withdrawn), Summary::NoLongerNeeded);
    }

    /// Decision 15: a secret field's answer, and its "Other" answer, are
    /// recorded hidden and read `answered, hidden`; every other value is
    /// kept whole.
    #[test]
    fn a_secret_fields_answer_is_recorded_hidden_and_reads_answered_hidden() {
        let secret = |mut field: Field| {
            field.secret = true;
            field
        };
        let form = form(vec![
            secret(field("token", true, text_kind())),
            secret(field("db", false, single_kind(Some("db_custom")))),
            field("name", false, text_kind()),
        ]);
        let checked = BTreeMap::from([
            ("token".into(), FormValue::Text("hunter2".into())),
            ("db_custom".into(), FormValue::Text("Redis".into())),
            ("name".into(), FormValue::Text("Ada".into())),
        ]);
        let recorded = recorded(&form, checked);
        assert_eq!(
            recorded,
            BTreeMap::from([
                ("token".into(), FormValue::Hidden),
                ("db_custom".into(), FormValue::Hidden),
                ("name".into(), FormValue::Text("Ada".into())),
            ])
        );
        let line = |label: &str, value: &str| (label.to_owned(), value.to_owned());
        assert_eq!(
            summary(&form, &QuestionOutcome::Answered { values: recorded }),
            Summary::Values(vec![
                line("token", "answered, hidden"),
                line("db", "answered, hidden"),
                line("name", "Ada"),
            ])
        );
    }
}
