//! Permission rules, as the log says them (OpenSpec change
//! `agents-permission-rules`, design decisions 7, 8, and 11): which rule
//! decided a request, what a client shows of a session's rules, and why no
//! rule may allow a request.
//!
//! These are the transcript's own words. The crate that decides
//! (`brindle-rules`) has others for the same things, which may change; the
//! server maps them to these, which are a wire form.
//!
//! The state is a session's, beside the log, as Remote Control's is: the last
//! value wins, and it is in every replay and page. **It outlasts a clear and a
//! rewind**, since the rules are the session's and not its conversation's.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// Which of the user's lists a rule is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleList {
    /// The one for every agent profile.
    Global,
    /// The session's profile's.
    Profile,
}

/// What a rule that answered a request decided. An `ask` answers nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleDecision {
    Allow,
    Deny,
}

/// The rule that decided a request, as it was then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleRef {
    pub list: RuleList,
    /// Its place in its list as the user sees it, from 1.
    pub number: u32,
    /// Its name, when it has one: at most 80 characters, none of them a
    /// control character.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub decision: RuleDecision,
}

/// What a client shows of a session's rules. A session with none has no state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesState {
    /// How many rules of each decision count. No `allow` of a list with an
    /// error does.
    pub allow: u32,
    pub ask: u32,
    pub deny: u32,
    /// No rule decides anything, a `deny` neither.
    #[serde(default, skip_serializing_if = "crate::event::is_false")]
    pub paused: bool,
    /// The lists with an error. While there is one, nothing is allowed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub broken: Vec<RuleList>,
}

/// Why no rule may allow a request, as far as a person needs it. It freezes
/// with the protocol, so a value that a reader doesn't know reads as
/// [`ByHand::Unknown`]: a person decides, and no reason is given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum ByHand {
    /// The server couldn't read all of it.
    Unread,
    /// The agent asked about this call before.
    AskedAgain,
    TooLarge,
    /// It asks for more than one thing, or says two things of one.
    MoreThanOne,
    /// It has a field that Brindle doesn't know: its name, cut, and with
    /// nothing in it that a line can't show.
    UnknownField { name: String },
    /// It names no path for its files, one that may be somewhere else, or it
    /// is a move.
    Paths,
    /// It approves a plan.
    Plan,
    /// It may reach Brindle's own files.
    OwnFiles,
    /// Its options offer no one way to allow it once.
    Options,
    /// A rule may allow it, and Brindle has none to suggest.
    NothingToSuggest,
    /// A reason that this build doesn't know.
    Unknown,
}

/// [`ByHand`] as it is written, to read every value but one this build
/// doesn't know.
#[derive(Deserialize)]
#[serde(tag = "why", rename_all = "snake_case")]
enum Known {
    Unread,
    AskedAgain,
    TooLarge,
    MoreThanOne,
    UnknownField { name: String },
    Paths,
    Plan,
    OwnFiles,
    Options,
    NothingToSuggest,
}

impl<'de> Deserialize<'de> for ByHand {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let Ok(known) = serde_json::from_value::<Known>(Value::deserialize(deserializer)?) else {
            return Ok(Self::Unknown);
        };
        Ok(match known {
            Known::Unread => Self::Unread,
            Known::AskedAgain => Self::AskedAgain,
            Known::TooLarge => Self::TooLarge,
            Known::MoreThanOne => Self::MoreThanOne,
            Known::UnknownField { name } => Self::UnknownField { name },
            Known::Paths => Self::Paths,
            Known::Plan => Self::Plan,
            Known::OwnFiles => Self::OwnFiles,
            Known::Options => Self::Options,
            Known::NothingToSuggest => Self::NothingToSuggest,
        })
    }
}

impl ByHand {
    /// Its name, as the encoding writes it and the dump says it.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Unread => "unread",
            Self::AskedAgain => "asked_again",
            Self::TooLarge => "too_large",
            Self::MoreThanOne => "more_than_one",
            Self::UnknownField { .. } => "unknown_field",
            Self::Paths => "paths",
            Self::Plan => "plan",
            Self::OwnFiles => "own_files",
            Self::Options => "options",
            Self::NothingToSuggest => "nothing_to_suggest",
            Self::Unknown => "unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::event::{Asked, Event};

    fn every_reason() -> Vec<ByHand> {
        vec![
            ByHand::Unread,
            ByHand::AskedAgain,
            ByHand::TooLarge,
            ByHand::MoreThanOne,
            ByHand::UnknownField { name: "cmd".into() },
            ByHand::Paths,
            ByHand::Plan,
            ByHand::OwnFiles,
            ByHand::Options,
            ByHand::NothingToSuggest,
            ByHand::Unknown,
        ]
    }

    #[test]
    fn each_reason_reads_back_and_is_written_by_its_name() {
        for reason in every_reason() {
            let written = serde_json::to_value(&reason).expect("a value");
            assert_eq!(written["why"], reason.name());
            assert_eq!(serde_json::from_value::<ByHand>(written).expect("a reason"), reason);
        }
    }

    /// Another build's reason, or anything else, costs the reason alone.
    #[test]
    fn an_unknown_reason_reads_as_a_person_decides() {
        for sent in [
            json!({"why": "phase_of_the_moon", "more": 1}),
            json!({"why": "unknown_field"}),
            json!({"why": "unknown_field", "name": 7}),
            json!({"why": 7}),
            json!({}),
            json!("unread"),
            json!([1]),
            json!(true),
        ] {
            assert_eq!(serde_json::from_value::<ByHand>(sent.clone()).expect("a reason"), ByHand::Unknown, "{sent}");
            let asked: Asked = serde_json::from_value(json!({"by_hand": sent, "input": "a"})).expect("what was asked");
            assert_eq!((asked.by_hand, asked.input.as_deref()), (Some(ByHand::Unknown), Some("a")));
        }
        let asked: Asked = serde_json::from_value(json!({"by_hand": null})).expect("what was asked");
        assert_eq!(asked, Asked::default());
    }

    /// A state that can't be read is an error, never no rules or fewer broken
    /// lists than there are.
    #[test]
    fn a_state_that_cannot_be_read_is_an_error() {
        let read = |state: Value| Event::from_value(&json!({"event": "rules", "state": state}));
        assert_eq!(
            read(json!({"allow": 1, "ask": 0, "deny": 2, "broken": ["global"]})),
            Ok(Event::Rules { state: Some(RulesState { allow: 1, deny: 2, broken: vec![RuleList::Global], ..Default::default() }) })
        );
        assert_eq!(read(json!(null)), Ok(Event::Rules { state: None }));
        for state in [json!({}), json!({"allow": 1}), json!({"allow": -1, "ask": 0, "deny": 0}), json!({"allow": 0, "ask": 0, "deny": 0, "broken": ["a"]}), json!("x")] {
            assert!(read(state.clone()).is_err(), "{state}");
        }
    }
}
