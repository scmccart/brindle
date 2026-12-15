//! Naming the conversation from the client (OpenSpec change
//! `agents-session-info`, decision 8): `AGENT_SET_TITLE`'s checks, the
//! request out and the agent's answer. And tidying the agent's other
//! conversations (OpenSpec change `agents-air-session-management`,
//! decisions 6 and 7): `AGENT_ARCHIVE` and `AGENT_RENAME` of a listed
//! conversation, through a ready or choosing session, answered once the
//! agent has; never checkpointed. Pure, as the rest of the reducer.

use brindle_remote_protocol::RequestId;
use brindle_remote_protocol::serde_json::Value;
use brindle_transcript::{Conversation, Event, NoticeLevel, NoticeWeight, clean};


use super::failures::error_words;
use super::lifecycle::Phase;
use super::list::MAX_LISTED_ID;
use super::text::session_title;
use super::{Answer, Managed, Moment, Refused, Settled, Step};

/// The words when the agent won't rename an archived conversation
/// (codex-acp's `-32600` with `data.reason` `archived`, capture R4).
pub const ARCHIVED_RENAME: &str = "an archived conversation can't be renamed";

/// What an archive or rename of a listed conversation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tidy {
    Archive,
    Rename,
}

impl Step<'_> {
    /// `AGENT_ARCHIVE` `req` of listed conversation `conversation`, or its
    /// unarchive when `archived` is false (decision 6).
    pub(super) fn archive(&mut self, req: RequestId, conversation: &str, archived: bool) -> Result<(), Refused> {
        self.tidies(Tidy::Archive, conversation)?;
        let line = self.s.rpc.archive(req, conversation, archived);
        self.out.stdin.extend(line);
        // Not kept, but the id it took is (`BeforeRequest`).
        self.mark(Moment::BeforeRequest);
        Ok(())
    }

    /// `AGENT_RENAME` `req` of listed conversation `conversation` to
    /// `title`, cleaned as the session's own title is (decision 7).
    pub(super) fn rename(&mut self, req: RequestId, conversation: &str, title: &str) -> Result<(), Refused> {
        self.tidies(Tidy::Rename, conversation)?;
        let Some(title) = session_title(title) else {
            return Err(Refused::NoTitle);
        };
        let line = self.s.rpc.rename(req, conversation, &title);
        self.out.stdin.extend(line);
        self.mark(Moment::BeforeRequest);
        Ok(())
    }

    /// Whether `tidy` of `conversation` may go out now: through a ready or
    /// choosing agent that serves it, not of the session's own
    /// conversation, and not beside another archive or rename.
    fn tidies(&self, tidy: Tidy, conversation: &str) -> Result<(), Refused> {
        let own = match &self.s.phase {
            Phase::Ready { session } => Some(session.clone()),
            Phase::Choosing { .. } => None,
            Phase::Spawning { .. }
            | Phase::Initializing { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Loading { .. }
            | Phase::Applying { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. }
            | Phase::Restarting { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => return Err(self.readiness().err().unwrap_or(Refused::NotReady)),
        };
        let offered = match tidy {
            Tidy::Archive => self.s.air.archive,
            Tidy::Rename => self.s.air.rename,
        };
        if !offered {
            return Err(match tidy {
                Tidy::Archive => Refused::ArchiveNotOffered,
                Tidy::Rename => Refused::RenameNotOffered,
            });
        }
        if conversation.len() > MAX_LISTED_ID {
            return Err(Refused::TooLongToList {
                what: "conversation id",
                len: conversation.len(),
            });
        }
        if own.as_deref() == Some(conversation) {
            return Err(match tidy {
                Tidy::Archive => Refused::ArchiveOwn,
                Tidy::Rename => Refused::RenameOwn,
            });
        }
        if self.s.rpc.managing() {
            return Err(Refused::ListedBusy);
        }
        Ok(())
    }

    /// The agent's answer to an archive or unarchive for `req`: any result
    /// is done; an error is refused in the agent's words.
    pub(super) fn archive_answered(&mut self, req: RequestId, result: Answer<'_>) {
        let result = match result {
            Answer::Result(_) => Ok(Settled::Done),
            Answer::Error(error) => Err(error_words(error)),
            Answer::Unread(unread) => Err(format!("the agent's answer to the archive {}", unread.cause())),
        };
        self.out.managed.push(Managed { req, result });
    }

    /// The agent's answer to a rename for `req`: any result is done; an
    /// archived conversation's refusal is said so, and any other error in
    /// the agent's words.
    pub(super) fn rename_answered(&mut self, req: RequestId, result: Answer<'_>) {
        let result = match result {
            Answer::Result(_) => Ok(Settled::Done),
            Answer::Unread(unread) => Err(format!("the agent's answer to the rename {}", unread.cause())),
            Answer::Error(error) => {
                let archived = error
                    .data
                    .as_ref()
                    .and_then(|data| data.get("reason"))
                    .and_then(Value::as_str)
                    == Some("archived");
                Err(if archived { ARCHIVED_RENAME.to_owned() } else { error_words(error) })
            }
        };
        self.out.managed.push(Managed { req, result });
    }
    /// `AGENT_SET_TITLE`: refused unless the agent is ready, takes a title
    /// and none is awaited, and for a title that cleans to nothing; the
    /// conversation's own title is `OK` with nothing sent. Else the rename
    /// is sent, checkpointed first.
    pub(super) fn set_title(&mut self, title: &str) -> Result<(), Refused> {
        let Phase::Ready { session } = &self.s.phase else {
            return Err(Refused::NotReady);
        };
        let session = session.clone();
        let Some(current) = self.s.transcript.conversation() else {
            return Err(Refused::NotReady);
        };
        if !current.retitle {
            return Err(Refused::TitleNotOffered);
        }
        let Some(title) = session_title(title) else {
            return Err(Refused::NoTitle);
        };
        if current.title.as_deref() == Some(title.as_str()) {
            return Ok(());
        }
        if self.s.rpc.renaming() {
            return Err(Refused::TitleBusy);
        }
        let line = self.s.rpc.set_title(&session, &title);
        self.out.stdin.extend(line);
        self.mark(Moment::BeforeRequest);
        Ok(())
    }

    /// The answer to a rename to `sent`: the title the agent stored, else
    /// the one sent, names the conversation when it differs; the agent's
    /// error, or an answer Brindle can't read, is a warning notice and
    /// changes nothing.
    pub(super) fn title_set(&mut self, sent: &str, result: Answer<'_>) {
        let why = match result {
            Answer::Result(result) => match self.s.rpc.dialect().set_title_result(&result) {
                Ok(stored) => return self.name_conversation(stored.as_deref().unwrap_or(sent)),
                Err(_) => "its answer isn't one Brindle can read".to_owned(),
            },
            Answer::Error(error) => clean(&error.message),
            Answer::Unread(unread) => format!("its answer {}", unread.cause()),
        };
        self.notice(
            NoticeLevel::Warning, NoticeWeight::Normal,
            format!("the agent didn't rename the conversation to {sent}: {why}"),
        );
    }

    /// The conversation again with `raw`, cleaned, as its title, when that
    /// differs; a blank one keeps the title (a rename never clears it).
    fn name_conversation(&mut self, raw: &str) {
        let Some(title) = session_title(raw) else {
            return;
        };
        let Some(current) = self.s.transcript.conversation() else {
            return;
        };
        if current.title.as_deref() == Some(title.as_str()) {
            return;
        }
        let conversation = Conversation {
            title: Some(title),
            ..current.clone()
        };
        self.emit(Event::Conversation { conversation });
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;
    use brindle_transcript::{ContextUsage, Continuation, Transcript};

    use super::super::harness::*;
    use super::super::*;

    /// `initialize`'s capabilities of an agent that takes a title, as
    /// Claude 0.112's and Codex 2.12's advertise it, and resumes.
    fn titles() -> Value {
        json!({"loadSession": true, "sessionCapabilities": {"resume": {}, "title": {}}})
    }

    fn rename(agent: &mut Agent, title: &str) -> Output {
        agent.cmd(Command::SetTitle {
            title: title.into(),
        })
    }

    fn usage_update(session: &str, used: u64, size: u64) -> String {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session,
               "update": {"sessionUpdate": "usage_update", "used": used, "size": size,
                          "cost": {"amount": 0.0052, "currency": "USD"}}}})
        .to_string()
    }

    fn usage_of(agent: &Agent) -> Option<ContextUsage> {
        agent.s.transcript().conversation().and_then(|conversation| conversation.usage)
    }

    fn usage(used: u64, size: u64) -> Option<ContextUsage> {
        Some(ContextUsage { used, size })
    }

    // --- usage (decision 3) --------------------------------------------

    #[test]
    fn usage_names_the_conversation_once_per_change() {
        let mut agent = Agent::ready();
        assert_eq!(usage_of(&agent), None, "none until the agent says");
        let out = agent.feed(&usage_update("s1", 29754, 400000));
        assert_eq!(shape(&out.events), ["conversation"]);
        assert_eq!(out.checkpoint, None, "no new checkpoint moment");
        assert_eq!(usage_of(&agent), usage(29754, 400000));
        // Claude's repeats, the same numbers with another `_meta` or cost,
        // send nothing.
        assert_eq!(agent.feed(&usage_update("s1", 29754, 400000)), Output::default());
        let out = agent.feed(&usage_update("s1", 29754, 1000000));
        assert_eq!(shape(&out.events), ["conversation"]);
        // The rest of the conversation stays.
        let conversation = agent.s.transcript().conversation().cloned().expect("one");
        assert_eq!((conversation.id.as_str(), conversation.title), ("s1", None));
    }

    #[test]
    fn usage_mid_turn_adds_no_entry_and_a_malformed_one_is_skipped() {
        let mut agent = Agent::ready();
        let id = agent.turn("one");
        agent.feed(&said("Hel"));
        agent.feed(&usage_update("s1", 10, 100));
        agent.feed(&said("lo"));
        assert_eq!(agent.last_entry().1, Entry::agent("Hello"));
        agent.feed(&update(json!({"sessionUpdate": "usage_update", "used": -1, "size": 100})));
        agent.end(id, "end_turn");
        // The malformed one is skipped as any malformed update is; the
        // usage stays.
        assert_eq!(usage_of(&agent), usage(10, 100));
    }

    #[test]
    fn usage_before_the_session_or_for_another_names_nothing() {
        let mut agent = Agent::new();
        agent.step(Input::Spawned);
        agent.feed(&initialized(1, both()));
        // `session/new` not answered yet: no conversation to give it to.
        assert_eq!(agent.feed(&usage_update("s1", 5, 10)), Output::default());
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        assert_eq!(usage_of(&agent), None);
        assert_eq!(agent.feed(&usage_update("other", 5, 10)), Output::default());
        assert_eq!(usage_of(&agent), None);
    }

    #[test]
    fn a_muted_load_applies_usage_without_counting_it() {
        let mut agent = Agent::ready_offering(both());
        let id = agent.turn("first");
        agent.feed(&usage_update("s1", 100, 1000));
        agent.feed(&said("Done."));
        agent.end(id, "end_turn");
        agent.exit();
        assert_eq!(usage_of(&agent), usage(100, 1000), "a stopped agent keeps it");
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        assert!(agent.feed(&said("Done.")).events.is_empty());
        let out = agent.feed(&usage_update("s1", 200, 1000));
        assert_eq!(shape(&out.events), ["conversation"]);
        agent.feed(&result(id + 1, json!(null)));
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("conversation continued; the agent's replay of 1 update wasn't shown")
        );
        assert_eq!(usage_of(&agent), usage(200, 1000));
    }

    #[test]
    fn a_resume_of_the_same_session_keeps_its_usage_and_a_new_session_has_none() {
        let mut agent = Agent::ready_offering(both());
        agent.feed(&usage_update("s1", 100, 1000));
        agent.exit();
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, json!({})));
        assert!(matches!(agent.s.phase(), Phase::Ready { .. }));
        assert_eq!(usage_of(&agent), usage(100, 1000));

        // A log holding another ACP session's conversation, then a new
        // session: its conversation starts with no usage.
        let mut fresh = Agent::new();
        let old = Event::Conversation {
            conversation: Conversation {
                usage: usage(7, 8),
                retitle: true,
                ..conversation_s1(Continuation::ResumeAndLoad)
            },
        };
        for transcript in [&mut fresh.s.transcript, &mut fresh.client] {
            transcript.apply(&old).expect("it folds");
        }
        fresh.step(Input::Spawned);
        fresh.feed(&initialized(1, both()));
        fresh.feed(&result(2, json!({"sessionId": "s2"})));
        let conversation = fresh.s.transcript().conversation().cloned().expect("one");
        assert_eq!((conversation.id.as_str(), conversation.usage), ("s2", None));
        assert!(!conversation.retitle, "the greeting's, not the old log's");
    }

    /// A resume of the same ACP session keeps everything the agent said of
    /// it (`agents-session-info` decision 14); a new session starts with
    /// nothing.
    #[test]
    fn a_resume_of_the_same_session_keeps_its_details_and_a_new_session_has_none() {
        let mut agent = Agent::ready_offering(both());
        agent.feed(&usage_update("s1", 100, 1000));
        agent.feed(&update(json!({"sessionUpdate": "session_info_update",
            "updatedAt": "2026-11-28T19:05:19.463Z", "_meta": {"codex": {}}})));
        let details = agent.s.transcript().conversation().expect("one").details.clone();
        assert!(details.cost.is_some() && details.updated_at.is_some() && !details.info.is_empty());
        agent.exit();
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, json!({})));
        assert_eq!(agent.s.transcript().conversation().expect("one").details, details);

        let mut fresh = Agent::new();
        let old = Event::Conversation {
            conversation: Conversation {
                details: details.clone(),
                ..conversation_s1(Continuation::ResumeAndLoad)
            },
        };
        for transcript in [&mut fresh.s.transcript, &mut fresh.client] {
            transcript.apply(&old).expect("it folds");
        }
        fresh.step(Input::Spawned);
        fresh.feed(&initialized(1, both()));
        fresh.feed(&result(2, json!({"sessionId": "s2"})));
        let conversation = fresh.s.transcript().conversation().cloned().expect("one");
        assert_eq!(conversation.id, "s2");
        assert!(conversation.details.is_empty(), "{:?}", conversation.details);
    }

    /// A cost of `null` clears it, and so does an `updatedAt` of `null`;
    /// a key left out keeps each.
    #[test]
    fn null_clears_a_cost_or_a_time_and_absence_keeps_it() {
        let mut agent = Agent::ready();
        agent.feed(&usage_update("s1", 1, 2));
        agent.feed(&update(json!({"sessionUpdate": "session_info_update", "updatedAt": "t1"})));
        let details = |agent: &Agent| agent.s.transcript().conversation().expect("one").details.clone();
        agent.feed(&update(json!({"sessionUpdate": "usage_update", "used": 3, "size": 4})));
        agent.feed(&update(json!({"sessionUpdate": "session_info_update", "title": "T"})));
        assert!(details(&agent).cost.is_some());
        assert_eq!(details(&agent).updated_at.as_deref(), Some("t1"));
        agent.feed(&update(json!({"sessionUpdate": "usage_update", "used": 3, "size": 4, "cost": null})));
        agent.feed(&update(json!({"sessionUpdate": "session_info_update", "updatedAt": null})));
        assert_eq!(details(&agent).cost, None);
        assert_eq!(details(&agent).updated_at, None);
        // A time too long for the typed field is kept as sent.
        let long = "9".repeat(65);
        agent.feed(&update(json!({"sessionUpdate": "session_info_update", "updatedAt": long})));
        assert_eq!(details(&agent).updated_at, None);
        assert_eq!(details(&agent).info["updatedAt"], json!(long));
    }

    #[test]
    fn usage_is_in_the_replay() {
        let mut agent = Agent::ready();
        agent.feed(&usage_update("s1", 29754, 400000));
        agent.feed(&update(json!({"sessionUpdate": "session_info_update",
            "updatedAt": "2026-11-28T19:05:19.463Z", "_meta": {"codex": {}}})));
        let mut fresh = Transcript::new();
        for event in &agent.s.transcript().replay() {
            fresh.apply(event).expect("a replay folds");
        }
        assert_eq!(fresh, *agent.s.transcript());
    }

    // --- the title capability and renames (decision 8) -------------------

    #[test]
    fn the_greeting_says_whether_the_conversation_takes_a_title() {
        let offered = Agent::ready_offering(titles());
        assert!(offered.s.transcript().conversation().is_some_and(|c| c.retitle));
        let plain = Agent::ready_offering(both());
        assert!(plain.s.transcript().conversation().is_some_and(|c| !c.retitle));
        // A restart's greeting replaces it.
        let mut agent = Agent::ready_offering(titles());
        agent.exit();
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, json!({})));
        assert!(agent.s.transcript().conversation().is_some_and(|c| !c.retitle));
    }

    #[test]
    fn a_rename_is_sent_and_its_answer_titles_the_conversation() {
        let mut agent = Agent::ready_offering(titles());
        let out = rename(&mut agent, "  Build\nthe   thing ");
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
        assert!(out.events.is_empty(), "nothing changes until the agent answers");
        let sent = agent.last("session/set_title").clone();
        assert_eq!(sent["params"], json!({"sessionId": "s1", "title": "Build the thing"}));
        let id = sent["id"].as_u64().expect("an id");
        // The answer's title is the one the agent stored.
        let out = agent.feed(&result(id, json!({"title": "Build the thing (1)"})));
        assert_eq!(shape(&out.events), ["conversation"]);
        assert_eq!(title_of(&agent), Some("Build the thing (1)"));
        // The conversation's own title is OK with nothing sent.
        let before = agent.sent.len();
        assert_eq!(rename(&mut agent, "Build the thing (1)").reply, Some(Ok(())));
        assert_eq!(agent.sent.len(), before);
        // An answer with no title takes the one sent.
        rename(&mut agent, "Release");
        let id = agent.last("session/set_title")["id"].as_u64().expect("an id");
        let out = agent.feed(&result(id, json!({})));
        assert_eq!(shape(&out.events), ["conversation"]);
        assert_eq!(title_of(&agent), Some("Release"));
        rename(&mut agent, "Deploy");
        let id = agent.last("session/set_title")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!(null)));
        assert_eq!(title_of(&agent), Some("Deploy"));
        assert!(agent.notices().is_empty());
    }

    #[test]
    fn a_rename_is_refused_before_anything_is_sent() {
        let mut agent = Agent::new();
        agent.step(Input::Spawned);
        assert_eq!(rename(&mut agent, "Build").reply, Some(Err(Refused::NotReady)));
        let mut plain = Agent::ready_offering(both());
        let refused = rename(&mut plain, "Build").reply;
        assert_eq!(refused, Some(Err(Refused::TitleNotOffered)));
        assert_eq!(Refused::TitleNotOffered.to_string(), "the agent can't take a title");
        let mut agent = Agent::ready_offering(titles());
        assert_eq!(rename(&mut agent, " \t\n ").reply, Some(Err(Refused::NoTitle)));
        assert_eq!(Refused::NoTitle.to_string(), "the title is blank");
        assert_eq!(rename(&mut agent, "One").reply, Some(Ok(())));
        assert_eq!(rename(&mut agent, "Two").reply, Some(Err(Refused::TitleBusy)));
        assert_eq!(
            Refused::TitleBusy.to_string(),
            "an earlier rename of the conversation hasn't been answered yet"
        );
        assert_eq!(agent.sent_methods().iter().filter(|m| **m == "session/set_title").count(), 1);
        // A set of an option isn't held up by a rename, nor the reverse.
        assert!(!agent.s.rpc.setting());
    }

    #[test]
    fn a_refused_or_unreadable_answer_is_a_warning_and_keeps_the_title() {
        let mut agent = Agent::ready_offering(titles());
        agent.feed(&titled(json!("Agent's")));
        rename(&mut agent, "Release");
        let id = agent.last("session/set_title")["id"].as_u64().expect("an id");
        let out = agent.feed(&error(id, -32603, "title too long"));
        assert_eq!(shape(&out.events), ["added notice"]);
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("the agent didn't rename the conversation to Release: title too long")
        );
        rename(&mut agent, "Again");
        let id = agent.last("session/set_title")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!("ok")));
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("the agent didn't rename the conversation to Again: its answer isn't one Brindle can read")
        );
        assert_eq!(title_of(&agent), Some("Agent's"));
        // After an answer, another rename may go.
        assert_eq!(rename(&mut agent, "Third").reply, Some(Ok(())));
    }

    /// `agents-bounds-no-silent-loss` task 2.1: a title's answer too long
    /// or unreadable is a warning saying so.
    #[test]
    fn a_title_answer_too_long_or_unreadable_is_a_warning_saying_so() {
        let mut agent = Agent::ready_offering(titles());
        agent.small_lines();
        rename(&mut agent, "Release");
        let id = agent.last("session/set_title")["id"].as_u64().expect("an id");
        agent.feed(&long_answer(id));
        assert_eq!(
            agent.notices().last().cloned(),
            Some(format!("the agent didn't rename the conversation to Release: its answer {}", long_cause(id)))
        );
        rename(&mut agent, "Again");
        let id = agent.last("session/set_title")["id"].as_u64().expect("an id");
        agent.feed(&bad_answer(id));
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("the agent didn't rename the conversation to Again: its answer isn't one Brindle can read")
        );
        assert_eq!(agent.notices().len(), 2);
        assert_eq!(rename(&mut agent, "Third").reply, Some(Ok(())));
    }

    #[test]
    fn an_archive_or_rename_answer_too_long_or_unreadable_is_an_error_saying_so() {
        let mut agent = Agent::managing();
        agent.small_lines();
        agent.cmd(Command::Archive { req: 4, conversation: "c9".into(), archived: true });
        let id = agent.last("_session/archive")["id"].as_u64().unwrap();
        let out = agent.feed(&long_answer(id));
        let said = format!("the agent's answer to the archive {}", long_cause(id));
        assert_eq!(out.managed, [Managed { req: 4, result: Err(said) }]);
        agent.cmd(Command::Rename { req: 6, conversation: "c9".into(), title: "x".into() });
        let id = agent.last("_session/rename")["id"].as_u64().unwrap();
        let out = agent.feed(&bad_answer(id));
        let said = "the agent's answer to the rename isn't one Brindle can read".to_owned();
        assert_eq!(out.managed, [Managed { req: 6, result: Err(said) }]);
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
    }

    #[test]
    fn a_rename_in_flight_is_forgotten_when_the_agent_stops() {
        let mut agent = Agent::ready_offering(titles());
        rename(&mut agent, "Build");
        let id = agent.last("session/set_title")["id"].as_u64().expect("an id");
        agent.exit();
        assert!(!agent.s.rpc.renaming());
        // A late answer from the old process names nothing.
        assert_eq!(agent.feed(&result(id, json!({"title": "Build"}))), Output::default());
        assert_eq!(title_of(&agent), None);
    }

    #[test]
    fn the_agents_later_title_replaces_a_rename() {
        let mut agent = Agent::ready_offering(titles());
        rename(&mut agent, "Build");
        let id = agent.last("session/set_title")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"title": "Build"})));
        agent.feed(&titled(json!("Agent's own")));
        assert_eq!(title_of(&agent), Some("Agent's own"));
    }

    // --- archive and rename (agents-air-session-management, decisions 6, 7)

    /// A choosing agent that does all of AIR's session management.
    fn choosing_managing() -> Agent {
        let mut agent = Agent::new();
        agent.s = AgentSession::choosing("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix);
        agent.step(Input::Spawned);
        agent.feed(&initialized_managing(1));
        agent
    }

    #[test]
    fn an_archive_and_a_rename_go_from_a_ready_or_choosing_agent_and_are_answered() {
        for mut agent in [Agent::managing(), choosing_managing()] {
            let out = agent.cmd(Command::Archive { req: 4, conversation: "c9".into(), archived: true });
            assert_eq!(out.reply, Some(Ok(())));
            assert_eq!(out.checkpoint, Some(Moment::BeforeRequest), "its id counted");
            let line = agent.last("_session/archive").clone();
            assert_eq!(line["params"], json!({"sessionId": "c9"}));
            let out = agent.feed(&result(line["id"].as_u64().unwrap(), json!({})));
            assert_eq!(out.managed, [Managed { req: 4, result: Ok(Settled::Done) }]);
            assert!(out.events.is_empty());
            agent.cmd(Command::Archive { req: 5, conversation: "c9".into(), archived: false });
            let line = agent.last("_session/unarchive").clone();
            agent.feed(&result(line["id"].as_u64().unwrap(), json!({})));
            let out = agent.cmd(Command::Rename { req: 6, conversation: "c9".into(), title: " New\n name ".into() });
            assert_eq!(out.reply, Some(Ok(())));
            let line = agent.last("_session/rename").clone();
            assert_eq!(line["params"], json!({"sessionId": "c9", "title": "New name"}));
            let out = agent.feed(&result(line["id"].as_u64().unwrap(), json!({})));
            assert_eq!(out.managed, [Managed { req: 6, result: Ok(Settled::Done) }]);
        }
    }

    #[test]
    fn an_archive_or_rename_is_refused_without_the_capability_of_its_own_or_beside_another() {
        let mut agent = Agent::managing();
        let archive = |conversation: &str| Command::Archive { req: 1, conversation: conversation.into(), archived: true };
        let rename = |conversation: &str, title: &str| Command::Rename {
            req: 2,
            conversation: conversation.into(),
            title: title.into(),
        };
        assert_eq!(agent.cmd(archive("s1")).reply, Some(Err(Refused::ArchiveOwn)));
        assert_eq!(agent.cmd(rename("s1", "x")).reply, Some(Err(Refused::RenameOwn)));
        assert_eq!(agent.cmd(rename("c9", " \n ")).reply, Some(Err(Refused::NoTitle)));
        let long = "x".repeat(super::super::list::MAX_LISTED_ID + 1);
        assert!(matches!(agent.cmd(archive(&long)).reply, Some(Err(Refused::TooLongToList { .. }))));
        assert_eq!(agent.cmd(archive("c9")).reply, Some(Ok(())));
        assert_eq!(agent.cmd(archive("c8")).reply, Some(Err(Refused::ListedBusy)));
        assert_eq!(agent.cmd(rename("c8", "x")).reply, Some(Err(Refused::ListedBusy)));
        let mut plain = Agent::ready_offering(listing_offered());
        assert_eq!(plain.cmd(archive("c9")).reply, Some(Err(Refused::ArchiveNotOffered)));
        assert_eq!(plain.cmd(rename("c9", "x")).reply, Some(Err(Refused::RenameNotOffered)));
        let mut starting = Agent::new();
        assert_eq!(starting.cmd(archive("c9")).reply, Some(Err(Refused::NotReady)));
    }

    #[test]
    fn the_agents_errors_come_back_in_words() {
        let mut agent = Agent::managing();
        agent.cmd(Command::Rename { req: 6, conversation: "c9".into(), title: "x".into() });
        let id = agent.last("_session/rename")["id"].as_u64().unwrap();
        let out = agent.feed(
            &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32600,
                "message": "Invalid request: Session is archived: c9", "data": {"reason": "archived", "sessionId": "c9"}}})
            .to_string(),
        );
        assert_eq!(out.managed, [Managed { req: 6, result: Err(super::ARCHIVED_RENAME.into()) }]);
        agent.cmd(Command::Archive { req: 7, conversation: "c0".into(), archived: true });
        let id = agent.last("_session/archive")["id"].as_u64().unwrap();
        let out = agent.feed(&error(id, -32002, "Session not found: c0"));
        assert_eq!(out.managed, [Managed { req: 7, result: Err("Session not found: c0".into()) }]);
    }

    #[test]
    fn an_archive_out_when_the_agent_ends_is_answered_with_why() {
        let mut agent = Agent::managing();
        agent.cmd(Command::Archive { req: 7, conversation: "c0".into(), archived: true });
        let out = agent.exit();
        assert_eq!(out.managed.iter().map(|m| m.req).collect::<Vec<_>>(), [7]);
    }
}
