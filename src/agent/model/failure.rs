//! A failure record's shown actions (OpenSpec change
//! `agents-air-extensions`, decision 7): which buttons its alert offers.
//! Only the newest failure of the log offers any, and only while no turn
//! runs and the agent is ready; `Retry` needs the user message that
//! started the failed turn, and a login is never offered. A whole pure
//! module (`fcis R1`–`R3`): plain values in and out.

use crate::agent::transcript::{Entry, EntryId, FailureAction};

/// A button a failure record's alert shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShownAction {
    /// Send user entry `prompt`'s text and attachments again
    /// (`AGENT_RETRY`).
    Retry { prompt: EntryId },
    /// What a stopped zone's New conversation button runs.
    NewConversation,
}

impl ShownAction {
    /// The button's label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Retry { .. } => "Retry",
            Self::NewConversation => "New conversation",
        }
    }

    /// The dump's word for it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Retry { .. } => "retry",
            Self::NewConversation => "new_conversation",
        }
    }
}

/// What the zone is doing, as the actions read it: whether a turn runs
/// (working, blocked or cancelling) and whether the agent is ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoneNow {
    pub running: bool,
    pub ready: bool,
}

/// The buttons failure entry `entry` of `log` (the zone's entries, in id
/// order) shows while the zone is `zone`: none unless it is the newest
/// failure held, no turn runs and the agent is ready; else the record's
/// actions in the agent's order, a retry only when a user entry comes
/// before the record (the failed turn's prompt, the last one before it)
/// and a login never.
pub fn shown_actions(entry: EntryId, log: &[(EntryId, Entry)], zone: ZoneNow) -> Vec<ShownAction> {
    if zone.running || !zone.ready {
        return Vec::new();
    }
    let Ok(at) = log.binary_search_by_key(&entry, |(id, _)| *id) else { return Vec::new() };
    let Entry::Failure(failure) = &log[at].1 else { return Vec::new() };
    let newer = log[at + 1..].iter().any(|(_, later)| matches!(later, Entry::Failure(_)));
    if newer {
        return Vec::new();
    }
    let prompt = log[..at].iter().rev().find_map(|(id, earlier)| match earlier {
        Entry::User { .. } => Some(*id),
        Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Tool { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_)
        | Entry::Compaction { .. } => None,
    });
    failure
        .actions
        .iter()
        .filter_map(|action| match action {
            FailureAction::Retry => prompt.map(|prompt| ShownAction::Retry { prompt }),
            FailureAction::NewSession => Some(ShownAction::NewConversation),
            // Brindle can't start a login the agent didn't ask for
            // (decision 7).
            FailureAction::Login => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::{Failure, FailureCategory, Severity};

    const IDLE: ZoneNow = ZoneNow { running: false, ready: true };

    fn failure(incident: &str, actions: Vec<FailureAction>) -> Entry {
        Entry::Failure(Failure {
            incident: incident.into(),
            revision: 1,
            category: FailureCategory::Limit,
            severity: Severity::Error,
            title: "Rate limited".into(),
            details: None,
            reason: None,
            actions,
        })
    }

    fn log(entries: Vec<Entry>) -> Vec<(EntryId, Entry)> {
        entries.into_iter().enumerate().map(|(n, entry)| (EntryId(n as u64 + 1), entry)).collect()
    }

    #[test]
    fn the_newest_record_offers_retry_and_new_conversation_in_the_agents_order() {
        let all = vec![FailureAction::NewSession, FailureAction::Retry];
        let log = log(vec![Entry::user("go"), Entry::agent("on it"), failure("i1", all)]);
        assert_eq!(
            shown_actions(EntryId(3), &log, IDLE),
            [ShownAction::NewConversation, ShownAction::Retry { prompt: EntryId(1) }]
        );
        assert_eq!(ShownAction::Retry { prompt: EntryId(1) }.label(), "Retry");
        assert_eq!(ShownAction::NewConversation.label(), "New conversation");
    }

    #[test]
    fn a_login_is_never_offered() {
        let log = log(vec![Entry::user("go"), failure("i1", vec![FailureAction::Login, FailureAction::Retry])]);
        assert_eq!(shown_actions(EntryId(2), &log, IDLE), [ShownAction::Retry { prompt: EntryId(1) }]);
        let login = log_of_login();
        assert_eq!(shown_actions(EntryId(2), &login, IDLE), []);
    }

    fn log_of_login() -> Vec<(EntryId, Entry)> {
        log(vec![Entry::user("go"), failure("i1", vec![FailureAction::Login])])
    }

    #[test]
    fn an_older_record_offers_nothing() {
        let retry = || vec![FailureAction::Retry];
        let log = log(vec![Entry::user("go"), failure("i1", retry()), Entry::user("again"), failure("i2", retry())]);
        assert_eq!(shown_actions(EntryId(2), &log, IDLE), []);
        assert_eq!(shown_actions(EntryId(4), &log, IDLE), [ShownAction::Retry { prompt: EntryId(3) }], "the last user entry");
    }

    #[test]
    fn nothing_while_a_turn_runs_or_the_agent_isnt_ready() {
        let log = log(vec![Entry::user("go"), failure("i1", vec![FailureAction::Retry, FailureAction::NewSession])]);
        assert_eq!(shown_actions(EntryId(2), &log, ZoneNow { running: true, ready: true }), []);
        assert_eq!(shown_actions(EntryId(2), &log, ZoneNow { running: false, ready: false }), []);
    }

    #[test]
    fn retry_needs_a_user_entry_before_the_record() {
        let log = log(vec![Entry::agent("hello"), failure("i1", vec![FailureAction::Retry, FailureAction::NewSession])]);
        assert_eq!(shown_actions(EntryId(2), &log, IDLE), [ShownAction::NewConversation]);
        // A user entry after the record isn't its turn's.
        let after = self::log(vec![failure("i1", vec![FailureAction::Retry]), Entry::user("later")]);
        assert_eq!(shown_actions(EntryId(1), &after, IDLE), []);
    }

    #[test]
    fn an_entry_that_isnt_a_held_failure_offers_nothing() {
        let log = log(vec![Entry::user("go"), failure("i1", vec![FailureAction::Retry])]);
        assert_eq!(shown_actions(EntryId(1), &log, IDLE), []);
        assert_eq!(shown_actions(EntryId(9), &log, IDLE), []);
    }
}
