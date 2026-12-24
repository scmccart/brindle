//! Compaction (ACP's `compaction_update` and `compaction_summary_chunk`,
//! with AIR's `contextCompaction` facts; OpenSpec change
//! `agents-air-extensions`, decision 11): the first update or chunk of an
//! id adds its entry at the stream position, found later by scanning the
//! log from its end, as a failure is; later updates emit `Compacted`, and
//! a summary grows by `Appended` within [`ENTRY_LIMIT`](crate::acp::limits::ENTRY_LIMIT). A summary given
//! whole clears what was held and appends its text. Every field is cleaned
//! and cut at [`FIELD_LIMIT`], so an `Added` or `Compacted` is within
//! `COMPACTION_EVENT`. Pure, as the rest of the reducer.

use brindle_transcript::{
    CompactionFacts, CompactionStatus, CompactionTrigger, Entry, EntryId, Event, Thread, Transcript, chunks,
    clean,
};

use crate::acp::air::AirRecord;
use crate::acp::forms::{CompactionForm, Content, ContentKind, Patch};
use crate::acp::limits::FIELD_LIMIT;

use super::text::cut_at;
use super::tools::placeholder;
use super::{Step, within_room};

fn field(text: &str) -> String {
    cut_at(clean(text), FIELD_LIMIT).0
}

/// `status` with an unknown one's name bounded.
pub(super) fn bounded_status(status: CompactionStatus) -> CompactionStatus {
    match status {
        CompactionStatus::Other { name } => CompactionStatus::Other { name: field(&name) },
        status @ (CompactionStatus::InProgress
        | CompactionStatus::Completed
        | CompactionStatus::Failed
        | CompactionStatus::Cancelled) => status,
    }
}

/// The facts held after a record: a read one's facts replace the held
/// ones field by field, a fact it leaves out kept; an absent or unread
/// record keeps them all.
pub(super) fn merged_facts(held: &CompactionFacts, record: AirRecord<CompactionFacts>) -> CompactionFacts {
    let AirRecord::Read(read) = record else {
        return held.clone();
    };
    let trigger = read.trigger.map(|trigger| match trigger {
        CompactionTrigger::Other { name } => CompactionTrigger::Other { name: field(&name) },
        trigger @ (CompactionTrigger::Manual | CompactionTrigger::Automatic | CompactionTrigger::Idle) => trigger,
    });
    CompactionFacts {
        trigger: trigger.or_else(|| held.trigger.clone()),
        before: read.before.or(held.before),
        after: read.after.or(held.after),
        took_ms: read.took_ms.or(held.took_ms),
    }
}

/// The error held after an update's.
pub(super) fn patched_error(held: Option<&str>, error: Patch<String>) -> Option<String> {
    match error {
        Patch::Keep => held.map(str::to_owned),
        Patch::Clear => None,
        Patch::Set(error) => Some(field(&error)),
    }
}

/// A summary's text: its text blocks, cleaned, and a placeholder for any
/// other block.
pub(super) fn summary_text(content: Vec<Content>) -> String {
    content.into_iter().map(block_text).collect()
}

fn block_text(content: Content) -> String {
    match content {
        Content::Text(text) => clean(&text),
        Content::Link { .. } => placeholder(ContentKind::ResourceLink).to_owned(),
        Content::Other(kind) => placeholder(kind).to_owned(),
    }
}

/// The newest compaction entry of `id` in `log`.
pub(super) fn find(log: &Transcript, id: &str) -> Option<EntryId> {
    log.entries().rev().find_map(|(entry_id, entry)| match entry {
        Entry::Compaction { compaction, .. } if compaction == id => Some(entry_id),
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
    })
}

impl Step<'_> {
    /// A `compaction_update` in `thread`'s log.
    pub(super) fn compaction(&mut self, thread: Thread, form: CompactionForm) {
        let CompactionForm {
            compaction,
            status,
            summary,
            error,
            facts,
        } = form;
        let compaction = field(&compaction);
        let status = bounded_status(status);
        let summary = match summary {
            Patch::Keep => None,
            Patch::Clear => Some(String::new()),
            Patch::Set(content) => Some(summary_text(content)),
        };
        let Some(log) = self.log(thread) else {
            return;
        };
        let Some(id) = find(log.transcript, &compaction) else {
            let id = self.add_in(
                thread,
                Entry::Compaction {
                    compaction,
                    status,
                    facts: merged_facts(&CompactionFacts::default(), facts),
                    error: patched_error(None, error),
                    summary: String::new(),
                },
            );
            if let Some(summary) = summary {
                self.grow_summary(thread, id, &summary);
            }
            return;
        };
        let Some(Entry::Compaction {
            status: held_status,
            facts: held_facts,
            error: held_error,
            summary: held_summary,
            ..
        }) = self.entry_in(thread, id)
        else {
            return;
        };
        let facts = merged_facts(held_facts, facts);
        let error = patched_error(held_error.as_deref(), error);
        // A summary given again unchanged isn't sent again.
        let replaced = summary.filter(|summary| summary != held_summary);
        let clear_summary = replaced.is_some() && !held_summary.is_empty();
        let changed = *held_status != status || *held_facts != facts || *held_error != error;
        if changed || clear_summary {
            self.emit_in(
                thread,
                Event::Compacted {
                    id,
                    status,
                    facts,
                    error,
                    clear_summary,
                },
            );
        }
        if let Some(summary) = replaced {
            self.grow_summary(thread, id, &summary);
        }
    }

    /// A `compaction_summary_chunk` in `thread`'s log: its text appended
    /// to the summary, the entry added first when the id is new.
    pub(super) fn compaction_chunk(&mut self, thread: Thread, compaction: &str, content: Content) {
        let compaction = field(compaction);
        let Some(log) = self.log(thread) else {
            return;
        };
        let id = match find(log.transcript, &compaction) {
            Some(id) => id,
            None => self.add_in(
                thread,
                Entry::Compaction {
                    compaction,
                    status: CompactionStatus::InProgress,
                    facts: CompactionFacts::default(),
                    error: None,
                    summary: String::new(),
                },
            ),
        };
        self.grow_summary(thread, id, &block_text(content));
    }

    /// Appends `text` to compaction `id`'s summary in `TEXT_CHUNK`
    /// pieces, as much as fits within the log's entry limit
    /// ([`ENTRY_LIMIT`](crate::acp::limits::ENTRY_LIMIT) in the main log);
    /// the rest is dropped.
    fn grow_summary(&mut self, thread: Thread, id: EntryId, text: &str) {
        let held = match self.entry_in(thread, id) {
            Some(Entry::Compaction { summary, .. }) => summary.len(),
            Some(_) | None => return,
        };
        let (now, _) = within_room(text, self.entry_limit(thread).saturating_sub(held));
        for piece in chunks(now).filter(|piece| !piece.is_empty()) {
            self.emit_in(
                thread,
                Event::Appended {
                    id,
                    text: piece.to_owned(),
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};

    use super::super::harness::*;
    use super::super::*;
    use super::*;
    use crate::acp::limits::COMPACTION_EVENT;

    fn compaction_update(id: &str, status: &str, rest: Value) -> String {
        let mut update = json!({"sessionUpdate": "compaction_update", "compactionId": id, "status": status});
        if let (Some(update), Value::Object(rest)) = (update.as_object_mut(), rest) {
            update.extend(rest);
        }
        self::update(update)
    }

    fn compaction_chunk(id: &str, content: Value) -> String {
        update(json!({"sessionUpdate": "compaction_summary_chunk", "compactionId": id, "content": content}))
    }

    fn facts(trigger: &str, before: u64, after: u64, took: u64) -> Value {
        json!({"jetbrains": {"air": {"version": 1, "contextCompaction": {"version": 1,
            "trigger": trigger, "preTokens": before, "postTokens": after, "durationMs": took}}}})
    }

    fn compactions(agent: &Agent) -> Vec<Entry> {
        agent
            .entries()
            .into_iter()
            .filter(|entry| matches!(entry, Entry::Compaction { .. }))
            .collect()
    }

    fn the_compaction(agent: &Agent) -> (CompactionStatus, CompactionFacts, Option<String>, String) {
        let [Entry::Compaction { status, facts, error, summary, .. }] = &compactions(agent)[..] else {
            panic!("{:?}", compactions(agent));
        };
        (status.clone(), facts.clone(), error.clone(), summary.clone())
    }

    #[test]
    fn the_first_update_adds_the_entry_and_later_ones_change_it() {
        let mut agent = Agent::ready();
        let out = agent.feed(&compaction_update("c1", "in_progress", json!({})));
        assert_eq!(shape(&out.events), ["added compaction"]);
        let out = agent.feed(&compaction_update("c1", "completed", json!({"_meta": facts("manual", 180_000, 42_000, 5300)})));
        assert_eq!(shape(&out.events), ["compacted"]);
        let (status, facts, error, summary) = the_compaction(&agent);
        assert_eq!(status, CompactionStatus::Completed);
        assert_eq!(
            facts,
            CompactionFacts {
                trigger: Some(CompactionTrigger::Manual),
                before: Some(180_000),
                after: Some(42_000),
                took_ms: Some(5300),
            }
        );
        assert_eq!((error, summary.as_str()), (None, ""));
        // Nothing changed: no event.
        assert!(agent.feed(&compaction_update("c1", "completed", json!({}))).events.is_empty());
    }

    #[test]
    fn facts_merge_field_by_field() {
        let held = CompactionFacts { trigger: Some(CompactionTrigger::Idle), before: Some(1), after: None, took_ms: Some(3) };
        let read = CompactionFacts { trigger: None, before: Some(9), after: Some(2), took_ms: None };
        assert_eq!(
            merged_facts(&held, AirRecord::Read(read)),
            CompactionFacts { trigger: Some(CompactionTrigger::Idle), before: Some(9), after: Some(2), took_ms: Some(3) }
        );
        assert_eq!(merged_facts(&held, AirRecord::Absent), held);
        assert_eq!(merged_facts(&held, AirRecord::Unread { why: crate::acp::air::Unread::RecordVersion }), held);
    }

    #[test]
    fn chunks_append_and_a_whole_summary_replaces_it() {
        let mut agent = Agent::ready();
        // A chunk first adds the entry, in progress.
        let out = agent.feed(&compaction_chunk("c1", json!({"type": "text", "text": "Part one. "})));
        assert_eq!(shape(&out.events), ["added compaction", "appended"]);
        agent.feed(&compaction_chunk("c1", json!({"type": "image", "data": "", "mimeType": "image/png"})));
        let (status, _, _, summary) = the_compaction(&agent);
        assert_eq!((status, summary.as_str()), (CompactionStatus::InProgress, "Part one. [image]"));
        // The whole summary: cleared, then appended.
        let out = agent.feed(&compaction_update(
            "c1",
            "completed",
            json!({"summary": [{"type": "text", "text": "All\u{1b} of it"}]}),
        ));
        assert_eq!(shape(&out.events), ["compacted", "appended"]);
        assert_eq!(the_compaction(&agent).3, "All\u{fffd} of it");
        // The same summary again, with no summary, and cleared.
        let same = json!({"summary": [{"type": "text", "text": "All\u{1b} of it"}]});
        assert!(agent.feed(&compaction_update("c1", "completed", same)).events.is_empty());
        assert!(agent.feed(&compaction_update("c1", "completed", json!({}))).events.is_empty());
        let out = agent.feed(&compaction_update("c1", "completed", json!({"summary": null})));
        assert_eq!(shape(&out.events), ["compacted"]);
        assert_eq!(the_compaction(&agent).3, "");
    }

    #[test]
    fn a_failed_compaction_keeps_its_error_and_an_unknown_status_its_name() {
        let mut agent = Agent::ready();
        agent.feed(&compaction_update("c1", "in_progress", json!({})));
        agent.feed(&compaction_update("c1", "failed", json!({"error": "Too\u{1b} long"})));
        let (status, _, error, _) = the_compaction(&agent);
        assert_eq!((status, error.as_deref()), (CompactionStatus::Failed, Some("Too\u{fffd} long")));
        agent.feed(&compaction_update("c1", "paused", json!({})));
        assert_eq!(the_compaction(&agent).0, CompactionStatus::Other { name: "paused".into() });
        // A second id is a second entry.
        agent.feed(&compaction_update("c2", "in_progress", json!({})));
        assert_eq!(compactions(&agent).len(), 2);
    }

    #[test]
    fn the_summary_stops_at_the_entry_limit_and_events_fit() {
        let mut agent = Agent::ready();
        let big = "x".repeat(ENTRY_LIMIT / 2 + 1);
        agent.feed(&compaction_chunk("c1", json!({"type": "text", "text": big})));
        agent.feed(&compaction_chunk("c1", json!({"type": "text", "text": big})));
        assert_eq!(the_compaction(&agent).3.len(), ENTRY_LIMIT);
        let long = "\u{1b}".repeat(2 * FIELD_LIMIT);
        let event = Event::Compacted {
            id: EntryId(1),
            status: bounded_status(CompactionStatus::Other { name: long.clone() }),
            facts: merged_facts(
                &CompactionFacts::default(),
                AirRecord::Read(CompactionFacts {
                    trigger: Some(CompactionTrigger::Other { name: long.clone() }),
                    before: Some(u64::MAX),
                    after: Some(u64::MAX),
                    took_ms: Some(u64::MAX),
                }),
            ),
            error: patched_error(None, Patch::Set(long.clone())),
            clear_summary: true,
        };
        assert!(event.encoded_len() <= COMPACTION_EVENT, "{}", event.encoded_len());
    }

    #[test]
    fn a_muted_replay_counts_compaction_updates() {
        let mut agent = Agent::muted_load();
        assert!(agent.feed(&compaction_update("c1", "in_progress", json!({}))).events.is_empty());
        assert!(agent.feed(&compaction_chunk("c1", json!({"type": "text", "text": "x"}))).events.is_empty());
        assert!(matches!(agent.s.phase(), Phase::Loading { replay: Replay::Muted { updates: 2 }, .. }));
    }
}
