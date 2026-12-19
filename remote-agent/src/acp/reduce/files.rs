//! What the server reads beside the agent (OpenSpec change
//! `agents-usage-codex`, decisions 4 and 6): when the reducer asks the
//! core's shell for a read ([`Output::read`](super::Output::read)), and
//! how what was read joins the conversation's `files`. Pure, as the rest
//! of the reducer.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use brindle_remote_protocol::serde_json::{self, Map, Value};
use brindle_transcript::QuotaSnapshot;

use crate::acp::limits::{DETAILS_LIMIT, MAX_FILES_ENTRY};
use crate::agent_files::Source;

use super::lifecycle::Phase;
use super::{Moment, ReadRequest, Step};

impl Step<'_> {
    /// The agent's quota, from its process's connection (OpenSpec change
    /// `agents-quota-status`, decision 4): kept for a conversation that
    /// opens later, and set on the open one, whose conversation is sent
    /// with it, unless it holds that snapshot already. A snapshot replaces
    /// the last whole. The ledger is told of each new one, conversation or
    /// not (decision 6): Codex answers the greeting's `quota/status`
    /// before `session/new` is answered, and a member joining a process
    /// gets its snapshot before its own conversation opens, which tells
    /// the ledger nothing. Nothing once the session's handling failed
    /// (`process R3`).
    pub(super) fn quota_read(&mut self, snapshot: &QuotaSnapshot) {
        // A session still waiting for its process isn't greeted, so its
        // ledger agent is unnamed: the snapshot it takes right after
        // `Joined` (the core's `quota_joined`) is the one it reports.
        if matches!(self.s.phase, Phase::Broken | Phase::Spawning { .. }) {
            return;
        }
        let Some(current) = self.s.transcript.conversation() else {
            if self.s.quota.as_ref() != Some(snapshot) {
                self.s.quota = Some(snapshot.clone());
                self.report_quota(snapshot);
            }
            return;
        };
        self.s.quota = Some(snapshot.clone());
        if current.details.quota.as_ref() == Some(snapshot) {
            return;
        }
        let mut next = current.clone();
        next.details.quota = Some(snapshot.clone());
        self.report_quota(snapshot);
        self.emit(brindle_transcript::Event::Conversation { conversation: next });
        self.mark(Moment::Read);
    }

    /// The quota a conversation opening now holds: its process's latest,
    /// else what the log's conversation held (the account's last known
    /// state, marked by its time; decision 8).
    pub(super) fn opening_quota(&self) -> Option<QuotaSnapshot> {
        self.s
            .quota
            .clone()
            .or_else(|| self.s.transcript.conversation().and_then(|conversation| conversation.details.quota.clone()))
    }

    /// Asks for a read of the agent's own files, when its files are read
    /// and it takes prompts in an ACP session: the session became ready,
    /// or a turn ended. Nothing for another agent, nor once its handling
    /// failed or it ended (no longer `Ready`).
    pub(super) fn ask_read(&mut self) {
        if let (Some(source), Phase::Ready { session }) = (self.s.files_source, &self.s.phase) {
            self.out.read = Some(ReadRequest {
                source,
                session: session.clone(),
                cwd: self.s.cwd.clone(),
            });
        }
    }

    /// What the shell read of ACP session `session` from `source`'s files:
    /// the source's entry in the conversation's `files`, replaced whole,
    /// and the conversation again when it changed. An entry past
    /// [`MAX_FILES_ENTRY`], or one that would take the map past
    /// [`DETAILS_LIMIT`], is left out, the kept one staying, and counted in
    /// `omitted` once: the same one read again changes nothing ("Nothing
    /// new"). Nothing before the conversation is known, or for another
    /// conversation's session.
    pub(super) fn files_read(&mut self, source: Source, session: &str, value: Map<String, Value>) {
        // A read that returns after the session's handling failed changes
        // nothing (`process R3`).
        if matches!(self.s.phase, Phase::Broken) {
            return;
        }
        let Some(current) = self
            .s
            .transcript
            .conversation()
            .filter(|conversation| conversation.id == session)
            .cloned()
        else {
            return;
        };
        let mut next = current.clone();
        let value = Value::Object(value);
        let mut files = next.details.files.clone();
        files.insert(source.key().to_owned(), value.clone());
        let entry = serde_json::to_vec(&value).ok();
        let too_large = entry.as_ref().is_none_or(|entry| entry.len() > MAX_FILES_ENTRY)
            || serde_json::to_vec(&files).map_or(true, |files| files.len() > DETAILS_LIMIT);
        if too_large {
            // The one left out last time, read again, is nothing new.
            let mut hasher = DefaultHasher::new();
            entry.as_deref().unwrap_or_default().hash(&mut hasher);
            let hash = hasher.finish();
            if self.s.files_omitted.insert(source, hash) == Some(hash) {
                return;
            }
            next.details.omitted = next.details.omitted.saturating_add(1);
        } else {
            self.s.files_omitted.remove(&source);
            next.details.files = files;
        }
        if next != current
            && let Value::Object(after) = &value
            && next.details.files.get(source.key()) == Some(&value)
        {
            // What the read changed, for the ledger (`agents-usage-ledger`,
            // decision 6).
            let before = current.details.files.get(source.key()).and_then(Value::as_object);
            self.report_files(source, before, after);
        }
        if next != current {
            self.emit(brindle_transcript::Event::Conversation { conversation: next });
            self.mark(Moment::Read);
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;
    use brindle_transcript::{Conversation, Event};

    use super::super::harness::*;
    use super::super::{Input, Moment, Output, ReadRequest};
    use super::*;

    fn object(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => Map::new(),
        }
    }

    fn limits(primary: u64) -> Map<String, Value> {
        object(json!({
            "rate_limits": {"primary": {"used_percent": primary, "window_minutes": 300}, "plan_type": "plus"},
            "timestamp": "2026-12-11T14:23:10.029Z"
        }))
    }

    fn read(session: &str) -> Option<ReadRequest> {
        Some(ReadRequest {
            source: Source::Codex,
            session: session.into(),
            cwd: "/home/u/src".into(),
        })
    }

    /// Spawned, `initialize` answered naming the agent `name`, then
    /// `session/new` answered: the agent and the last step's output.
    fn ready_named(name: &str, capabilities: Value) -> (Agent, Output) {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1, "agentCapabilities": capabilities,
                   "agentInfo": {"name": name, "title": "Codex", "version": "2.13.0"}}),
        ));
        let ready = agent.feed(&result(2, json!({"sessionId": "s1"})));
        (agent, ready)
    }

    fn codex() -> (Agent, Output) {
        ready_named("@agentclientprotocol/codex-acp", json!({}))
    }

    fn files(agent: &mut Agent, session: &str, value: Map<String, Value>) -> Output {
        agent.step(Input::Files {
            source: Source::Codex,
            session,
            value,
        })
    }

    fn conversation(out: &Output) -> &Conversation {
        match out.events.as_slice() {
            [Event::Conversation { conversation }] => conversation,
            events => panic!("one conversation event, not {events:?}"),
        }
    }

    #[test]
    fn a_codex_agent_asks_for_a_read_when_ready_and_at_each_turns_end() {
        let (mut agent, ready) = codex();
        assert_eq!(ready.read, read("s1"));
        let id = agent.turn("hi");
        assert_eq!(agent.prompt("queued").read, None, "a prompt reads nothing");
        // A waiting prompt goes out at the end, and the read is asked too.
        assert_eq!(agent.end(id, "end_turn").read, read("s1"));
        let id = agent.prompt_id();
        // Any ending: a refusal, an error.
        assert_eq!(agent.end(id, "refusal").read, read("s1"));
        let id = agent.turn("again");
        assert_eq!(agent.feed(&error(id, -32603, "boom")).read, read("s1"));
    }

    #[test]
    fn a_continued_codex_conversation_asks_once_ready() {
        let (mut agent, _) = ready_named("codex-acp", both());
        let id = agent.turn("first");
        agent.end(id, "end_turn");
        agent.exit();
        let init = agent.restart();
        agent.feed(&result(
            init,
            json!({"protocolVersion": 1, "agentCapabilities": both(),
                   "agentInfo": {"name": "codex-acp", "version": "2.13.0"}}),
        ));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        assert_eq!(agent.feed(&result(resume, json!({}))).read, read("s1"));
    }

    /// `agents-usage-copilot`: Copilot asks for its own reads, ready and at
    /// each turn's end, and a continue by `session/load` asks once loaded,
    /// before any prompt.
    #[test]
    fn a_copilot_agent_asks_when_ready_at_each_turns_end_and_once_loaded() {
        let copilot = |session: &str| {
            Some(ReadRequest {
                source: Source::Copilot,
                session: session.into(),
                cwd: "/home/u/src".into(),
            })
        };
        let (mut agent, ready) = ready_named("Copilot", load_only());
        assert_eq!(ready.read, copilot("s1"));
        let id = agent.turn("hi");
        assert_eq!(agent.end(id, "end_turn").read, copilot("s1"));
        agent.exit();
        let init = agent.restart();
        agent.feed(&result(
            init,
            json!({"protocolVersion": 1, "agentCapabilities": load_only(),
                   "agentInfo": {"name": "Copilot", "title": "Copilot", "version": "1.0.124"}}),
        ));
        let load = agent.load_id();
        assert_eq!(agent.feed(&result(load, json!({}))).read, copilot("s1"));
        // Its sums join the conversation under `copilot`.
        let sums = object(json!({"credits_nano": 1_250_000_000_u64, "cost": 1.33, "records": 2}));
        let out = agent.step(Input::Files {
            source: Source::Copilot,
            session: "s1",
            value: sums,
        });
        assert_eq!(conversation(&out).details.files["copilot"]["credits_nano"], 1_250_000_000_u64);
    }

    /// `agents-usage-ledger`, decision 7: Claude's adapter asks for its
    /// transcript, naming the conversation's directory, whose folder holds
    /// it.
    #[test]
    fn a_claude_agent_asks_with_its_conversations_directory() {
        let (mut agent, ready) = ready_named("@agentclientprotocol/claude-agent-acp", json!({}));
        let claude = Some(ReadRequest {
            source: Source::Claude,
            session: "s1".into(),
            cwd: "/home/u/src".into(),
        });
        assert_eq!(ready.read, claude);
        let id = agent.turn("hi");
        assert_eq!(agent.end(id, "end_turn").read, claude);
        let mut elsewhere = Agent::in_dir("/w/my project.v2");
        elsewhere.spawned();
        elsewhere.feed(&result(1, json!({"protocolVersion": 1, "agentCapabilities": {},
            "agentInfo": {"name": "@zed-industries/claude-code-acp", "version": "0.5.0"}})));
        let ready = elsewhere.feed(&result(2, json!({"sessionId": "s2"})));
        assert_eq!(ready.read.map(|read| (read.source, read.cwd)), Some((Source::Claude, "/w/my project.v2".into())));
    }

    #[test]
    fn another_agent_never_asks() {
        let (mut agent, ready) = ready_named("Fake Agent", json!({}));
        assert_eq!(ready.read, None);
        let id = agent.turn("hi");
        assert_eq!(agent.end(id, "end_turn").read, None);
        let (_, ready) = ready_named("codex-acp-beta", json!({}));
        assert_eq!(ready.read, None);
    }

    #[test]
    fn nothing_is_asked_after_a_fault_or_once_the_agent_ended() {
        let (mut agent, _) = codex();
        let id = agent.turn("hi");
        assert_eq!(agent.step(Input::Fault { reason: "boom".into() }).read, None);
        assert_eq!(agent.end(id, "end_turn").read, None);
        let (mut agent, _) = codex();
        agent.turn("hi");
        assert_eq!(agent.exit().read, None);
    }

    #[test]
    fn a_read_replaces_the_sources_entry_once_and_checkpoints() {
        let (mut agent, _) = codex();
        let first = files(&mut agent, "s1", limits(42));
        assert_eq!(conversation(&first).details.files["codex"]["rate_limits"]["primary"]["used_percent"], 42);
        assert_eq!(first.checkpoint, Some(Moment::Read));
        // The same value again sends nothing.
        let same = files(&mut agent, "s1", limits(42));
        assert!(same.events.is_empty() && same.checkpoint.is_none(), "{same:?}");
        // A newer one replaces it whole: no key of the old one stays.
        let mut newer = limits(57);
        newer.remove("timestamp");
        let next = files(&mut agent, "s1", newer);
        let codex = &conversation(&next).details.files["codex"];
        assert_eq!(codex["rate_limits"]["primary"]["used_percent"], 57);
        assert!(codex.get("timestamp").is_none());
        // The rest of the conversation is as it was.
        assert_eq!(conversation(&next).id, "s1");
    }

    #[test]
    fn a_read_for_another_session_or_before_the_conversation_changes_nothing() {
        let (mut agent, _) = codex();
        assert!(files(&mut agent, "s9", limits(42)).events.is_empty());
        let mut starting = Agent::new();
        assert!(files(&mut starting, "s1", limits(42)).events.is_empty());
    }

    #[test]
    fn an_entry_past_its_bound_is_left_out_and_counted() {
        let (mut agent, _) = codex();
        files(&mut agent, "s1", limits(42));
        let big = object(json!({"rate_limits": {"note": "x".repeat(5 * 1024)}}));
        let out = files(&mut agent, "s1", big);
        let kept = conversation(&out);
        assert_eq!(kept.details.omitted, 1);
        assert_eq!(kept.details.files["codex"]["rate_limits"]["primary"]["used_percent"], 42);
        assert_eq!(out.checkpoint, Some(Moment::Read));
        // The same one read again (at the next turn's end) is nothing new:
        // not counted, not sent, no checkpoint.
        let big = object(json!({"rate_limits": {"note": "x".repeat(5 * 1024)}}));
        let again = files(&mut agent, "s1", big);
        assert!(again.events.is_empty() && again.checkpoint.is_none(), "{again:?}");
        // Another one past the bound is counted.
        let bigger = object(json!({"rate_limits": {"note": "y".repeat(5 * 1024)}}));
        assert_eq!(conversation(&files(&mut agent, "s1", bigger)).details.omitted, 2);
        // After one that fits, the first is new again.
        files(&mut agent, "s1", limits(43));
        let big = object(json!({"rate_limits": {"note": "x".repeat(5 * 1024)}}));
        assert_eq!(conversation(&files(&mut agent, "s1", big)).details.omitted, 3);
    }
}
