//! The failures the agent reports (AIR's `sessionFailure`; OpenSpec change
//! `agents-air-extensions`, decision 7): a record adds a failure entry for
//! its incident, or revises the one the log holds, found by scanning the
//! log from its end, so nothing is kept beside the log and the checkpoint
//! gains nothing. A same or lower revision is ignored. Every text is
//! cleaned and cut at `FIELD_LIMIT`, so one `Added` or `Revised` is within
//! `FAILURE_EVENT`. Pure, as the rest of the reducer.

use brindle_transcript::{Entry, EntryId, Event, Failure, NoticeLevel, NoticeWeight, Transcript, clean};

use brindle_remote_protocol::serde_json::Value;

use crate::acp::air::AirRecord;
use crate::acp::envelope::RpcError;
use crate::acp::limits::FIELD_LIMIT;

use super::Step;
use super::text::cut_at;

/// The notice for a record Brindle couldn't read, and a turn's failure
/// when its answer carried one.
pub(super) const UNREAD_FAILURE: &str = "the agent reported a failure Brindle couldn't read";

/// An agent's JSON-RPC error in its own words (OpenSpec change
/// `agents-air-session-management`, decision 11): its `message`, then
/// `: DETAILS` when `data.details` is non-empty text (codex-acp puts the
/// reason there), cleaned and cut at [`FIELD_LIMIT`].
pub(super) fn error_words(error: &RpcError) -> String {
    let details = error
        .data
        .as_ref()
        .and_then(|data| data.get("details"))
        .and_then(Value::as_str)
        .filter(|details| !details.trim().is_empty());
    let words = match details {
        Some(details) => format!("{}: {details}", error.message),
        None => error.message.clone(),
    };
    cut_at(clean(&words), FIELD_LIMIT).0
}

/// `failure` with every text cleaned and cut at [`FIELD_LIMIT`].
pub(super) fn bounded(failure: Failure) -> Failure {
    let field = |text: &str| cut_at(clean(text), FIELD_LIMIT).0;
    Failure {
        incident: field(&failure.incident),
        title: field(&failure.title),
        details: failure.details.as_deref().map(field),
        reason: failure.reason.as_deref().map(field),
        ..failure
    }
}

/// What a record does to the log (decision 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Applies {
    /// No entry holds its incident: a new one.
    Add,
    /// Entry `id` holds its incident at a lower revision.
    Revise { id: EntryId },
    /// Entry `id` holds it at the same or a higher revision.
    Stale,
}

/// What `failure` (bounded) does to `log`: the newest failure entry of its
/// incident decides.
pub(super) fn applies(log: &Transcript, failure: &Failure) -> Applies {
    let held = log.entries().rev().find_map(|(id, entry)| match entry {
        Entry::Failure(held) if held.incident == failure.incident => Some((id, held.revision)),
        Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Tool { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
        | Entry::Compaction { .. } => None,
    });
    match held {
        None => Applies::Add,
        Some((id, revision)) if revision < failure.revision => Applies::Revise { id },
        Some(_) => Applies::Stale,
    }
}

impl Step<'_> {
    /// A record from a `session_info_update`: read, it adds or revises its
    /// entry; unread, a warning notice says so. In a muted replay it is
    /// counted, as every replayed update is: the kept log holds it.
    pub(super) fn session_failure(&mut self, record: AirRecord<Failure>) {
        match record {
            AirRecord::Absent => {}
            AirRecord::Read(_) | AirRecord::Unread { .. } if self.mute() => {}
            AirRecord::Read(failure) => self.record_failure(failure),
            AirRecord::Unread { .. } => {
                self.notice(NoticeLevel::Warning, NoticeWeight::Normal, UNREAD_FAILURE.to_owned());
            }
        }
    }

    /// Adds or revises the entry for `failure`, bounded.
    pub(super) fn record_failure(&mut self, failure: Failure) {
        let failure = bounded(failure);
        match applies(&self.s.transcript, &failure) {
            Applies::Add => {
                self.add(Entry::Failure(failure));
            }
            Applies::Revise { id } => self.emit(Event::Revised { id, failure }),
            Applies::Stale => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{FailureAction, FailureCategory, HoldReason, Severity, TurnState};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    /// OpenSpec change `agents-air-session-management`, decision 11.
    #[test]
    fn error_words_add_non_empty_details_cleaned_and_bounded() {
        let error = |message: &str, data: Option<Value>| RpcError {
            code: -1,
            message: message.into(),
            data,
        };
        assert_eq!(error_words(&error("Internal error", None)), "Internal error");
        assert_eq!(
            error_words(&error("Internal error", Some(json!({"details": "session x is archived"})))),
            "Internal error: session x is archived"
        );
        for data in [json!({"details": " "}), json!({"details": 3}), json!("details"), json!({"reason": "archived"})] {
            assert_eq!(error_words(&error("No", Some(data.clone()))), "No", "{data}");
        }
        assert_eq!(error_words(&error("a\u{7}b", None)), "a\u{fffd}b");
        let long = error_words(&error(&"x".repeat(FIELD_LIMIT * 2), None));
        assert!(long.len() <= FIELD_LIMIT);
    }

    fn record(id: &str, revision: u64, severity: &str, title: &str) -> Value {
        json!({"jetbrains": {"air": {"version": 1, "sessionFailure": {
            "id": id, "revision": revision, "category": "limit", "severity": severity,
            "title": title, "details": "Resets at 5pm", "actions": ["retry", "login", "retry", "new_session", "x"]}}}})
    }

    fn info(meta: Value) -> String {
        update(json!({"sessionUpdate": "session_info_update", "_meta": meta}))
    }

    fn failures(agent: &Agent) -> Vec<(EntryId, Failure)> {
        agent
            .s
            .transcript()
            .entries()
            .filter_map(|(id, entry)| match entry {
                Entry::Failure(failure) => Some((id, failure.clone())),
                Entry::User { .. }
                | Entry::Agent { .. }
                | Entry::Thought { .. }
                | Entry::Relayed { .. }
                | Entry::Tool { .. }
                | Entry::Permission { .. }
                | Entry::Question { .. }
                | Entry::Notice { .. }
                | Entry::Compaction { .. }
                | Entry::Sent { .. }
                | Entry::Subagent { .. }
                | Entry::SubagentMessage { .. } => None,
            })
            .collect()
    }

    #[test]
    fn a_new_incident_adds_an_entry_with_the_records_fields() {
        let mut agent = Agent::ready();
        let out = agent.feed(&info(record("i1", 1, "warning", "Usage limit near")));
        assert_eq!(shape(&out.events), ["added failure"]);
        let [(_, failure)] = failures(&agent).try_into().unwrap();
        assert_eq!(
            failure,
            Failure {
                incident: "i1".into(),
                revision: 1,
                category: FailureCategory::Limit,
                severity: Severity::Warning,
                title: "Usage limit near".into(),
                details: Some("Resets at 5pm".into()),
                reason: None,
                actions: vec![FailureAction::Retry, FailureAction::Login, FailureAction::NewSession],
            }
        );
        // The record isn't kept again in the conversation's details.
        let details = &agent.s.transcript().conversation().unwrap().details.info;
        assert!(details.get("_meta").is_none(), "{details:?}");
    }

    #[test]
    fn a_higher_revision_revises_its_entry_and_a_stale_one_is_ignored() {
        let mut agent = Agent::ready();
        agent.feed(&info(record("i1", 2, "warning", "First")));
        let out = agent.feed(&info(record("i1", 3, "error", "Second")));
        assert_eq!(shape(&out.events), ["revised"]);
        let [(_, failure)] = failures(&agent).try_into().unwrap();
        assert_eq!((failure.revision, failure.title.as_str()), (3, "Second"));
        for revision in [3, 1] {
            let out = agent.feed(&info(record("i1", revision, "error", "Stale")));
            assert!(out.events.is_empty(), "{:?}", out.events);
        }
        assert_eq!(failures(&agent)[0].1.title, "Second");
    }

    #[test]
    fn two_incidents_with_equal_titles_are_two_entries() {
        let mut agent = Agent::ready();
        agent.feed(&info(record("i1", 1, "error", "Overloaded")));
        agent.feed(&info(record("i2", 1, "error", "Overloaded")));
        agent.feed(&info(record("i2", 2, "error", "Overloaded again")));
        let found = failures(&agent);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].1.title, "Overloaded");
        assert_eq!(found[1].1.title, "Overloaded again");
    }

    #[test]
    fn an_unreadable_record_is_a_warning_notice() {
        let mut agent = Agent::ready();
        let mut meta = record("i1", 1, "error", "x");
        meta["jetbrains"]["air"]["sessionFailure"]["severity"] = json!("fatal");
        let out = agent.feed(&info(meta));
        assert_eq!(shape(&out.events), ["added notice"]);
        assert!(matches!(agent.last_entry().1, Entry::Notice { text, .. } if text == UNREAD_FAILURE));
        // Of another version: the same.
        let mut meta = record("i1", 1, "error", "x");
        meta["jetbrains"]["air"]["version"] = json!(2);
        assert_eq!(shape(&agent.feed(&info(meta)).events), ["added notice"]);
    }

    #[test]
    fn a_records_texts_are_cleaned_and_cut_at_the_field_limit() {
        let long = "\u{1b}".to_owned() + &"x".repeat(2 * FIELD_LIMIT);
        let failure = bounded(Failure {
            incident: long.clone(),
            revision: 1,
            category: FailureCategory::Unknown,
            severity: Severity::Error,
            title: long.clone(),
            details: Some(long.clone()),
            reason: Some(long),
            actions: Vec::new(),
        });
        for text in [&failure.incident, &failure.title, failure.details.as_ref().unwrap(), failure.reason.as_ref().unwrap()] {
            assert!(text.len() <= FIELD_LIMIT);
            assert!(text.starts_with('\u{fffd}'));
        }
        let event = Event::Added { id: EntryId(1), entry: Entry::Failure(failure.clone()) };
        assert!(event.encoded_len() <= crate::acp::limits::FAILURE_EVENT);
        let event = Event::Revised { id: EntryId(1), failure };
        assert!(event.encoded_len() <= crate::acp::limits::FAILURE_EVENT);
    }

    #[test]
    fn a_muted_replay_counts_records_and_applies_none() {
        let mut agent = Agent::muted_load();
        let out = agent.feed(&info(record("i1", 1, "error", "Replayed")));
        assert!(out.events.is_empty(), "{:?}", out.events);
        let mut meta = record("i1", 1, "error", "x");
        meta["jetbrains"]["air"]["sessionFailure"]["severity"] = json!("fatal");
        assert!(agent.feed(&info(meta)).events.is_empty());
        assert!(matches!(agent.s.phase(), Phase::Loading { replay: Replay::Muted { updates: 2 }, .. }));
        assert!(failures(&agent).is_empty());
    }

    // --- on the prompt's answer (decision 7) ----------------------------

    /// A turn with "next" waiting, answered `end_turn` carrying `meta`.
    fn answered_with(meta: Value) -> (Agent, Output) {
        let mut agent = Agent::ready();
        let id = agent.turn("first");
        agent.prompt("next");
        assert_eq!(*agent.slot(), waiting("next"));
        let out = agent.feed(&result(id, json!({"stopReason": "end_turn", "_meta": meta})));
        (agent, out)
    }

    #[test]
    fn an_error_record_fails_the_turn_with_its_title_and_holds_the_waiting_prompt() {
        let (agent, out) = answered_with(record("i1", 1, "error", "Usage limit reached"));
        assert_eq!(shape(&out.events), ["added failure", "queue held", "turn failed"]);
        assert_eq!(*agent.turn_state(), TurnState::failed("Usage limit reached"));
        assert_eq!(*agent.slot(), held("next", HoldReason::Failed));
        assert_eq!(failure_count(&agent), 1);
    }

    #[test]
    fn a_warning_record_ends_the_turn_by_its_stop_reason_and_sends_the_waiting_prompt() {
        let (agent, out) = answered_with(record("i1", 1, "warning", "Nearly at the limit"));
        assert_eq!(shape(&out.events)[..2], ["added failure".to_owned(), "turn ended".to_owned()]);
        assert!(shape(&out.events).contains(&"added user".to_owned()), "{:?}", shape(&out.events));
        assert_eq!(*agent.turn_state(), TurnState::Working);
        assert_eq!(failure_count(&agent), 1);
    }

    #[test]
    fn an_unread_record_fails_the_turn_and_holds_the_waiting_prompt() {
        let mut meta = record("i1", 1, "error", "x");
        meta["jetbrains"]["air"]["sessionFailure"]["revision"] = json!(0);
        let (agent, out) = answered_with(meta);
        assert_eq!(shape(&out.events), ["queue held", "turn failed"]);
        assert_eq!(*agent.turn_state(), TurnState::failed(UNREAD_FAILURE));
        assert_eq!(*agent.slot(), held("next", HoldReason::Failed));
        assert_eq!(failure_count(&agent), 0);
    }

    /// The same incident on the answer revises the entry the session info
    /// added, as the limit scenario of the AIR doc runs (synthetic: no
    /// limit was captured).
    #[test]
    fn the_limit_scenario_revises_one_entry() {
        let mut agent = Agent::ready();
        let id = agent.turn("first");
        agent.feed(&info(record("limit-1", 1, "warning", "Usage limit near")));
        agent.feed(&result(id, json!({"stopReason": "end_turn", "_meta": record("limit-1", 2, "error", "Usage limit reached")})));
        let [(_, failure)] = failures(&agent).try_into().unwrap();
        assert_eq!((failure.revision, failure.severity, failure.title.as_str()), (2, Severity::Error, "Usage limit reached"));
        assert!(matches!(agent.turn_state(), TurnState::Failed { .. }));
    }

    fn failure_count(agent: &Agent) -> usize {
        failures(agent).len()
    }
}
