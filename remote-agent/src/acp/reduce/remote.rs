//! The agent's notices, and Remote Control (OpenSpec change
//! `agents-remote-control`, design decisions 1, 3, and 4).
//!
//! - **A notice** is an entry of the log it was sent for, at its severity's
//!   level: its title, then its description on the next line. The one that
//!   says Remote Control connected is the state instead, and adds nothing.
//! - **The state** is what the agent last said, by [`remote_control`]'s
//!   reading of its words, whoever sent the command. Whatever ends what held
//!   the connection makes it unknown: the agent's process, a clear, a
//!   rewind, and a login it needs. Claude's adapter then connects again on
//!   its own and says so, before or after it answers the request: a clear
//!   forgets the state as its request goes out, a continue as the old
//!   process goes, and a rewind, which may be refused, at its answer unless
//!   the connection was reported meanwhile.
//! - **A change** (`AGENT_REMOTE`) is the agent's own command, sent as a
//!   prompt that is no turn: it is the awaited [`Purpose::RemoteControl`],
//!   as a rewind is its own, so nothing says the agent works, no user entry
//!   is added, and a prompt sent meanwhile waits in the slot untouched until
//!   the change is over, as behind a rewind. The answer's text is collected,
//!   not logged. One that isn't the agent's own words is logged as a
//!   warning, and the state is then unknown: it is never on, or still on,
//!   without the agent having said so. A second stop ends a change the agent
//!   doesn't answer, so that it can't block the session.
//!
//! [`Purpose::RemoteControl`]: crate::acp::rpc::Purpose::RemoteControl
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`), as the rest of the
//! reducer.

use brindle_transcript::{
    AgentTurn, Entry, Event, HoldReason, NoticeLevel, NoticeWeight, RemoteControl, Slot, StopReason, Thread, clean,
    offers_remote_control,
};

use crate::acp::air::AirRecord;
use crate::acp::forms::{AgentNotice, Content, Failure};
use crate::acp::remote_control::{self, Change, Heard, MAX_SAID, Reply};

use super::failures::error_words;
use super::lifecycle::{Ending, Phase};
use super::tools::placeholder;
use super::turn::{StopDid, StopOf, Stopped};
use super::{Answer, Moment, Refused, Step};

/// The warning when a change was answered without a word of it.
pub const UNSAID: &str = "the agent didn't say what came of it, so Remote Control may be on or off";

/// The warning when the command was cancelled: the agent may have asked for
/// the change already, and says nothing of what came of it.
pub const CHANGE_STOPPED: &str = "the change of Remote Control was stopped, so it may be on or off";

/// The warning when what the agent said answers another change.
pub const OPPOSITE: &str = "the agent answered another change of Remote Control, so it may be on or off";

/// The warning when a change's answer was lost while the terminal server
/// restarted.
pub const CHANGE_LOST: &str =
    "the answer about Remote Control was lost while the terminal server restarted; it may be on or off";

/// How the request of a change ended, beside what the agent said.
enum Ended {
    Answered,
    /// Cancelled, by the person's stop or the agent.
    Stopped,
    /// With the agent's error, in its words: it changed nothing.
    Refused(String),
    /// With an answer that can't be read, and why.
    Unread(String),
}

/// What a notice reads: its title, then its description on the next line.
fn notice_text(notice: AgentNotice) -> String {
    let AgentNotice { level: _, title, description } = notice;
    clean(&match description {
        Some(description) if title.trim().is_empty() => description,
        Some(description) => format!("{}\n{description}", title.trim_end()),
        None => title,
    })
}

impl Step<'_> {
    /// The agent's `notice` for `thread`'s log.
    pub(super) fn agent_notice(&mut self, thread: Thread, notice: AgentNotice) {
        self.notice_in(thread, notice.level, NoticeWeight::Normal, notice_text(notice));
    }

    /// The agent's `notice` for the main log, also while a muted replay runs:
    /// ACP's notices are live and never history. One the kept log has already
    /// is counted with the replay instead, so that neither an agent that
    /// replays its notices nor one that says the same at every load has it
    /// there twice.
    pub(super) fn main_notice(&mut self, notice: AgentNotice) {
        if self.muted_replay() {
            let (level, said) = (notice.level, super::text::bound(notice_text(notice.clone())));
            let kept = self.s.transcript.entries().any(|(_, entry)| {
                matches!(entry, Entry::Notice { level: at, text, .. } if *at == level && *text == said)
            });
            if kept && self.mute() {
                return;
            }
        }
        self.agent_notice(Thread::Main, notice);
    }

    /// Whether `notice`, sent for ACP session `session`, is that Remote
    /// Control connected, which is then the state: also during a load, as
    /// ACP's notices are live and never replayed. While a clear's new
    /// conversation opens, one for the old conversation says nothing of it.
    pub(super) fn connects(&mut self, session: &str, notice: &AgentNotice) -> bool {
        let Some(heard) = remote_control::of_notice(&notice.title, notice.description.as_deref()) else {
            return false;
        };
        let left = matches!(&self.s.phase, Phase::Creating { clearing: Some(clearing), .. } if clearing.old == session);
        if !left {
            self.connected(heard);
        }
        true
    }

    /// The agent reported that Remote Control connected: the state, or while
    /// a change is out, what it goes back to if it isn't made.
    fn connected(&mut self, heard: Heard) {
        self.s.rpc.connected_meanwhile();
        match self.s.rpc.remote_control_mut() {
            Some(change) => change.before = Some(heard),
            None => self.remote_is(Some(heard.into())),
        }
    }

    /// The state is `state`, sent when it changes it.
    fn remote_is(&mut self, state: Option<RemoteControl>) {
        if self.s.transcript.remote_control() != state.as_ref() {
            self.emit(Event::RemoteControl { state });
        }
    }

    /// What held the connection is gone: nothing is known of it, and a
    /// change out is never answered.
    pub(super) fn forget_remote(&mut self) {
        self.s.rpc.forget_remote_control();
        self.remote_is(None);
    }

    /// `AGENT_REMOTE` (decision 4): the agent's command goes out, and the
    /// state is changing until it answers. Refused, asking nothing, unless
    /// the agent offers it, is ready, and does nothing else. A prompt in the
    /// slot that goes on its own goes first; a held one stays held.
    pub(super) fn change_remote(&mut self, on: bool) -> Result<(), Refused> {
        let session = self.readiness()?;
        if !offers_remote_control(self.s.transcript.commands()) {
            return Err(Refused::RemoteNotOffered);
        }
        if self.changing_remote() {
            return Err(Refused::RemoteChanging);
        }
        if self.manage_busy() {
            return Err(Refused::ManageBusy);
        }
        if self.occupied() {
            return Err(Refused::Working);
        }
        match self.s.transcript.slot() {
            Slot::Empty | Slot::Held { .. } => {}
            Slot::Waiting { .. } => return Err(Refused::AlreadyQueued),
            Slot::Sending { .. } => return Err(Refused::WithTheAgent),
        }
        let change = Change::new(on, Heard::of(self.s.transcript.remote_control()));
        let text = remote_control::command(on);
        let Some(line) = self.s.rpc.change_remote_control(&session, &text, change, self.s.room) else {
            return Err(Refused::Working);
        };
        self.remote_is(Some(RemoteControl::Changing { on }));
        // The answer has no message id, so nothing said after it goes on
        // what was said before it.
        self.s.process.run = None;
        self.out.stdin.extend(line);
        self.mark(Moment::BeforeRequest);
        Ok(())
    }

    /// Whether a change is out.
    pub(super) fn changing_remote(&self) -> bool {
        self.s.rpc.remote_control().is_some()
    }

    /// Takes `content` of an agent message in the main log as the answer to
    /// a change that is out, saying whether it did. The message has no id,
    /// as the command's answer never has: one with an id is the agent's own,
    /// which it can write with no prompt out. What it says in a turn of its
    /// own meanwhile is its conversation's too.
    pub(super) fn heard_of_change(&mut self, content: &Content) -> bool {
        if self.s.transcript.agent_turn() != AgentTurn::Idle {
            return false;
        }
        let Some(change) = self.s.rpc.remote_control_mut() else {
            return false;
        };
        match content {
            Content::Text(text) => change.hear(&clean(text)),
            Content::Link { uri, .. } => change.hear(&clean(uri)),
            Content::Other(what) => change.hear(placeholder(*what)),
        }
        true
    }

    /// Whether `content`, of an agent message with no id, is the late answer
    /// to a change that a second stop ended: the agent's own words that it is
    /// on or off, with nothing out that they could answer. It adds nothing,
    /// and is no news of the state, which a change since may have set; one it
    /// contradicts is unknown.
    pub(super) fn heard_too_late(&mut self, content: &Content) -> bool {
        let Content::Text(text) = content else {
            return false;
        };
        let answers_nothing = self.readiness().is_ok()
            && !self.occupied()
            && !self.changing_remote()
            && offers_remote_control(self.s.transcript.commands());
        let Some(Reply::Is(late)) = remote_control::of_reply(&clean(text)).filter(|_| answers_nothing) else {
            return false;
        };
        if Heard::of(self.s.transcript.remote_control()).is_some_and(|heard| heard.is_on() != late.is_on()) {
            self.remote_is(None);
        }
        true
    }

    /// The person's stop while a change is out and no turn runs (decision
    /// 4): the agent is told once, and its answer still ends the change. A
    /// waiting prompt is held, as at any stop. Whether this is the first.
    pub(super) fn stop_change(&mut self) -> bool {
        self.s.rpc.remote_control_mut().is_some_and(|change| !std::mem::replace(&mut change.stopped, true))
    }

    /// A second stop of a change the agent hasn't answered (decision 4): it
    /// is over here, as if answered cancelled, and its late answer is to no
    /// request. A waiting prompt is held, and the agent asked once more,
    /// unless a turn of its own is stopped by the same press (`stopping`, or
    /// one that runs), whose own stop does both. Whether nothing is left to
    /// stop.
    pub(super) fn end_stopped_change(&mut self, stopping: bool) -> bool {
        let alone = !stopping && self.s.transcript.agent_turn() == AgentTurn::Idle;
        if alone {
            self.out.stop = Some(Stopped { of: StopOf::RemoteControl, did: StopDid::AskedAgain });
            self.stopped_now();
        }
        if matches!(self.s.transcript.slot(), Slot::Waiting { .. }) {
            self.hold_unsent(HoldReason::Cancelled);
        }
        if alone && let Some(session) = self.s.conversation_id().map(str::to_owned) {
            self.write_cancel(&session);
        }
        if let Some(change) = self.s.rpc.forget_remote_control() {
            self.change_over(change, Ended::Stopped);
        }
        // Blocked on a request that came while the change was out, which the
        // cancel answered.
        if alone && self.running() {
            self.end_unprompted();
        }
        alone
    }

    /// The agent's answer to a change (decision 4): the state its words say,
    /// or what it was when they say it couldn't be changed; for anything
    /// else it is unknown. Whatever isn't a plain "it is on" or "it is off"
    /// is shown. Then a prompt that waited goes out.
    pub(super) fn remote_answered(&mut self, change: Change, result: Answer<'_>) {
        let mut login = None;
        let ended = match result {
            Answer::Result(value) => match self.s.rpc.dialect().prompt_result(&value) {
                Ok(answered) => {
                    if let AirRecord::Read(failure) = answered.failure {
                        self.record_failure(failure);
                    }
                    if answered.stop == StopReason::Cancelled { Ended::Stopped } else { Ended::Answered }
                }
                Err(_) => Ended::Unread("isn't one Brindle can read".to_owned()),
            },
            Answer::Unread(unread) => Ended::Unread(unread.cause()),
            Answer::Error(error) => {
                if self.s.rpc.dialect().failure(error) == Failure::AuthRequired {
                    login = Some(error);
                }
                Ended::Refused(error_words(error))
            }
        };
        self.change_over(change, ended);
        if let Some(error) = login {
            return self.needs_login_here(error);
        }
        self.send_waiting();
    }

    /// A change that ended as `ended`: the state after it, and the warnings.
    fn change_over(&mut self, change: Change, ended: Ended) {
        // As at a turn's end.
        self.s.process.run = None;
        let (said, reply) = (change.said.trim(), change.reply());
        let state = match (&reply, &ended) {
            (Some(Reply::Is(heard)), _) => Some(heard.clone()),
            (Some(Reply::Unchanged), _) => change.before.clone(),
            // An error with nothing said changed nothing, unless it is what
            // the person's stop came to.
            (None, Ended::Refused(_)) if said.is_empty() && !change.stopped => change.before.clone(),
            (Some(Reply::Opposite), _)
            | (None, Ended::Refused(_) | Ended::Answered | Ended::Stopped | Ended::Unread(_)) => None,
        };
        self.remote_is(state.map(RemoteControl::from));
        let plain = matches!(reply, Some(Reply::Is(_)));
        if reply == Some(Reply::Opposite) {
            // Not its words, which may have the session's link.
            self.warn(OPPOSITE.to_owned());
        } else if !plain && !said.is_empty() {
            let cut = if change.cut { "…" } else { "" };
            self.warn(format!("{said}{cut}"));
        }
        match ended {
            Ended::Refused(words) if change.stopped => self.warn(format!("{CHANGE_STOPPED}: {words}")),
            Ended::Refused(words) => self.warn(format!("the agent didn't change Remote Control: {words}")),
            Ended::Unread(cause) => self.warn(format!("the agent's answer about Remote Control {cause}")),
            Ended::Stopped if !plain => self.warn(CHANGE_STOPPED.to_owned()),
            Ended::Answered if !plain && said.is_empty() => self.warn(UNSAID.to_owned()),
            Ended::Stopped | Ended::Answered => {}
        }
        self.mark(Moment::RemoteControl);
    }

    fn warn(&mut self, words: String) {
        self.notice(NoticeLevel::Warning, NoticeWeight::Normal, words);
    }

    /// A change's answer lost with the holder's tail: nothing is known, and
    /// a prompt that waited goes out.
    pub(super) fn remote_lost(&mut self) {
        if self.s.rpc.forget_remote_control().is_none() {
            return;
        }
        self.remote_is(None);
        self.warn(CHANGE_LOST.to_owned());
        self.send_waiting();
    }

    /// A prompt's turn ended as `ending`, or was lost with none (decision
    /// 3): when the prompt was the command a person typed, its answer is the
    /// state too, and stays in the log. The last prompt's own words and what
    /// the agent said after them are read from the log, so nothing more is
    /// kept while it runs.
    pub(super) fn typed_remote_ended(&mut self, ending: Option<&Ending>) {
        if !offers_remote_control(self.s.transcript.commands()) {
            return;
        }
        let Some(change) = self.typed_change() else {
            return;
        };
        let silent = change.said.trim().is_empty();
        match change.reply() {
            Some(Reply::Is(heard)) => self.remote_is(Some(heard.into())),
            Some(Reply::Unchanged) => {}
            // Refused with an error, whose words are the turn's end. Not an
            // answer that couldn't be read: the change may have been made.
            None if silent && matches!(ending, Some(Ending::Error(_) | Ending::Refused(..))) => {}
            Some(Reply::Opposite) | None => {
                self.remote_is(None);
                if silent && matches!(ending, Some(Ending::Stop(StopReason::Cancelled))) {
                    self.warn(CHANGE_STOPPED.to_owned());
                }
            }
        }
    }

    /// What the agent said since the log's last prompt, when that is the
    /// command alone.
    fn typed_change(&self) -> Option<Change> {
        let mut said = Vec::new();
        let mut asked = None;
        let mut len = 0usize;
        for (_, entry) in self.s.transcript.entries().rev() {
            match entry {
                Entry::User { text, attachments, steered: false, .. } => {
                    asked = remote_control::asked_by(text).filter(|_| attachments.is_empty());
                    break;
                }
                Entry::Agent { text, .. } => {
                    len = len.saturating_add(text.len());
                    said.push(text.as_str());
                    // Far past the command's answer: it wasn't that.
                    if len > MAX_SAID {
                        break;
                    }
                }
                Entry::User { steered: true, .. }
                | Entry::Thought { .. }
                | Entry::Relayed { .. }
                | Entry::Tool { .. }
                | Entry::Permission { .. }
                | Entry::Question { .. }
                | Entry::Notice { .. }
                | Entry::Failure(_)
                | Entry::Sent { .. }
                | Entry::Subagent { .. }
                | Entry::SubagentMessage { .. }
                | Entry::Compaction { .. } => {}
            }
        }
        let mut change = Change::new(asked?, None);
        said.into_iter().rev().for_each(|text| change.hear(text));
        Some(change)
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{self, Value, json};
    use brindle_transcript::{AgentState, Continuation, EntryId, RemoteLink, TEXT_CHUNK, TurnState};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    /// Task 2.1's captures.
    const STARTED: &str = include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.119.2-remote-control.log");
    const LOADED: &str = include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.119.2-remote-control-rewind.log");

    const LINK: &str = "https://claude.ai/code/session_MASKED";

    fn on() -> Option<RemoteControl> {
        on_at(LINK)
    }

    fn on_at(link: &str) -> Option<RemoteControl> {
        let link = RemoteLink::parse(link);
        assert!(link.is_some());
        Some(RemoteControl::On { link })
    }

    fn changing(on: bool) -> Option<RemoteControl> {
        Some(RemoteControl::Changing { on })
    }

    fn state(agent: &Agent) -> Option<RemoteControl> {
        agent.s.transcript.remote_control().cloned()
    }

    fn offer(hint: &str) -> String {
        update(json!({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": "compact", "description": "Compact"},
            {"name": "remote-control", "description": "Continue elsewhere", "input": {"hint": hint}}]}))
    }

    fn told(session: &str, notice: Value) -> String {
        let mut update = notice;
        update["sessionUpdate"] = json!("notice");
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})
            .to_string()
    }

    /// The notice that it connected, with `link`, for ACP session `session`.
    fn connected_in(session: &str, link: &str) -> String {
        told(session, json!({"severity": "info", "title": "Remote Control connected",
            "description": format!("Continue this session from claude.ai/code or the Claude mobile app: {link}\nRun /remote-control off to disconnect.")}))
    }

    fn connected() -> String {
        connected_in("s1", LINK)
    }

    const IS_OFF: &str = "Remote Control is off. Run /remote-control to reconnect.";

    fn is_on() -> String {
        format!("Remote Control is active. Continue this session from claude.ai/code or the Claude mobile app:\n\n{LINK}\n\nRun /remote-control off to disconnect.")
    }

    /// Ready, offering the command.
    fn offering() -> Agent {
        let mut agent = Agent::ready();
        agent.feed(&offer("[session name | off]"));
        agent
    }

    fn change(agent: &mut Agent, on: bool) -> Output {
        agent.cmd(Command::RemoteControl { on })
    }

    /// Asked `on`, whose request's id it gives.
    fn asked(agent: &mut Agent, on: bool) -> u64 {
        let out = change(agent, on);
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest), "kept before it goes");
        assert_eq!(state(agent), changing(on));
        agent.prompt_id()
    }

    fn sent_prompts(agent: &Agent) -> Vec<String> {
        let prompts = agent.sent.iter().filter(|line| line["method"] == "session/prompt");
        prompts.map(|line| line["params"]["prompt"][0]["text"].as_str().unwrap_or_default().to_owned()).collect()
    }

    // --- the captures ------------------------------------------------------

    /// How a capture's `/remote-control`s are played.
    #[derive(Clone, Copy, PartialEq)]
    enum Played {
        /// As the person's typed prompts.
        Typed,
        /// As a client's changes.
        Changed,
    }

    /// Plays `log`, whose commands go as `how` says, giving the agent and the
    /// state after each of its commands, its notices, and its rewind.
    fn play(log: &str, how: Played) -> (Agent, Vec<Option<RemoteControl>>) {
        let mut agent = Agent::new();
        let mut ids: std::collections::BTreeMap<u64, u64> = std::collections::BTreeMap::new();
        let mut states = Vec::new();
        for line in log.lines() {
            if let Some(line) = line.strip_prefix("c>a\t") {
                let line: Value = serde_json::from_str(line).expect("JSON");
                let id = line["id"].as_u64();
                let text = line["params"]["prompt"][0]["text"].as_str().unwrap_or_default();
                let mine = match line["method"].as_str() {
                    Some("initialize") if log == STARTED => {
                        agent.spawned();
                        Some(1)
                    }
                    Some("initialize") => {
                        let mut conversation = conversation_s1(Continuation::Load);
                        conversation.id = "00000000-0000-0000-0000-000000000001".into();
                        agent.s = AgentSession::continuing(conversation, "0.3.0".into(), PathStyle::Windows);
                        agent.spawned();
                        Some(1)
                    }
                    Some("session/new") => agent.last("session/new")["id"].as_u64(),
                    Some("session/load") => Some(agent.load_id()),
                    Some("session/prompt") if text.starts_with("/remote-control") => {
                        let running = agent.s.unanswered();
                        let before = state(&agent);
                        match how {
                            Played::Typed if running => None,
                            Played::Typed => Some(agent.turn(text)),
                            Played::Changed => {
                                let out = change(&mut agent, text == "/remote-control");
                                if running {
                                    assert_eq!(out.reply, Some(Err(Refused::Working)));
                                    assert!(out.stdin.is_empty() && out.events.is_empty());
                                    assert_eq!(state(&agent), before);
                                    None
                                } else {
                                    assert_eq!(out.reply, Some(Ok(())), "{text}");
                                    Some(agent.prompt_id())
                                }
                            }
                        }
                    }
                    Some("session/prompt") => Some(agent.turn(text)),
                    Some("session/cancel") => {
                        agent.cmd(Command::Cancel);
                        None
                    }
                    Some("_session/rewind") => {
                        let entry = agent.s.transcript.entries().rev().find(|(_, entry)| entry.point().is_some());
                        let entry = entry.expect("a point").0;
                        assert_eq!(agent.cmd(Command::Rewind { req: 7, entry }).reply, Some(Ok(())));
                        agent.last("_session/rewind")["id"].as_u64()
                    }
                    // Brindle asked for none of these here.
                    Some("session/list" | "session/set_config_option" | "session/close") => None,
                    other => panic!("{other:?}"),
                };
                if let (Some(id), Some(mine)) = (id, mine) {
                    ids.insert(id, mine);
                }
            } else if let Some(line) = line.strip_prefix("a>c\t") {
                let mut line: Value = serde_json::from_str(line).expect("JSON");
                if let Some(id) = line["id"].as_u64() {
                    let Some(mine) = ids.get(&id) else { continue };
                    line["id"] = json!(mine);
                }
                agent.feed(&line.to_string());
                let answers = line.get("id").is_some() && *agent.turn_state() != TurnState::Working;
                if (answers && matches!(agent.s.phase(), Phase::Ready { .. })) || line["params"]["update"]["sessionUpdate"] == "notice" {
                    states.push(state(&agent));
                }
            }
        }
        (agent, states)
    }

    fn off() -> Option<RemoteControl> {
        Some(RemoteControl::Off)
    }

    /// Task 2.5 over the first capture: the session connects as it starts,
    /// and each change leaves the state the agent answered with, the log
    /// holding nothing of any but the one real turn's.
    #[test]
    fn the_captured_changes_set_the_state_and_leave_no_entry() {
        let (agent, states) = play(STARTED, Played::Changed);
        assert_eq!(states, [None, on(), off(), on(), on(), off(), off(), on(), on(), on(), off()]);
        assert_eq!(agent.entries().len(), 2, "{:?}", agent.entries());
        assert!(matches!(agent.entries().as_slice(), [Entry::User { text, .. }, Entry::Agent { text: said, .. }]
            if text == "Reply with the word ok" && said == "ok"));
        assert_eq!(sent_prompts(&agent).len(), 9, "the one during the turn wasn't sent");
    }

    /// Task 2.4 over the same capture, the commands typed: the states are the
    /// same, and each answer, which has no message id, is an entry of its
    /// own after its prompt's.
    #[test]
    fn the_captured_commands_typed_set_the_state_and_stay_in_the_log() {
        let (agent, states) = play(STARTED, Played::Typed);
        assert_eq!(states, [None, on(), off(), on(), on(), off(), off(), on(), on(), on(), off()]);
        let kinds: Vec<&str> = agent.entries().iter().map(entry_kind).collect();
        assert_eq!(kinds, ["user", "agent"].repeat(9));
        for pair in agent.entries().chunks(2) {
            let [Entry::User { text: asked, .. }, Entry::Agent { text: said, .. }] = pair else { panic!("{pair:?}") };
            match asked.as_str() {
                "/remote-control" => assert_eq!(*said, is_on()),
                "/remote-control off" => assert_eq!(said, IS_OFF),
                other => assert_eq!((other, said.as_str()), ("Reply with the word ok", "ok")),
            }
        }
    }

    /// Tasks 2.4 and 2.5 over the second: a load is told it connected after
    /// its answer; the rewind ends the connection, and the notice after its
    /// answer says it is on again; and a cancelled `off` leaves it unknown.
    #[test]
    fn the_captured_load_rewind_and_cancel_leave_what_was_heard() {
        for how in [Played::Changed, Played::Typed] {
            let (agent, states) = play(LOADED, how);
            let after = |n: usize| states[n].clone();
            // The load's answer and its notice; `/remote-control`; the turn.
            assert_eq!([after(0), after(1), after(2), after(3)], [None, on(), on(), on()]);
            // The rewind's answer, then its notice; `/remote-control`.
            assert_eq!([after(4), after(5), after(6)], [None, on(), on()]);
            // The cancelled `off`, then the two that were answered.
            assert_eq!([after(7), after(8), after(9)], [None, off(), off()]);
            assert_eq!(states.len(), 10);
            assert!(agent.notices().contains(&CHANGE_STOPPED.to_owned()), "{:?}", agent.notices());
        }
    }

    // --- notices -----------------------------------------------------------

    /// Task 2.3: a notice is an entry at its severity's level, its title and
    /// then its description, cleaned and bounded; it starts no turn, and the
    /// agent's next chunk is an entry of its own.
    #[test]
    fn a_notice_is_kept_at_its_level() {
        let mut agent = Agent::ready();
        agent.turn("hi");
        agent.feed(&said("Hel"));
        let out = agent.feed(&told("s1", json!({"severity": "warning", "title": "MCP server \"docs\" failed to start",
            "description": "Its tools are unavailable.\u{1b}[31m"})));
        assert_eq!(shape(&out.events), ["added notice"]);
        assert_eq!(
            agent.last_entry().1,
            Entry::Notice {
                level: NoticeLevel::Warning,
                weight: NoticeWeight::Normal,
                text: "MCP server \"docs\" failed to start\nIts tools are unavailable.\u{fffd}[31m".into()
            }
        );
        agent.feed(&said("lo"));
        assert_eq!(agent.entries().len(), 4);
        for (severity, level) in [("info", NoticeLevel::Info), ("error", NoticeLevel::Error), ("celebration", NoticeLevel::Info)] {
            agent.feed(&told("s1", json!({"severity": severity, "title": "Done"})));
            assert_eq!(agent.last_entry().1, Entry::Notice { level, weight: NoticeWeight::Normal, text: "Done".into() });
        }
        agent.feed(&told("s1", json!({"severity": "info", "description": "Only this"})));
        assert_eq!(agent.notices().last().map(String::as_str), Some("Only this"));
        agent.feed(&told("s1", json!({"severity": "info", "title": "é".repeat(TEXT_CHUNK), "description": "D"})));
        let long = agent.notices().pop().expect("a notice");
        assert!(long.len() <= TEXT_CHUNK && long.len() > TEXT_CHUNK - 2);
        // One for a session that isn't known is dropped.
        let entries = agent.entries().len();
        agent.feed(&told("s9", json!({"severity": "error", "title": "Elsewhere"})));
        agent.feed(&connected_in("s9", LINK));
        assert_eq!((agent.entries().len(), state(&agent)), (entries, None));
    }

    /// A start that failed says so in the log, and nothing is known.
    #[test]
    fn a_failed_start_is_a_warning_and_no_state() {
        let mut agent = offering();
        agent.feed(&told("s1", json!({"severity": "warning", "title": "Could not start Remote Control",
            "description": "Disabled by policy"})));
        assert_eq!(state(&agent), None);
        assert_eq!(agent.notices(), ["Could not start Remote Control\nDisabled by policy"]);
    }

    /// Decision 1: a notice while a muted replay runs is live, so it is an
    /// entry; one the kept log has already is the replay's, or said again at
    /// this load, and is counted instead.
    #[test]
    fn a_notice_during_a_muted_load_is_kept_and_never_twice() {
        const FAILED: &str = "Could not start Remote Control\nDisabled by policy";
        let failed = told("s1", json!({"severity": "warning", "title": "Could not start Remote Control",
            "description": "Disabled by policy"}));
        let mut agent = Agent::muted_load();
        agent.feed(&failed);
        agent.feed(&failed);
        let counted = |agent: &Agent| agent.notices().iter().filter(|text| *text == FAILED).count();
        assert_eq!(counted(&agent), 1);
        let id = agent.load_id();
        agent.feed(&result(id, json!({})));
        assert_eq!(agent.notices().last().map(String::as_str), Some("conversation continued; the agent's replay of 1 update wasn't shown"));
        assert_eq!(counted(&agent), 1);
        // Outside a replay the same words are said again, each live.
        agent.feed(&failed);
        assert_eq!(counted(&agent), 2);
    }

    /// Task 2.4: connected is the state, with no entry, sent once; another
    /// site's link is left out.
    #[test]
    fn a_connected_notice_is_the_state_and_no_entry() {
        let mut agent = offering();
        let out = agent.feed(&connected());
        assert_eq!(shape(&out.events), ["remote on"]);
        assert!(agent.entries().is_empty());
        assert_eq!(state(&agent), on());
        assert!(agent.feed(&connected()).events.is_empty(), "nothing new");
        agent.feed(&connected_in("s1", "https://example.com/session_1"));
        assert_eq!(state(&agent), Some(RemoteControl::On { link: None }));
    }

    /// A subagent's notice is in its own log, whatever it says.
    #[test]
    fn a_subagents_notice_is_its_logs() {
        let mut agent = offering();
        agent.feed(&update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "a1", "name": "a1", "task": "t"})));
        let entries = agent.entries().len();
        agent.feed(&connected_in("a1", LINK));
        agent.feed(&told("a1", json!({"severity": "error", "title": "T"})));
        assert_eq!((state(&agent), agent.entries().len()), (None, entries));
        let log = agent.s.thread_log(ThreadId(1)).expect("its log");
        let notices = log.entries().filter(|(_, entry)| matches!(entry, Entry::Notice { .. })).count();
        assert_eq!(notices, 2);
    }

    // --- what ends the connection ------------------------------------------

    /// On when a turn of a managing agent is done, so it can be rewound.
    fn on_and_rewindable() -> (Agent, EntryId) {
        let mut agent = Agent::managing();
        agent.feed(&offer("[session name | off]"));
        agent.feed(&connected());
        assert_eq!(state(&agent), on());
        let entry = agent.user_entry("two");
        (agent, entry)
    }

    /// Decision 3, the rewind: a notice before its answer or after it leaves
    /// it on with the new link; with neither, nothing is known; a refused
    /// one leaves it as it was.
    #[test]
    fn a_rewind_forgets_the_state_whichever_comes_first() {
        const AGAIN: &str = "https://claude.ai/code/session_2";
        for before in [true, false] {
            let (mut agent, entry) = on_and_rewindable();
            agent.cmd(Command::Rewind { req: 7, entry });
            let id = agent.last("_session/rewind")["id"].as_u64().expect("an id");
            if before {
                agent.feed(&connected_in("s1", AGAIN));
                // Kept through a core restart too.
                agent.s = agent.round_trip();
            }
            agent.feed(&result(id, json!({"rewound": true})));
            if !before {
                assert_eq!(state(&agent), None);
                agent.feed(&connected_in("s1", AGAIN));
            }
            assert_eq!(state(&agent), on_at(AGAIN), "before: {before}");
        }
        let (mut agent, entry) = on_and_rewindable();
        agent.cmd(Command::Rewind { req: 7, entry });
        let id = agent.last("_session/rewind")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"rewound": false, "reason": "busy"})));
        assert_eq!(state(&agent), on(), "refused: nothing changed");
        agent.cmd(Command::Rewind { req: 8, entry });
        agent.step(Input::OutputLost);
        assert_eq!(state(&agent), None, "it may have rewound");
    }

    /// Decision 3, the clear: the new conversation's notice before the
    /// answer or after it is the state, and the old one's is nothing.
    #[test]
    fn a_clear_forgets_the_state_whichever_comes_first() {
        const NEW: &str = "https://claude.ai/code/session_2";
        for before in [true, false] {
            let mut agent = offering();
            agent.turn("hi");
            let id = agent.prompt_id();
            agent.end(id, "end_turn");
            agent.feed(&connected());
            assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
            assert_eq!(state(&agent), None, "forgotten as it goes out");
            agent.feed(&connected());
            assert_eq!(state(&agent), None, "the old conversation's");
            if before {
                agent.feed(&connected_in("s2", NEW));
            }
            let id = agent.last("session/new")["id"].as_u64().expect("an id");
            agent.feed(&result(id, json!({"sessionId": "s2"})));
            assert_eq!(state(&agent), if before { on_at(NEW) } else { None });
            assert!(matches!(agent.s.phase(), Phase::Ready { session } if session == "s2"));
            agent.feed(&connected_in("s2", NEW));
            assert_eq!(state(&agent), on_at(NEW));
        }
    }

    /// Decision 3, a continue by load, its replay muted or shown: the
    /// process's end makes it unknown, and the notice counts before the
    /// load's answer or after it.
    #[test]
    fn a_continue_forgets_the_state_whichever_comes_first() {
        let mut ended = Agent::ready_offering(load_only());
        ended.feed(&connected());
        assert_eq!(state(&ended), on());
        let out = ended.exit();
        assert_eq!(state(&ended), None);
        assert!(shape(&out.events).contains(&"remote unknown".to_owned()));
        for load in [Agent::muted_load, Agent::shown_load] {
            for before in [true, false] {
                let mut agent = load();
                assert_eq!(state(&agent), None);
                if before {
                    agent.feed(&connected());
                    assert_eq!(state(&agent), on());
                }
                let id = agent.load_id();
                agent.feed(&result(id, json!({})));
                if !before {
                    assert_eq!(state(&agent), None);
                    agent.feed(&connected());
                }
                assert_eq!(state(&agent), on(), "before: {before}");
                assert!(!agent.notices().iter().any(|text| text.contains("Remote Control")), "{:?}", agent.notices());
            }
        }
    }

    /// A lost holder, a failed handling, and a login the agent needs each
    /// make it unknown.
    #[test]
    fn whatever_ends_what_held_it_makes_it_unknown() {
        let on_now = || {
            let mut agent = offering();
            agent.feed(&connected());
            agent
        };
        let mut agent = on_now();
        agent.step(Input::Lost { message: "gone" });
        assert_eq!(state(&agent), None);
        let mut agent = on_now();
        agent.step(Input::Fault { reason: "a bug".into() });
        assert_eq!(state(&agent), None);
        let mut agent = on_now();
        let id = agent.turn("hi");
        agent.feed(&error(id, AUTH_REQUIRED, "Log in"));
        assert_eq!(state(&agent), None);
    }

    // --- typed ---------------------------------------------------------------

    /// Decision 3: refused with an error, or in the agent's words, a typed
    /// command leaves the state; answered with other words, or stopped with
    /// none, it is unknown.
    #[test]
    fn a_typed_command_leaves_only_what_was_heard() {
        const BUSY: &str =
            "Invalid request: Remote Control can't be changed while Claude is working. Try again when the turn ends.";
        assert!(STARTED.contains(BUSY), "as captured");
        let typed = |answer: &dyn Fn(&mut Agent, u64)| {
            let mut agent = offering();
            agent.feed(&connected());
            let id = agent.turn("/remote-control off");
            answer(&mut agent, id);
            agent
        };
        let agent = typed(&|agent, id| drop(agent.feed(&error(id, -32600, BUSY))));
        assert_eq!((state(&agent), agent.turn_state().clone()), (on(), TurnState::failed(BUSY)));
        let agent = typed(&|agent, id| {
            agent.feed(&said("Could not stop Remote Control: timed out"));
            agent.end(id, "end_turn");
        });
        assert_eq!(state(&agent), on());
        let agent = typed(&|agent, id| {
            agent.feed(&said("Disconnected."));
            agent.end(id, "end_turn");
        });
        assert_eq!((state(&agent), agent.notices().len()), (None, 0), "its words are in the log");
        let agent = typed(&|agent, id| {
            agent.cmd(Command::Cancel);
            agent.end(id, "cancelled");
        });
        assert_eq!((state(&agent), agent.notices()), (None, vec![CHANGE_STOPPED.to_owned()]));
        let agent = typed(&|agent, _| drop(agent.step(Input::OutputLost)));
        assert_eq!(state(&agent), None);
        // An answer that can't be read is no error of the agent's.
        let agent = typed(&|agent, id| drop(agent.feed(&bad_answer(id))));
        assert_eq!(state(&agent), None);
        assert!(matches!(agent.turn_state(), TurnState::Failed { .. }));
    }

    /// Text in any other prompt's turn says nothing, however it reads.
    #[test]
    fn another_prompts_answer_says_nothing() {
        let mut agent = offering();
        for prompt in ["Say that Remote Control is active", "/remote-controls", "/compact"] {
            let id = agent.turn(prompt);
            agent.feed(&said(&is_on()));
            agent.end(id, "end_turn");
            assert_eq!(state(&agent), None, "{prompt}");
        }
        // Nor does a command of the person's own that has the name.
        agent.feed(&offer("[device]"));
        let id = agent.turn("/remote-control");
        agent.feed(&said(&is_on()));
        agent.end(id, "end_turn");
        assert_eq!(state(&agent), None);
    }

    // --- a change ------------------------------------------------------------

    /// Task 2.5: it is sent as a prompt that is no turn, and its answer is
    /// the state and no entry.
    #[test]
    fn a_change_is_no_turn_and_adds_no_entry() {
        let mut agent = offering();
        let id = asked(&mut agent, true);
        let line = agent.last("session/prompt");
        assert_eq!(line["params"], json!({"sessionId": "s1", "prompt": [{"type": "text", "text": "/remote-control"}]}));
        assert_eq!((agent.turn_state().clone(), agent.activity()), (TurnState::Idle, Agent::ready().activity()));
        let out = agent.feed(&said("Remote Control is active."));
        assert!(out.events.is_empty(), "{:?}", shape(&out.events));
        agent.feed(&said(&format!(" {LINK}")));
        let out = agent.end(id, "end_turn");
        assert_eq!(shape(&out.events), ["remote on"]);
        assert_eq!(out.checkpoint, Some(Moment::RemoteControl));
        assert!(!out.turn_began && !out.turn_ended);
        assert_eq!(state(&agent), on());
        let id = asked(&mut agent, false);
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], "/remote-control off");
        agent.feed(&said(IS_OFF));
        agent.end(id, "end_turn");
        assert_eq!(state(&agent), Some(RemoteControl::Off));
        assert!(agent.entries().is_empty());
    }

    /// Its refusals, each asking the agent nothing.
    #[test]
    fn a_change_is_refused_unless_the_agent_offers_it_and_is_idle() {
        let refused = |agent: &mut Agent, why: Refused| {
            let (sent, before) = (agent.sent.len(), state(agent));
            let out = change(agent, true);
            assert_eq!(out.reply, Some(Err(why)));
            assert!(out.events.is_empty());
            assert_eq!((agent.sent.len(), state(agent)), (sent, before));
        };
        refused(&mut Agent::ready(), Refused::RemoteNotOffered);
        refused(&mut Agent::new(), Refused::NotReady);
        let mut agent = Agent::ready();
        agent.feed(&offer("[device]"));
        refused(&mut agent, Refused::RemoteNotOffered);
        let mut agent = offering();
        let id = agent.turn("hi");
        refused(&mut agent, Refused::Working);
        agent.prompt("queued");
        refused(&mut agent, Refused::Working);
        agent.end(id, "refusal");
        assert!(matches!(agent.slot(), Slot::Held { .. }));
        asked(&mut agent, true);
        assert!(matches!(agent.slot(), Slot::Held { .. }), "a held prompt stays held");
        refused(&mut agent, Refused::RemoteChanging);
        // One waiting for room goes first.
        let mut agent = offering();
        agent.s.room = 64;
        agent.prompt("a prompt longer than the room left for it");
        refused(&mut agent, Refused::AlreadyQueued);
        let mut agent = offering();
        agent.s.room = 64;
        refused(&mut agent, Refused::Working);
        assert_eq!(Refused::Working.to_string(), "the agent is working");
        assert_eq!(Refused::RemoteNotOffered.to_string(), "the agent has no Remote Control");
        // Nor while the agent works on its own.
        let mut agent = offering();
        agent.feed(&update(json!({"sessionUpdate": "session_info_update", "_meta": {"codex": {"threadStatus": {"type": "active"}}}})));
        refused(&mut agent, Refused::Working);
    }

    /// What isn't the agent's plain answer: its state after, and what is
    /// shown. It was on before each.
    #[test]
    fn whatever_isnt_a_plain_answer_is_shown() {
        type Answers = fn(&mut Agent, u64);
        let cases: [(&str, Answers, Option<RemoteControl>, Vec<String>); 8] = [
            (
                "a refusal in its words",
                |agent, id| {
                    agent.feed(&said("Could not stop Remote Control: disabled by your organization"));
                    agent.end(id, "end_turn");
                },
                on(),
                vec!["Could not stop Remote Control: disabled by your organization".into()],
            ),
            (
                "an error",
                |agent, id| drop(agent.feed(&error(id, -32600, "Invalid request: Remote Control can't be changed while Claude is working."))),
                on(),
                vec!["the agent didn't change Remote Control: Invalid request: Remote Control can't be changed while Claude is working.".into()],
            ),
            (
                "other words",
                |agent, id| {
                    agent.feed(&said("Remote Control disconnected."));
                    agent.end(id, "end_turn");
                },
                None,
                vec!["Remote Control disconnected.".into()],
            ),
            ("no words", |agent, id| drop(agent.end(id, "end_turn")), None, vec![UNSAID.into()]),
            ("cancelled by the agent", |agent, id| drop(agent.end(id, "cancelled")), None, vec![CHANGE_STOPPED.into()]),
            (
                "an answer that can't be read",
                |agent, id| drop(agent.feed(&bad_answer(id))),
                None,
                vec!["the agent's answer about Remote Control isn't one Brindle can read".into()],
            ),
            (
                "other words, then an error",
                |agent, id| {
                    agent.feed(&said("Something else"));
                    agent.feed(&error(id, -32603, "Internal error"));
                },
                None,
                vec!["Something else".into(), "the agent didn't change Remote Control: Internal error".into()],
            ),
            (
                "far too many words",
                |agent, id| {
                    agent.feed(&said(IS_OFF));
                    agent.feed(&said(&"x".repeat(MAX_SAID)));
                    agent.end(id, "end_turn");
                },
                None,
                vec![format!("{IS_OFF}{}…", "x".repeat(MAX_SAID - IS_OFF.len()))],
            ),
        ];
        for (what, answers, after, says) in cases {
            let mut agent = offering();
            agent.feed(&connected());
            let id = asked(&mut agent, false);
            answers(&mut agent, id);
            assert_eq!((state(&agent), agent.notices()), (after, says), "{what}");
            assert_eq!(agent.entries().len(), agent.notices().len(), "{what}: warnings alone");
            assert!(!agent.s.unanswered(), "{what}");
        }
    }

    /// Decision 4: a prompt sent meanwhile waits untouched, and goes once
    /// the change is over, however it ended; nothing goes beside the change.
    #[test]
    fn a_prompt_waits_behind_a_change() {
        for ending in ["end_turn", "refusal", "cancelled"] {
            let mut agent = offering();
            let id = asked(&mut agent, true);
            assert_eq!(agent.prompt("then this").reply, Some(Ok(())));
            assert_eq!(*agent.slot(), waiting("then this"));
            assert_eq!(agent.prompt("and this").reply, Some(Err(Refused::AlreadyQueued)));
            assert_eq!(agent.cmd(Command::SendNow).reply, Some(Err(Refused::SentOnceReady)));
            assert_eq!(agent.cmd(Command::Clear).reply, Some(Err(Refused::RemoteChanging)));
            assert_eq!(*agent.slot(), waiting("then this"));
            assert_eq!(sent_prompts(&agent), ["/remote-control"]);
            agent.end(id, ending);
            assert_eq!(*agent.slot(), Slot::Empty);
            assert_eq!(sent_prompts(&agent), ["/remote-control", "then this"]);
            assert_eq!(*agent.turn_state(), TurnState::Working);
        }
        let (mut agent, entry) = on_and_rewindable();
        asked(&mut agent, false);
        assert_eq!(agent.cmd(Command::Rewind { req: 1, entry }).reply, Some(Err(Refused::RemoteChanging)));
        assert_eq!(agent.cmd(Command::Fork { req: 2, entry: None }).reply, Some(Err(Refused::RemoteChanging)));
        assert_eq!(agent.cmd(Command::Retry { entry }).reply, Some(Err(Refused::RemoteChanging)));
    }

    /// Decision 4: a stop asks the agent once, holds a waiting prompt, and
    /// leaves the change to its answer: unknown, unless the agent had said.
    #[test]
    fn a_stop_during_a_change_leaves_it_to_the_answer() {
        let mut agent = offering();
        agent.feed(&connected());
        let id = asked(&mut agent, false);
        agent.prompt("then this");
        let out = agent.cmd(Command::Cancel);
        assert_eq!(out.stop, Some(Stopped { of: StopOf::RemoteControl, did: StopDid::Asked }));
        assert_eq!(agent.sent_methods().last(), Some(&"session/cancel"));
        assert_eq!(*agent.slot(), held("then this", HoldReason::Cancelled));
        assert_eq!((state(&agent), agent.turn_state().clone()), (changing(false), TurnState::Idle));
        // A double press, or a held key's repeats, are one stop.
        let sent = agent.sent.len();
        for _ in 0..3 {
            agent.now += STOP_AGAIN_AFTER / 4;
            let out = agent.cmd(Command::Cancel);
            assert_eq!(out.stop, Some(Stopped { of: StopOf::RemoteControl, did: StopDid::TooSoon }));
            assert_eq!((agent.sent.len(), state(&agent)), (sent, changing(false)), "once");
        }
        // Kept through a core restart.
        agent.s = agent.round_trip();
        agent.end(id, "cancelled");
        assert_eq!((state(&agent), agent.notices()), (None, vec![CHANGE_STOPPED.to_owned()]));
        assert_eq!(*agent.slot(), held("then this", HoldReason::Cancelled), "nothing starts after a stop");
        agent.cmd(Command::Resend);
        assert_eq!(sent_prompts(&agent).last().map(String::as_str), Some("then this"));
        // It had said before the stop came.
        let mut agent = offering();
        let id = asked(&mut agent, false);
        agent.feed(&said(IS_OFF));
        agent.cmd(Command::Cancel);
        agent.end(id, "cancelled");
        assert_eq!((state(&agent), agent.notices().len()), (Some(RemoteControl::Off), 0));
    }

    /// Decision 4: a second stop ends a change the agent never answers, as
    /// unknown and with the notice, a waiting prompt held; the session goes
    /// on, and the late answer to it, with words or without, says nothing.
    #[test]
    fn a_second_stop_ends_a_change_never_answered() {
        for restarted in [false, true] {
            let mut agent = offering();
            agent.feed(&connected());
            let id = asked(&mut agent, true);
            agent.cmd(Command::Cancel);
            agent.prompt("then this");
            assert_eq!(*agent.slot(), waiting("then this"), "sent while it stops");
            if restarted {
                // Stopped before the restart, so this is the second.
                agent.s = agent.round_trip();
            } else {
                agent.now += STOP_AGAIN_AFTER;
            }
            let out = agent.cmd(Command::Cancel);
            assert_eq!(out.stop, Some(Stopped { of: StopOf::RemoteControl, did: StopDid::AskedAgain }));
            assert_eq!(out.checkpoint, Some(Moment::RemoteControl));
            assert_eq!(agent.sent_methods().iter().filter(|method| **method == "session/cancel").count(), 2);
            assert_eq!((state(&agent), agent.notices()), (None, vec![CHANGE_STOPPED.to_owned()]));
            assert_eq!(*agent.slot(), held("then this", HoldReason::Cancelled));
            assert!(!agent.s.unanswered());
            // The next press has nothing to stop.
            agent.now += STOP_AGAIN_AFTER;
            assert_eq!(agent.cmd(Command::Cancel).stop, Some(Stopped { of: StopOf::Nothing, did: StopDid::Already }));
            // Its late answer.
            let entries = agent.entries().len();
            assert!(agent.feed(&said(&is_on())).events.is_empty(), "nothing");
            for late in [result(id, json!({"stopReason": "end_turn"})), error(id, AUTH_REQUIRED, "Log in"), bad_answer(id)] {
                agent.feed(&late);
            }
            assert_eq!((state(&agent), agent.entries().len()), (None, entries));
            assert!(matches!(agent.agent_state(), AgentState::Ready { .. }));
            // The session goes on.
            agent.cmd(Command::Resend);
            assert_eq!(sent_prompts(&agent).last().map(String::as_str), Some("then this"));
        }
    }

    /// The late answer beside a change made since: it is never taken for
    /// that one's, and one that contradicts the state known makes it unknown.
    #[test]
    fn a_late_answer_is_never_taken_for_anothers() {
        // Asked `on`, whose answer never came, then `off`.
        let given_up = |on: bool| {
            let mut agent = offering();
            asked(&mut agent, on);
            agent.cmd(Command::Cancel);
            agent.now += STOP_AGAIN_AFTER;
            agent.cmd(Command::Cancel);
            assert_eq!(state(&agent), None);
            agent
        };
        let mut agent = given_up(true);
        let id = asked(&mut agent, false);
        agent.feed(&said(&is_on()));
        agent.end(id, "cancelled");
        let notices = agent.notices();
        assert_eq!((state(&agent), &notices[1..]), (None, &[OPPOSITE.to_owned(), CHANGE_STOPPED.to_owned()][..]));
        assert!(!notices.iter().any(|text| text.contains(LINK)));
        // Followed by its own answer, that counts.
        let mut agent = given_up(true);
        let id = asked(&mut agent, false);
        agent.feed(&said(&is_on()));
        agent.feed(&said(IS_OFF));
        agent.end(id, "end_turn");
        assert_eq!(state(&agent), Some(RemoteControl::Off));
        // After it, `on` isn't claimed any more, nor claimed by it.
        let mut agent = given_up(false);
        let id = asked(&mut agent, true);
        agent.feed(&said(&is_on()));
        agent.end(id, "end_turn");
        assert_eq!(state(&agent), on());
        let entries = agent.entries().len();
        agent.feed(&said(&is_on()));
        assert_eq!(state(&agent), on(), "the same");
        agent.feed(&said(IS_OFF));
        assert_eq!((state(&agent), agent.entries().len()), (None, entries));
        // A typed command isn't answered by it either.
        let mut agent = given_up(true);
        let id = agent.turn("/remote-control off");
        agent.feed(&said(&is_on()));
        agent.end(id, "end_turn");
        assert_eq!(state(&agent), None);
        // Words that aren't the command's are the conversation's.
        agent.feed(&said("Remote Control went away."));
        assert_eq!(agent.last_entry().1, Entry::agent("Remote Control went away."));
    }

    /// One press stops the agent's own turn and a change, and a second ends
    /// both.
    #[test]
    fn a_stop_is_of_the_change_and_the_agents_own_turn() {
        let active = update(json!({"sessionUpdate": "session_info_update", "_meta": {"codex": {"threadStatus": {"type": "active"}}}}));
        let mut agent = offering();
        asked(&mut agent, true);
        agent.feed(&active);
        agent.prompt("then this");
        let out = agent.cmd(Command::Cancel);
        assert_eq!(out.stop, Some(Stopped { of: StopOf::Own, did: StopDid::Asked }));
        assert_eq!((state(&agent), agent.s.transcript.agent_turn()), (changing(true), AgentTurn::Stopping));
        agent.now += STOP_AGAIN_AFTER;
        let out = agent.cmd(Command::Cancel);
        assert_eq!(out.stop, Some(Stopped { of: StopOf::Own, did: StopDid::AskedAgain }));
        assert_eq!((state(&agent), agent.s.transcript.agent_turn()), (None, AgentTurn::Idle));
        assert_eq!(*agent.slot(), held("then this", HoldReason::Cancelled));
        // A turn begun since the first stop is stopped by the second, which
        // still ends the change.
        let mut agent = offering();
        asked(&mut agent, true);
        agent.cmd(Command::Cancel);
        agent.feed(&active);
        agent.now += STOP_AGAIN_AFTER;
        agent.cmd(Command::Cancel);
        assert_eq!((state(&agent), agent.s.transcript.agent_turn()), (None, AgentTurn::Stopping));
    }

    /// Decision 4: a stopped change that is then answered with an error may
    /// have been made all the same.
    #[test]
    fn a_stopped_change_answered_with_an_error_is_unknown() {
        let mut agent = offering();
        agent.feed(&connected());
        let id = asked(&mut agent, false);
        agent.cmd(Command::Cancel);
        agent.feed(&error(id, -32800, "Request cancelled"));
        assert_eq!((state(&agent), agent.notices()), (None, vec![format!("{CHANGE_STOPPED}: Request cancelled")]));
    }

    /// Decision 4: a message with an id is the agent's own, as Claude writes
    /// about a background command that finished, with no prompt out and no
    /// word that it works. It is the conversation's, whole, on either side
    /// of the answer.
    #[test]
    fn a_message_with_an_id_is_never_a_changes_answer() {
        let long = "The build finished. ".repeat(400);
        assert!(long.len() > MAX_SAID);
        let written = |message: &str, text: &str| {
            update(json!({"sessionUpdate": "agent_message_chunk", "messageId": message, "content": {"type": "text", "text": text}}))
        };
        for before in [true, false] {
            let mut agent = offering();
            agent.feed(&connected());
            let id = asked(&mut agent, false);
            if before {
                agent.feed(&written("m1", &long));
            }
            agent.feed(&said(IS_OFF));
            if !before {
                agent.feed(&written("m1", &long));
            }
            agent.end(id, "end_turn");
            assert_eq!(state(&agent), Some(RemoteControl::Off), "before: {before}");
            let kept: String = agent.entries().iter().map(|entry| match entry {
                Entry::Agent { text, .. } => text.as_str(),
                other => panic!("{other:?}"),
            }).collect();
            assert_eq!(kept, long, "before: {before}");
        }
        // Nor is one that reads as the answer.
        let mut agent = offering();
        let id = asked(&mut agent, true);
        agent.feed(&written("m1", &is_on()));
        agent.end(id, "end_turn");
        assert_eq!((state(&agent), agent.notices()), (None, vec![UNSAID.to_owned()]));
        agent.feed(&written("m2", IS_OFF));
        assert_eq!(agent.last_entry().1, Entry::Agent { text: IS_OFF.into(), citations: Vec::new(), phase: None });
    }

    /// The agent's end during a change, and an answer lost with a restart.
    #[test]
    fn a_change_never_answered_leaves_it_unknown() {
        let mut agent = offering();
        agent.feed(&connected());
        asked(&mut agent, false);
        agent.prompt("then this");
        agent.exit();
        assert_eq!(state(&agent), None);
        assert!(matches!(agent.agent_state(), AgentState::Exited { .. }));
        assert_eq!(*agent.slot(), held("then this", HoldReason::AgentStopped));
        let mut agent = offering();
        agent.feed(&connected());
        asked(&mut agent, false);
        agent.prompt("then this");
        agent.step(Input::OutputLost);
        assert_eq!(state(&agent), None);
        assert!(agent.notices().contains(&CHANGE_LOST.to_owned()));
        assert_eq!(sent_prompts(&agent).last().map(String::as_str), Some("then this"));
        // The agent needs a login: its words, and the login.
        let mut agent = offering();
        let id = asked(&mut agent, true);
        agent.feed(&error(id, AUTH_REQUIRED, "Log in first"));
        assert!(matches!(agent.agent_state(), AgentState::LoginRequired { .. }));
        assert_eq!(state(&agent), None);
    }

    /// The agent's words in a turn of its own, begun while a change is out,
    /// are its conversation's; and what it says after a change doesn't go on
    /// what it said before.
    #[test]
    fn only_the_answer_is_kept_out_of_the_log() {
        let turn = |state: &str| update(json!({"sessionUpdate": "session_info_update", "_meta": {"codex": {"threadStatus": {"type": state}}}}));
        let mut agent = offering();
        agent.feed(&said("Before"));
        let id = asked(&mut agent, true);
        agent.feed(&said(&is_on()));
        agent.feed(&turn("active"));
        agent.feed(&said("From my phone"));
        agent.feed(&turn("idle"));
        agent.end(id, "end_turn");
        agent.feed(&said("After"));
        assert_eq!(state(&agent), on());
        assert_eq!(agent.entries(), [Entry::agent("Before"), Entry::agent("From my phone"), Entry::agent("After")]);
    }

    /// While a change is out, a notice that it connected is what a refused
    /// change goes back to.
    #[test]
    fn a_connection_reported_during_a_change_is_what_it_goes_back_to() {
        let mut agent = offering();
        let id = asked(&mut agent, true);
        assert!(agent.feed(&connected()).events.is_empty());
        assert_eq!(state(&agent), changing(true));
        agent.feed(&error(id, -32600, "Invalid request: Remote Control is already being changed. Try again in a moment."));
        assert_eq!(state(&agent), on());
        assert_eq!(agent.notices().len(), 1);
    }
}
