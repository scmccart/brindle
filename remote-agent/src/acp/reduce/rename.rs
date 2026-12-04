//! Naming the conversation from the client (OpenSpec change
//! `agents-session-info`, decision 8): `AGENT_SET_TITLE`'s checks, the
//! request out and the agent's answer. Pure, as the rest of the reducer.

use brindle_remote_protocol::serde_json::Value;
use brindle_transcript::{Conversation, Event, NoticeLevel, clean};

use crate::acp::envelope::RpcError;

use super::lifecycle::Phase;
use super::text::session_title;
use super::{Moment, Refused, Step};

impl Step<'_> {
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
    pub(super) fn title_set(&mut self, sent: &str, result: Result<Value, &RpcError>) {
        let why = match result {
            Ok(result) => match self.s.rpc.dialect().set_title_result(&result) {
                Ok(stored) => return self.name_conversation(stored.as_deref().unwrap_or(sent)),
                Err(_) => "its answer isn't one Brindle can read".to_owned(),
            },
            Err(error) => clean(&error.message),
        };
        self.notice(
            NoticeLevel::Warning,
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
        agent
            .s
            .transcript()
            .conversation()
            .and_then(|conversation| conversation.usage)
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
        assert_eq!(
            agent.feed(&usage_update("s1", 29754, 400000)),
            Output::default()
        );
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
        assert_eq!(
            agent.last_entry().1,
            Entry::Agent {
                text: "Hello".into()
            }
        );
        agent.feed(&update(
            json!({"sessionUpdate": "usage_update", "used": -1, "size": 100}),
        ));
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
        assert_eq!(
            usage_of(&agent),
            usage(100, 1000),
            "a stopped agent keeps it"
        );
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
        let details = agent
            .s
            .transcript()
            .conversation()
            .expect("one")
            .details
            .clone();
        assert!(details.cost.is_some() && details.updated_at.is_some() && !details.info.is_empty());
        agent.exit();
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, json!({})));
        assert_eq!(
            agent.s.transcript().conversation().expect("one").details,
            details
        );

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
        assert!(
            conversation.details.is_empty(),
            "{:?}",
            conversation.details
        );
    }

    /// A cost of `null` clears it, and so does an `updatedAt` of `null`;
    /// a key left out keeps each.
    #[test]
    fn null_clears_a_cost_or_a_time_and_absence_keeps_it() {
        let mut agent = Agent::ready();
        agent.feed(&usage_update("s1", 1, 2));
        agent.feed(&update(
            json!({"sessionUpdate": "session_info_update", "updatedAt": "t1"}),
        ));
        let details = |agent: &Agent| {
            agent
                .s
                .transcript()
                .conversation()
                .expect("one")
                .details
                .clone()
        };
        agent.feed(&update(
            json!({"sessionUpdate": "usage_update", "used": 3, "size": 4}),
        ));
        agent.feed(&update(
            json!({"sessionUpdate": "session_info_update", "title": "T"}),
        ));
        assert!(details(&agent).cost.is_some());
        assert_eq!(details(&agent).updated_at.as_deref(), Some("t1"));
        agent.feed(&update(
            json!({"sessionUpdate": "usage_update", "used": 3, "size": 4, "cost": null}),
        ));
        agent.feed(&update(
            json!({"sessionUpdate": "session_info_update", "updatedAt": null}),
        ));
        assert_eq!(details(&agent).cost, None);
        assert_eq!(details(&agent).updated_at, None);
        // A time too long for the typed field is kept as sent.
        let long = "9".repeat(65);
        agent.feed(&update(
            json!({"sessionUpdate": "session_info_update", "updatedAt": long}),
        ));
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
        assert!(
            offered
                .s
                .transcript()
                .conversation()
                .is_some_and(|c| c.retitle)
        );
        let plain = Agent::ready_offering(both());
        assert!(
            plain
                .s
                .transcript()
                .conversation()
                .is_some_and(|c| !c.retitle)
        );
        // A restart's greeting replaces it.
        let mut agent = Agent::ready_offering(titles());
        agent.exit();
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, json!({})));
        assert!(
            agent
                .s
                .transcript()
                .conversation()
                .is_some_and(|c| !c.retitle)
        );
    }

    #[test]
    fn a_rename_is_sent_and_its_answer_titles_the_conversation() {
        let mut agent = Agent::ready_offering(titles());
        let out = rename(&mut agent, "  Build\nthe   thing ");
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
        assert!(
            out.events.is_empty(),
            "nothing changes until the agent answers"
        );
        let sent = agent.last("session/set_title").clone();
        assert_eq!(
            sent["params"],
            json!({"sessionId": "s1", "title": "Build the thing"})
        );
        let id = sent["id"].as_u64().expect("an id");
        // The answer's title is the one the agent stored.
        let out = agent.feed(&result(id, json!({"title": "Build the thing (1)"})));
        assert_eq!(shape(&out.events), ["conversation"]);
        assert_eq!(title_of(&agent), Some("Build the thing (1)"));
        // The conversation's own title is OK with nothing sent.
        let before = agent.sent.len();
        assert_eq!(
            rename(&mut agent, "Build the thing (1)").reply,
            Some(Ok(()))
        );
        assert_eq!(agent.sent.len(), before);
        // An answer with no title takes the one sent.
        rename(&mut agent, "Release");
        let id = agent.last("session/set_title")["id"]
            .as_u64()
            .expect("an id");
        let out = agent.feed(&result(id, json!({})));
        assert_eq!(shape(&out.events), ["conversation"]);
        assert_eq!(title_of(&agent), Some("Release"));
        rename(&mut agent, "Deploy");
        let id = agent.last("session/set_title")["id"]
            .as_u64()
            .expect("an id");
        agent.feed(&result(id, json!(null)));
        assert_eq!(title_of(&agent), Some("Deploy"));
        assert!(agent.notices().is_empty());
    }

    #[test]
    fn a_rename_is_refused_before_anything_is_sent() {
        let mut agent = Agent::new();
        agent.step(Input::Spawned);
        assert_eq!(
            rename(&mut agent, "Build").reply,
            Some(Err(Refused::NotReady))
        );
        let mut plain = Agent::ready_offering(both());
        let refused = rename(&mut plain, "Build").reply;
        assert_eq!(refused, Some(Err(Refused::TitleNotOffered)));
        assert_eq!(
            Refused::TitleNotOffered.to_string(),
            "the agent can't take a title"
        );
        let mut agent = Agent::ready_offering(titles());
        assert_eq!(
            rename(&mut agent, " \t\n ").reply,
            Some(Err(Refused::NoTitle))
        );
        assert_eq!(Refused::NoTitle.to_string(), "the title is blank");
        assert_eq!(rename(&mut agent, "One").reply, Some(Ok(())));
        assert_eq!(
            rename(&mut agent, "Two").reply,
            Some(Err(Refused::TitleBusy))
        );
        assert_eq!(
            Refused::TitleBusy.to_string(),
            "an earlier rename of the conversation hasn't been answered yet"
        );
        assert_eq!(
            agent
                .sent_methods()
                .iter()
                .filter(|m| **m == "session/set_title")
                .count(),
            1
        );
        // A set of an option isn't held up by a rename, nor the reverse.
        assert!(!agent.s.rpc.setting());
    }

    #[test]
    fn a_refused_or_unreadable_answer_is_a_warning_and_keeps_the_title() {
        let mut agent = Agent::ready_offering(titles());
        agent.feed(&titled(json!("Agent's")));
        rename(&mut agent, "Release");
        let id = agent.last("session/set_title")["id"]
            .as_u64()
            .expect("an id");
        let out = agent.feed(&error(id, -32603, "title too long"));
        assert_eq!(shape(&out.events), ["added notice"]);
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("the agent didn't rename the conversation to Release: title too long")
        );
        rename(&mut agent, "Again");
        let id = agent.last("session/set_title")["id"]
            .as_u64()
            .expect("an id");
        agent.feed(&result(id, json!("ok")));
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some(
                "the agent didn't rename the conversation to Again: its answer isn't one Brindle can read"
            )
        );
        assert_eq!(title_of(&agent), Some("Agent's"));
        // After an answer, another rename may go.
        assert_eq!(rename(&mut agent, "Third").reply, Some(Ok(())));
    }

    #[test]
    fn a_rename_in_flight_is_forgotten_when_the_agent_stops() {
        let mut agent = Agent::ready_offering(titles());
        rename(&mut agent, "Build");
        let id = agent.last("session/set_title")["id"]
            .as_u64()
            .expect("an id");
        agent.exit();
        assert!(!agent.s.rpc.renaming());
        // A late answer from the old process names nothing.
        assert_eq!(
            agent.feed(&result(id, json!({"title": "Build"}))),
            Output::default()
        );
        assert_eq!(title_of(&agent), None);
    }

    #[test]
    fn the_agents_later_title_replaces_a_rename() {
        let mut agent = Agent::ready_offering(titles());
        rename(&mut agent, "Build");
        let id = agent.last("session/set_title")["id"]
            .as_u64()
            .expect("an id");
        agent.feed(&result(id, json!({"title": "Build"})));
        agent.feed(&titled(json!("Agent's own")));
        assert_eq!(title_of(&agent), Some("Agent's own"));
    }
}
