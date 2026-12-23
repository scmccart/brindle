use std::time::Instant;

use brindle_term_core::shell_integration::PathStyle;
use brindle_transcript::{AgentState, Entry, EntryId, Event, NoticeLevel, NoticeWeight, Slot};

use crate::acp::reduce::{self, AgentSession, BAD_RUN_QUIET, Input, Output, Phase, ToolSupply};

use super::format::Unreadable;
use super::{Restored, read};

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
    /// The entries of the requests the checkpoint still awaited though an
    /// earlier core's clear or rewind had cut them from the log
    /// ([`Restored::cut`]); the output answers each cancelled.
    pub cut: Vec<EntryId>,
}

/// Adopts an agent session from its holder's `checkpoint`, whose tail was
/// `truncated` (its front cut, decision 11). The core then feeds the tail
/// through [`reduce::step`] as `Stdout`.
///
/// - A checkpoint that reads: the session as it was, but for the requests
///   an earlier core's cut left awaited ([`Restored::cut`]), which are
///   answered cancelled first. After a truncated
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
///
/// The end of a turn that a clear waited for may be in what was cut, so
/// adopting writes that clear's start. `supply` gives what it names (OpenSpec
/// change `agents-mcp-server`, decision 4), and is asked only then.
pub fn adopt_with(
    checkpoint: &[u8],
    truncated: bool,
    cwd: &str,
    version: &str,
    style: PathStyle,
    now: Instant,
    supply: impl FnOnce() -> Option<ToolSupply>,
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
            cut: Vec::new(),
        };
    }
    match read(checkpoint, now) {
        Ok(Restored { mut session, cut }) => {
            // Not checkpointed: the host's, which is this core's.
            session.style = style;
            let entries: Vec<EntryId> = cut.iter().map(|cancelled| cancelled.entry).collect();
            let repair = if cut.is_empty() {
                Output::default()
            } else {
                reduce::step(&mut session, Input::CutUnanswered(cut), now)
            };
            let after = if truncated {
                if session.tools().is_on() && session.may_start(&Input::OutputLost) {
                    session.tool_supply = supply();
                }
                let after = reduce::step(&mut session, Input::OutputLost, now);
                session.tool_supply = None;
                after
            } else {
                Output {
                    wake: session.process.bad.map(|bad| bad.last + BAD_RUN_QUIET),
                    ..Output::default()
                }
            };
            // The commands the last core ran for it were hung up with it
            // (`agents-client-terminals` decision 5): the requests waiting
            // on them are answered.
            let mut output = repair.then(after).then(reduce::step(&mut session, Input::TerminalsLost, now));
            // A prompt that waited for the turn the cut requests blocked
            // goes at the next tick, once its attachments are read.
            if !entries.is_empty() && matches!(session.transcript.slot(), Slot::Waiting { .. }) {
                output.wake = Some(now);
            }
            Adopted {
                session,
                output,
                restored: Ok(()),
                cut: entries,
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
                cut: Vec::new(),
            }
        }
    }
}

/// [`adopt_with`] on a host that has no server to give.
#[cfg(test)]
pub fn adopt(checkpoint: &[u8], truncated: bool, cwd: &str, version: &str, style: PathStyle, now: Instant) -> Adopted {
    adopt_with(checkpoint, truncated, cwd, version, style, now, || None)
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{Continuation, Conversation, HoldReason, Slot, TurnState};

    use crate::acp::lines::Partial;
    use crate::acp::reduce::{Command, Start, ToolServer, Which};
    use crate::acp::rpc::Purpose;
    use brindle_remote_protocol::tools::ToolToken;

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

    /// `agents-mcp-server`, decision 4: a clear waits for its turn's end,
    /// which is in the output that was cut, so its start is written here.
    /// Its new conversation has the tool as any other.
    #[test]
    fn a_clear_that_the_adoption_starts_names_the_server() {
        let mut agent = Agent::new();
        agent.s.set_tools(true);
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1, "agentInfo": {"name": "fake", "version": "1.0"}})));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent.prompt("one");
        assert_eq!(agent.step(Input::Command(Command::Clear)).reply, Some(Ok(())));
        let bytes = encode(&agent.s).expect("it fits").bytes;
        let token = ToolToken::new([7; 16]);
        let server = ToolServer { name: "brindle-3f9c2a1b".into(), command: "/opt/helper".into(), endpoint: "/run/core".into() };
        let supply = || Some(ToolSupply { server, token: token.clone() });
        let adopted = adopt_with(&bytes, true, "/home/u/src", "0.3.0", PathStyle::Posix, agent.now, supply);
        let written = sent(&adopted.output.stdin);
        let new = written.iter().find(|line| line["method"] == "session/new").expect("the clear's start");
        assert_eq!(new["params"]["mcpServers"][0]["env"][1]["value"], token.reveal());
        assert!(adopted.output.checkpoint.is_some(), "a new core knows the token before the agent does");
        let mut agent = Agent::with(adopted.session, agent.now);
        // The rest of the line that the cut fell in.
        agent.feed(b"\n");
        agent.feed(&result(new["id"].as_u64().expect("an id"), json!({"sessionId": "s2"})));
        assert_eq!(agent.s.tools().named(&token), Some(Which::Now));
        assert_eq!(agent.s.transcript.conversation().map(|held| held.id.as_str()), Some("s2"), "and it is cleared");
        assert!(!said(&agent.s).iter().any(|text| text.contains("file tool")));

        // Nothing is asked for a session that starts nothing.
        for (session, truncated) in [(&Agent::busy().s, true), (&agent.s, true), (&agent.s, false)] {
            let bytes = encode(session).expect("it fits").bytes;
            let adopted = adopt_with(&bytes, truncated, "/", "0.3.0", PathStyle::Posix, agent.now, || panic!("asked"));
            assert_eq!(adopted.session.tool_supply, None);
        }
    }

    // --- requests an earlier core cut unanswered ------------------------

    /// What a core at 9e0b0e06 left its holder, a fake agent's permission
    /// request `p1` and form `q1` having outlived the turn a clear then
    /// cut: the new conversation `s2` with one turn, both still awaited.
    const CLEARED: &[u8] = include_bytes!("../../../tests/fixtures/checkpoint/cleared-with-open-requests.bacp");

    /// The same core's after a rewind cut `p1`'s entry, 6: the turn before
    /// and the rewind's notice, `p1` still awaited.
    const REWOUND_LOG: &[u8] = include_bytes!("../../../tests/fixtures/checkpoint/rewound-with-an-open-request.bacp");

    fn adopt_old(checkpoint: &[u8]) -> Adopted {
        adopt(checkpoint, false, "/", "0.5.0", PathStyle::Posix, Instant::now())
    }

    /// `change` made to the one record of `checkpoint`.
    fn changed(checkpoint: &[u8], change: impl FnOnce(&mut Value)) -> Vec<u8> {
        let (mut state, partial) = state_of(checkpoint);
        change(&mut state);
        rebuild(&state, &partial)
    }

    fn log_of(state: &mut Value) -> &mut Vec<Value> {
        state["log"].as_array_mut().expect("a log")
    }

    /// Adopted with the requests at `cut` gone and answered with `answers`,
    /// in a state that reads back as it is and awaits nothing, so the next
    /// core answers none of them again.
    fn assert_repaired(adopted: &Adopted, cut: &[u64], answers: &[Value]) {
        assert_eq!(adopted.restored, Ok(()));
        assert_eq!(adopted.cut, cut.iter().copied().map(EntryId).collect::<Vec<_>>());
        assert_eq!(sent(&adopted.output.stdin), answers);
        assert!(adopted.output.checkpoint.is_some(), "checkpointed before the answers are written");
        assert!(adopted.session.rpc.waiting().is_empty());
        let again = adopt_old(&encode(&adopted.session).expect("it fits").bytes);
        assert_eq!((again.restored, again.cut.len()), (Ok(()), 0));
        assert_eq!(again.session, adopted.session);
        assert!(again.output.stdin.is_empty(), "answered once");
    }

    fn cancelled_permission(id: &str) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": {"outcome": "cancelled"}}})
    }

    fn said(session: &AgentSession) -> Vec<String> {
        entries(session)
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::User { text, .. } | Entry::Agent { text, .. } | Entry::Notice { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_checkpoint_awaiting_requests_an_old_clear_cut_is_restored_and_they_are_answered_cancelled() {
        let adopted = adopt_old(CLEARED);
        assert_repaired(
            &adopted,
            &[4, 5],
            &[cancelled_permission("p1"), json!({"jsonrpc": "2.0", "id": "q1", "result": {"action": "cancel"}})],
        );
        assert_eq!(said(&adopted.session), ["two", "second"]);
        assert!(adopted.output.events.is_empty(), "the log never showed them to this conversation");
        assert_eq!(adopted.session.phase, Phase::Ready { session: "s2".into() });
        let mut agent = Agent::with(adopted.session, Instant::now());
        let out = agent.prompt("three");
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(sent(&out.stdin)[0]["params"]["sessionId"], "s2");
    }

    #[test]
    fn a_checkpoint_awaiting_a_request_an_old_rewind_cut_is_restored_also_when_its_id_was_given_again() {
        let adopted = adopt_old(REWOUND_LOG);
        assert_repaired(&adopted, &[6], &[cancelled_permission("p1")]);
        assert_eq!(said(&adopted.session), ["one", "One", reduce::REWOUND]);

        let regrown = changed(REWOUND_LOG, |state| {
            for id in 4..8 {
                log_of(state).insert(id - 1, json!({"event": "added", "id": id, "entry": {"type": "user", "text": "again"}}));
            }
        });
        assert_repaired(&adopt_old(&regrown), &[6], &[cancelled_permission("p1")]);
    }

    /// The turn the cut request blocked is idle again, and a prompt that
    /// waited for it goes at the tick the adoption asks for, not before.
    #[test]
    fn a_turn_blocked_by_a_request_an_old_rewind_cut_goes_on() {
        let blocked = changed(REWOUND_LOG, |state| {
            let log = log_of(state);
            let turn = log.iter_mut().find(|event| event["event"] == "turn").expect("a turn");
            turn["state"] = json!({"turn": "blocked"});
            log.push(json!({"event": "queue", "slot": {"slot": "waiting", "text": "next"}}));
        });
        let adopted = adopt_old(&blocked);
        assert_eq!(adopted.cut, [EntryId(6)]);
        assert_eq!(sent(&adopted.output.stdin), [cancelled_permission("p1")]);
        assert_eq!(*adopted.session.transcript.turn(), TurnState::Idle);
        assert!(adopted.output.wake.is_some());
        let mut agent = Agent::with(adopted.session, Instant::now());
        let out = agent.step(Input::Tick);
        assert_eq!(sent(&out.stdin)[0]["params"]["prompt"][0]["text"], "next");
    }

    /// Only what the old cuts could write is repaired: a request awaited at
    /// an entry no clear took and no rewind could have, one the log trimmed
    /// since (a trim answers it), and one whose entry is another open
    /// request are refused as before.
    #[test]
    fn a_request_awaited_at_an_entry_no_cut_took_is_still_unreadable() {
        let refused = |checkpoint: &[u8], name: &'static str, entry: u64| {
            let adopted = adopt_old(checkpoint);
            assert_eq!(adopted.restored, Err(Unreadable::Entry { name, entry: EntryId(entry) }));
            assert_not_restored(&adopted);
        };
        // The new conversation's own entries, of an agent that can't rewind.
        for entry in [6, 9] {
            let moved = changed(CLEARED, |state| state["rpc"]["permissions"] = json!([[entry, "p1"]]));
            refused(&moved, "permissions", entry);
        }
        let trimmed = changed(CLEARED, |state| {
            let log = log_of(state);
            log.remove(1);
            log.insert(1, json!({"event": "trimmed", "through": 6, "dropped": 1}));
        });
        refused(&trimmed, "permissions", 4);
        // Before the rewind's notice, which cut nothing there.
        let kept = changed(REWOUND_LOG, |state| state["rpc"]["permissions"] = json!([[2, "p1"]]));
        refused(&kept, "permissions", 2);
        // Another fault beside it: nothing is repaired.
        let run = changed(CLEARED, |state| state["run"] = json!({"kind": "agent", "entry": 99}));
        refused(&run, "run", 99);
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
