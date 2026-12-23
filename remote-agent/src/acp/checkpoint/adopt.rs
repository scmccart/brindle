use std::time::Instant;

use brindle_term_core::shell_integration::PathStyle;
use brindle_transcript::{AgentState, Entry, EntryId, Event, NoticeLevel, NoticeWeight};

use crate::acp::reduce::{self, AgentSession, BAD_RUN_QUIET, Input, Output, Phase};

use super::decode;
use super::format::Unreadable;

/// What the log of a session whose checkpoint couldn't be read says, and
/// its agent's failure.
pub const NOT_RESTORED: &str = "the conversation could not be restored";

/// A session whose checkpoint couldn't be read (decision 11): a log of one
/// notice saying why, the agent `Failed` with [`NOT_RESTORED`], and
/// [`Phase::Broken`], so its lines are ignored, prompts are refused and the
/// agent runs until the session is closed. `cwd` and `version` are the
/// session's directory and the core's version, which it never sends, and
/// `style` its host's way of writing directories.
pub fn not_restored(why: &Unreadable, cwd: &str, version: &str, style: PathStyle) -> AgentSession {
    let mut session = AgentSession::new(cwd.to_owned(), version.to_owned(), style);
    session.phase = Phase::Broken;
    let events = [
        Event::Added {
            id: EntryId::FIRST,
            entry: Entry::Notice {
                level: NoticeLevel::Error,
                weight: NoticeWeight::Normal,
                text: format!("{NOT_RESTORED}: {}", brindle_transcript::clean(&why.to_string())),
            },
        },
        Event::Agent {
            state: AgentState::Failed {
                message: NOT_RESTORED.to_owned(),
            },
        },
    ];
    for event in &events {
        // A fresh log takes both: the notice is its first entry.
        let _ = session.transcript.apply(event);
    }
    session
}

/// An agent session adopted from its holder.
#[derive(Debug, Clone, PartialEq)]
pub struct Adopted {
    pub session: AgentSession,
    /// What adopting did, applied as [`reduce::step`]'s is: a truncated
    /// tail's notice and failed turn, a waiting prompt held, and when to
    /// tick for a bad-line run that was waiting for its notice.
    pub output: Output,
    /// Whether the checkpoint was read, and why not.
    pub restored: Result<(), Unreadable>,
}

/// Adopts an agent session from its holder's `checkpoint`, whose tail was
/// `truncated` (its front cut, decision 11). The core then feeds the tail
/// through [`reduce::step`] as `Stdout`.
///
/// - A checkpoint that reads: the session as it was. After a truncated
///   tail, [`Input::OutputLost`] is stepped: a prompt awaiting its response
///   is forgotten and its turn `Failed`, a waiting prompt is held
///   (`OutputLost`), a held one stays as it was. One still spawning (the
///   core stores a continue's state with its spawn, change
///   `agents-session-recovery`) waits for its process
///   ([`AgentSession::joining`]), so its agent continues the conversation
///   rather than start another once the process is greeted.
/// - An empty one: the core never checkpointed the session, which it does
///   before it first writes to the agent, so the agent was sent nothing.
///   It is adopted as a new session in `cwd` by `version`, waiting for its
///   process, after `OutputLost` when the tail was truncated.
///
/// No session sends `initialize` (OpenSpec change `agents-shared-process`,
/// decision 4): its process's connection greets the agent, and the session
/// is stepped `Input::Joined` with the answer.
/// - One that doesn't read: [`not_restored`]. Its lines are ignored, so a
///   truncation changes nothing but where the next line starts.
pub fn adopt(
    checkpoint: &[u8],
    truncated: bool,
    cwd: &str,
    version: &str,
    style: PathStyle,
    now: Instant,
) -> Adopted {
    if checkpoint.is_empty() {
        let mut session = AgentSession::new(cwd.to_owned(), version.to_owned(), style);
        let output = if truncated {
            reduce::step(&mut session, Input::OutputLost, now)
        } else {
            Output::default()
        };
        return Adopted {
            session,
            output,
            restored: Ok(()),
        };
    }
    match decode(checkpoint, now) {
        Ok(mut session) => {
            // Not checkpointed: the host's, which is this core's.
            session.style = style;
            let mut output = if truncated {
                reduce::step(&mut session, Input::OutputLost, now)
            } else {
                Output {
                    wake: session.process.bad.map(|bad| bad.last + BAD_RUN_QUIET),
                    ..Output::default()
                }
            };
            // The commands the last core ran for it were hung up with it
            // (`agents-client-terminals` decision 5): the requests waiting
            // on them are answered.
            output = output.then(reduce::step(&mut session, Input::TerminalsLost, now));
            Adopted {
                session,
                output,
                restored: Ok(()),
            }
        }
        Err(why) => {
            let mut session = not_restored(&why, cwd, version, style);
            if truncated {
                session.process.lines.cut_front();
            }
            Adopted {
                session,
                output: Output::default(),
                restored: Err(why),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{Continuation, Conversation, HoldReason, Slot, TurnState};

    use crate::acp::lines::Partial;
    use crate::acp::reduce::{Command, Start};
    use crate::acp::rpc::Purpose;

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    // --- adoption -------------------------------------------------------

    #[test]
    fn an_untruncated_adoption_changes_nothing() {
        let agent = Agent::busy();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, false, "/elsewhere", "9.9.9", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        assert_eq!(adopted.session, agent.s);
        assert_eq!(adopted.output, Output::default());
    }

    /// OpenSpec change `directory-normalization`, decision 5: the style
    /// isn't checkpointed; an adopted session has the adopting core's, read
    /// or not, checkpointed or not.
    #[test]
    fn an_adopted_session_compares_directories_in_the_cores_style() {
        let agent = Agent::busy();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        for style in [PathStyle::Windows, PathStyle::Posix] {
            for checkpoint in [&bytes[..], &[], b"garbage!!!!!"] {
                let adopted = adopt(checkpoint, false, "/home/u/src", "0.3.0", style, agent.now);
                assert_eq!(adopted.session.style, style, "{style:?}, {} bytes", checkpoint.len());
            }
        }
    }

    #[test]
    fn a_truncated_adoption_fails_the_pending_prompt_and_holds_the_waiting_one() {
        let agent = Agent::busy();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, true, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        let session = &adopted.session;
        assert_eq!(
            *session.transcript.slot(),
            Slot::held("second", HoldReason::OutputLost)
        );
        assert_eq!(
            *session.transcript.turn(),
            TurnState::failed("output was lost while the terminal server restarted")
        );
        assert!(
            !session
                .rpc
                .outgoing()
                .values()
                .any(|p| *p == Purpose::Prompt)
        );
        assert!(
            adopted
                .output
                .events
                .iter()
                .any(|e| matches!(e, Event::Queue { .. }))
        );
        assert!(matches!(session.process.lines.partial(), Partial::Resyncing { .. }));
    }

    #[test]
    fn a_truncated_adoption_keeps_a_held_prompt_as_it_was() {
        let mut agent = Agent::ready();
        agent.prompt("first");
        agent.prompt("second");
        agent.feed(&result(3, json!({"stopReason": "refusal"})));
        let held = agent.s.transcript.slot().clone();
        assert!(matches!(held, Slot::Held { .. }));
        assert_eq!(agent.prompt("third").reply, Some(Ok(())));
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, true, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(*adopted.session.transcript.slot(), held);
        assert!(matches!(
            adopted.session.transcript.turn(),
            TurnState::Failed { .. }
        ));
        assert!(
            !adopted
                .output
                .events
                .iter()
                .any(|e| matches!(e, Event::Queue { .. }))
        );
    }

    // --- a prompt being sent now (OpenSpec change
    // `agents-prompt-ghost-text-send-now`, decision 6) ------------------

    /// Mid-turn with `next` being sent now, as the checkpoint the core
    /// stored before it wrote the request: the agent, the running prompt's
    /// id, and what the step wrote.
    fn sending_now(mut agent: Agent) -> (Agent, u64, Vec<Value>) {
        let out = agent.prompt("one");
        let prompt = sent(&out.stdin)[0]["id"].as_u64().expect("an id");
        agent.prompt("next");
        let out = agent.step(Input::Command(Command::SendNow));
        assert_eq!(out.reply, Some(Ok(())));
        assert!(out.checkpoint.is_some(), "checkpointed before it is written");
        (agent, prompt, sent(&out.stdin))
    }

    fn adopted(agent: &Agent, truncated: bool) -> (Agent, Output) {
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let adopted = adopt(&bytes, truncated, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        (Agent::with(adopted.session, agent.now), adopted.output)
    }

    fn users(agent: &Agent) -> Vec<String> {
        entries(&agent.s)
            .into_iter()
            .filter_map(|entry| if let Entry::User { text, .. } = entry { Some(text) } else { None })
            .collect()
    }

    /// Spec "A restart mid-steer": the new core settles the message on the
    /// answer, as the old one would, and never sends it on its own.
    #[test]
    fn a_core_restarted_mid_steer_settles_it_on_the_answer() {
        let (agent, prompt, steer) = sending_now(Agent::steerable());
        assert_eq!(steer[0]["method"], "_session/steering");
        let steer = steer[0]["id"].as_u64().expect("an id");
        let restart = || {
            let (new, output) = adopted(&agent, false);
            assert_eq!(new.s, agent.s);
            assert!(output.stdin.is_empty() && output.events.is_empty(), "adopting sends nothing");
            new
        };

        let mut new = restart();
        let out = new.feed(&result(steer, json!({"outcome": "injected"})));
        assert!(out.stdin.is_empty());
        assert_eq!((users(&new), new.s.transcript.slot()), (vec!["one".into(), "next".into()], &Slot::Empty));
        // The answer applied is checkpointed: another restart adds nothing.
        assert!(out.checkpoint.is_some());
        let (mut again, _) = adopted(&new, false);
        let out = again.feed(&result(steer, json!({"outcome": "injected"})));
        assert!(out.events.is_empty(), "already answered");
        assert_eq!(users(&again), ["one", "next"]);

        let mut new = restart();
        new.feed(&result(prompt, json!({"stopReason": "end_turn"})));
        let out = new.feed(&result(steer, json!({"outcome": "promptRequired"})));
        assert_eq!(sent(&out.stdin)[0]["method"], "session/prompt");
        assert_eq!(users(&new), ["one", "next"]);

        let mut new = restart();
        new.feed(&result(steer, json!({"outcome": "later"})));
        assert_eq!(*new.s.transcript.slot(), Slot::held("next", HoldReason::Unconfirmed));
    }

    /// The person's stop survives a restart, so the new core holds a
    /// message the agent didn't take rather than start a turn with it.
    #[test]
    fn a_core_restarted_after_a_stop_mid_steer_still_starts_nothing() {
        let (mut agent, prompt, steer) = sending_now(Agent::steerable());
        let steer = steer[0]["id"].as_u64().expect("an id");
        agent.step(Input::Command(Command::Cancel));
        agent.feed(&result(prompt, json!({"stopReason": "end_turn"})));
        let (mut new, _) = adopted(&agent, false);
        assert_eq!(new.s, agent.s);
        let out = new.feed(&result(steer, json!({"outcome": "promptRequired"})));
        assert!(out.stdin.is_empty());
        assert_eq!(*new.s.transcript.slot(), Slot::held("next", HoldReason::Cancelled));
        assert_eq!(users(&new), ["one"]);
    }

    /// Spec "The answer lost".
    #[test]
    fn a_core_that_lost_the_answer_holds_it_saying_the_agent_may_have_it() {
        let (agent, _, _) = sending_now(Agent::steerable());
        let (new, output) = adopted(&agent, true);
        assert_eq!(*new.s.transcript.slot(), Slot::held("next", HoldReason::Unconfirmed));
        let written = sent(&output.stdin);
        assert!(written.iter().all(|line| line["method"] == "session/cancel"), "the message isn't sent: {written:?}");
        assert!(!new.s.rpc.steering());
        let said = entries(&new.s).into_iter().any(|entry| {
            matches!(entry, Entry::Notice { text, .. } if text.starts_with("the agent may have received the queued message"))
        });
        assert!(said);
    }

    /// A core restarted while the turn stops for the message sends it at
    /// the turn's end, and holds it when that end was lost.
    #[test]
    fn a_core_restarted_mid_stop_sends_it_at_the_turns_end() {
        let (agent, prompt, written) = sending_now(Agent::ready());
        assert_eq!(written[0]["method"], "session/cancel");
        let (mut new, output) = adopted(&agent, false);
        assert_eq!(new.s, agent.s);
        assert!(output.stdin.is_empty());
        let out = new.feed(&result(prompt, json!({"stopReason": "cancelled"})));
        assert_eq!(sent(&out.stdin)[0]["params"]["prompt"][0]["text"], "next");
        assert_eq!(users(&new), ["one", "next"]);

        let (new, _) = adopted(&agent, true);
        assert_eq!(*new.s.transcript.slot(), Slot::held("next", HoldReason::OutputLost));
        assert_eq!(users(&new), ["one"]);
    }

    /// A slot no answer would settle, and an answer that would settle no
    /// slot, are states this core never writes.
    #[test]
    fn a_checkpoint_whose_slot_and_steer_disagree_doesnt_read() {
        let (agent, _, _) = sending_now(Agent::steerable());
        let (state, partial) = state_of(&encode(&agent.s).expect("it fits").bytes);
        assert_eq!(state["rpc"]["outgoing"].as_array().map(Vec::len), Some(2));
        assert_eq!(state["rpc"]["outgoing"][1][1], "steer");
        let bad = |change: &dyn Fn(&mut Value)| {
            let mut state = state.clone();
            change(&mut state);
            decode(&rebuild(&state, &partial), agent.now)
        };
        let steer = Err(Unreadable::Field { name: "steer" });
        assert_eq!(bad(&|state| { state["rpc"]["outgoing"].as_array_mut().expect("a list").pop(); }), steer);
        assert_eq!(
            bad(&|state| {
                let outgoing = state["rpc"]["outgoing"].as_array_mut().expect("a list");
                outgoing.insert(1, json!([1, "steer"]));
            }),
            steer
        );
        assert_eq!(
            bad(&|state| {
                let log = state["log"].as_array_mut().expect("a log");
                log.retain(|event| event["event"] != "queue");
            }),
            steer
        );
        assert_eq!(bad(&|state| state["rpc"]["outgoing"][1] = json!([9, "steer", 1])), Err(Unreadable::Field { name: "outgoing" }));
    }

    #[test]
    fn a_session_never_checkpointed_is_adopted_new_waiting_for_its_process() {
        let adopted = adopt(&[], false, "/home/u/src", "0.3.0", PathStyle::Posix, Instant::now());
        assert_eq!(adopted.restored, Ok(()));
        assert_eq!(adopted.session.phase, Phase::Spawning { start: Start::New });
        assert!(adopted.session.joining());
        assert!(adopted.output.stdin.is_empty(), "the session sends no initialize: its process's connection does");
        assert_eq!(adopted.session.cwd, "/home/u/src");
    }

    /// A continue's state, stored with its spawn before the core saw its
    /// `SPAWNED` (agents-session-recovery 3.3): the adopted session waits
    /// for its process and, once the process is greeted, continues the
    /// conversation, never `session/new`.
    #[test]
    fn a_continue_stored_before_its_spawned_is_started_and_continues() {
        let mut agent = Agent::ready();
        agent.prompt("first");
        agent.feed(&result(3, json!({"stopReason": "end_turn"})));
        agent.step(Input::Exited {
            code: Some(1),
            stderr: b"",
        });
        assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
        let entries = agent.s.transcript.entries().count();
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let mut adopted = adopt(&bytes, false, "/elsewhere", "0.3.0", PathStyle::Posix, agent.now);
        assert_eq!(adopted.restored, Ok(()));
        assert!(adopted.session.joining());
        assert!(adopted.output.stdin.is_empty());
        assert_eq!(adopted.session.transcript.entries().count(), entries, "the log is kept");
        let out = reduce::greeted(
            &mut adopted.session,
            json!({"protocolVersion": 1, "agentCapabilities": {
                "loadSession": true, "sessionCapabilities": {"resume": {}}}}),
            agent.now,
        );
        assert_eq!(sent(&out.stdin)[0]["method"], "session/resume");

        // A fresh continue's likewise.
        let conversation = Conversation {
            id: "s1".into(),
            cwd: "/w".into(),
            continuation: Continuation::Neither,
            title: None,
            usage: None,
            retitle: false,
            fork: false,
            details: Default::default(),
        };
        let fresh = AgentSession::continuing(conversation, "0.3.0".into(), PathStyle::Posix);
        let bytes = encode(&fresh).expect("it fits").bytes;
        let mut adopted = adopt(&bytes, false, "/elsewhere", "0.3.0", PathStyle::Posix, agent.now);
        assert!(adopted.session.joining());
        let out = reduce::greeted(
            &mut adopted.session,
            json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            agent.now,
        );
        let load = &sent(&out.stdin)[0];
        assert_eq!((load["method"].as_str(), load["params"]["cwd"].as_str()), (Some("session/load"), Some("/w")));
    }

    #[test]
    fn a_session_never_checkpointed_with_a_truncated_tail_says_so_then_waits_for_its_process() {
        let adopted = adopt(&[], true, "/home/u/src", "0.3.0", PathStyle::Posix, Instant::now());
        let notices: Vec<&Event> = adopted
            .output
            .events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    Event::Added {
                        entry: Entry::Notice { .. },
                        ..
                    }
                )
            })
            .collect();
        assert_eq!(notices.len(), 1);
        assert!(adopted.session.joining());
        assert!(matches!(
            adopted.session.process.lines.partial(),
            Partial::Resyncing { .. }
        ));
    }

    #[test]
    fn a_truncated_unreadable_checkpoint_only_resyncs_its_lines() {
        let adopted = adopt(
            b"not a checkpoint",
            true,
            "/home/u/src",
            "0.3.0",
            PathStyle::Posix,
            Instant::now(),
        );
        assert_not_restored(&adopted);
        assert!(matches!(
            adopted.session.process.lines.partial(),
            Partial::Resyncing { .. }
        ));
    }
}
