//! What the core's log says of an agent session's turns, stops and restarts
//! (OpenSpec change `agents-stop-own-turn`, decision 5), so that a turn that
//! never ends, or a stop that does nothing, can be told from the log alone.
//! Pure: lines from what the session was before a step and what the step
//! gave. No line holds anything of the conversation, nor an agent's own
//! words (a failure's message, a stop reason it made up).

use brindle_remote_protocol::SessionId;
use brindle_transcript::{AgentState, AgentTurn, Event, StopReason, TurnState};

use crate::acp::reduce::{AgentSession, Command, Input, Output, Restart, StopDid, StopOf, Stopped};

/// What the lines need of a session before a step, and who stops in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Before {
    asked: &'static str,
    agent: &'static str,
    /// Whether a turn of a prompt runs.
    prompt: bool,
    own: AgentTurn,
    /// Whether it waits for a new conversation, a clear's among them.
    clearing: bool,
}

impl Before {
    pub(super) fn of(acp: &AgentSession, input: &Input<'_>) -> Self {
        let transcript = acp.transcript();
        Self {
            // A clear, and sending a message now, stop a turn too.
            asked: if let Input::Command(Command::Clear) = input {
                "a clear's stop"
            } else if let Input::Command(Command::SendNow) = input {
                "a stop to send a message now"
            } else {
                "a stop"
            },
            agent: agent_word(transcript.agent()),
            prompt: acp.unanswered() || matches!(transcript.turn(), TurnState::Working | TurnState::Cancelling),
            own: transcript.agent_turn(),
            clearing: acp.creating(),
        }
    }
}

/// The lines for a step of session `id`, in order: the stop it took, then
/// each turn that started or ended.
pub(super) fn step_lines(id: SessionId, before: Before, output: &Output) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(stopped) = output.stop {
        lines.push(format!("session {id}: {} (agent {}): {}", before.asked, before.agent, stop_words(stopped)));
    }
    // The agent's own turn ends with its agent in one step.
    let gone = output.events.iter().find_map(|event| {
        let Event::Agent { state } = event else { return None };
        (!matches!(state, AgentState::Ready { .. })).then(|| agent_word(state))
    });
    let Before { mut prompt, mut own, .. } = before;
    for event in &output.events {
        if let Event::Turn { state } = event {
            match state {
                TurnState::Working if !prompt => {
                    prompt = true;
                    lines.push(format!("session {id}: a prompt's turn starts"));
                }
                TurnState::Ended { stop } if prompt => {
                    prompt = false;
                    lines.push(format!("session {id}: the prompt's turn ended ({})", stop_reason(stop)));
                }
                TurnState::Failed { limit, .. } if prompt => {
                    prompt = false;
                    let how = if limit.is_some() { "refused at a limit" } else { "failed" };
                    lines.push(format!("session {id}: the prompt's turn ended ({how})"));
                }
                TurnState::Idle
                | TurnState::Working
                | TurnState::Blocked
                | TurnState::Cancelling
                | TurnState::Ended { .. }
                | TurnState::Failed { .. } => {}
            }
        } else if let Event::AgentTurn { state } = event {
            match (own, state) {
                (AgentTurn::Idle, AgentTurn::Running) => {
                    lines.push(format!("session {id}: its agent's own turn starts"));
                }
                (AgentTurn::Running | AgentTurn::Stopping, AgentTurn::Idle) => {
                    let how = match (gone, output.stop.map(|stopped| stopped.did), own) {
                        // A clear of an empty log, which no `Cleared` tells.
                        _ if before.clearing => CLEARED.to_owned(),
                        (Some(agent), _, _) => format!("its agent is {agent}"),
                        (None, Some(StopDid::AskedAgain), _) => "without the agent's word".to_owned(),
                        (None, _, AgentTurn::Stopping) => "the agent's word, after a stop".to_owned(),
                        (None, _, AgentTurn::Running | AgentTurn::Idle) => "the agent's word".to_owned(),
                    };
                    lines.push(format!("session {id}: its agent's own turn ended ({how})"));
                }
                (AgentTurn::Idle | AgentTurn::Running | AgentTurn::Stopping, _) => {}
            }
            own = *state;
        } else if let Event::Cleared { .. } = event {
            if own != AgentTurn::Idle {
                lines.push(format!("session {id}: its agent's own turn ended ({CLEARED})"));
            }
            own = AgentTurn::Idle;
        }
    }
    lines
}

/// How the agent's own turn ends with a clear.
const CLEARED: &str = "its conversation was cleared";

/// Which turn a stop was of, whether it was a second one, and what the
/// agent was sent for it.
fn stop_words(stopped: Stopped) -> String {
    let of = match stopped.of {
        StopOf::Nothing => return "no turn runs; nothing sent".to_owned(),
        StopOf::Login => return "its login; the login withdrawn".to_owned(),
        StopOf::Prompt => "the prompt's turn",
        StopOf::Own => "the agent's own turn",
        StopOf::Both => "the prompt's turn and the agent's own",
    };
    match stopped.did {
        StopDid::Asked => format!("{of}; session/cancel sent"),
        StopDid::AskedAgain => format!("{of}, stopping already; session/cancel sent again"),
        StopDid::Already => format!("{of}, stopping already; nothing sent"),
        StopDid::NoSession => format!("{of}; no conversation is open, so nothing sent"),
    }
}

/// Why an agent let go to start again does so: `why`, read while it waits.
pub(super) fn restart_words(why: Option<Restart>) -> &'static str {
    match why {
        Some(Restart::Login) => "after its login",
        Some(Restart::Clear) => "in a process of its own, for its clear",
        Some(Restart::Alone) => "in a process of its own, refused in a shared one",
        None => "for a reason not kept",
    }
}

fn agent_word(state: &AgentState) -> &'static str {
    match state {
        AgentState::Starting { .. } => "starting",
        AgentState::Choosing { .. } => "choosing",
        AgentState::LoginRequired { .. } => "waiting for a login",
        AgentState::LoggingIn { .. } => "logging in",
        AgentState::Ready { .. } => "ready",
        AgentState::Failed { .. } => "failed",
        AgentState::Exited { .. } => "exited",
        AgentState::Lost { .. } => "lost",
    }
}

fn stop_reason(stop: &StopReason) -> &'static str {
    match stop {
        StopReason::EndTurn => "end_turn",
        StopReason::MaxTokens => "max_tokens",
        StopReason::MaxTurnRequests => "max_turn_requests",
        StopReason::Refusal => "refusal",
        StopReason::Cancelled => "cancelled",
        StopReason::Other { .. } => "a reason of the agent's own",
    }
}

#[cfg(test)]
mod tests {
    use brindle_transcript::LimitHit;

    use super::*;

    const IDLE: Before =
        Before { asked: "a stop", agent: "ready", prompt: false, own: AgentTurn::Idle, clearing: false };

    fn turn(state: TurnState) -> Event {
        Event::Turn { state }
    }

    fn own(state: AgentTurn) -> Event {
        Event::AgentTurn { state }
    }

    fn lines(before: Before, stop: Option<(StopOf, StopDid)>, events: Vec<Event>) -> Vec<String> {
        let stop = stop.map(|(of, did)| Stopped { of, did });
        step_lines(3, before, &Output { events, stop, ..Output::default() })
    }

    #[test]
    fn a_prompts_turn_says_when_it_starts_and_how_it_ends() {
        assert_eq!(lines(IDLE, None, vec![turn(TurnState::Working)]), ["session 3: a prompt's turn starts"]);
        let running = Before { prompt: true, ..IDLE };
        // Blocked on a request and back is the same turn; a waiting prompt
        // starts the next in the step that ends it.
        assert!(lines(running, None, vec![turn(TurnState::Blocked), turn(TurnState::Working)]).is_empty());
        let ended = turn(TurnState::Ended { stop: StopReason::EndTurn });
        assert_eq!(
            lines(running, None, vec![ended.clone(), turn(TurnState::Working)]),
            ["session 3: the prompt's turn ended (end_turn)", "session 3: a prompt's turn starts"]
        );
        // A request with no prompt out is no turn of a prompt.
        assert!(lines(IDLE, None, vec![turn(TurnState::Blocked), ended]).is_empty());
    }

    #[test]
    fn no_line_holds_the_agents_own_words() {
        let running = Before { prompt: true, ..IDLE };
        let made_up = StopReason::Other { name: "secret words".into() };
        let limit = LimitHit { pool: Some("secret words".into()), meter: None, resets_at: None };
        for (state, how) in [
            (TurnState::Ended { stop: made_up }, "a reason of the agent's own"),
            (TurnState::failed("secret words"), "failed"),
            (TurnState::Failed { message: "secret words".into(), limit: Some(limit) }, "refused at a limit"),
        ] {
            assert_eq!(lines(running, None, vec![turn(state)]), [format!("session 3: the prompt's turn ended ({how})")]);
        }
    }

    #[test]
    fn the_agents_own_turn_says_when_it_starts_and_how_it_ends() {
        assert_eq!(lines(IDLE, None, vec![own(AgentTurn::Running)]), ["session 3: its agent's own turn starts"]);
        let running = Before { own: AgentTurn::Running, ..IDLE };
        let stopping = Before { own: AgentTurn::Stopping, ..IDLE };
        let exited = Event::Agent { state: AgentState::Exited { code: Some(1), stderr: "secret words".into() } };
        let end = || own(AgentTurn::Idle);
        let cleared = Event::Cleared { through: brindle_transcript::EntryId(4), listed: false };
        for (before, events, how) in [
            (stopping, vec![cleared], "its conversation was cleared"),
            (Before { clearing: true, ..stopping }, vec![end()], "its conversation was cleared"),
            (running, vec![end()], "the agent's word"),
            (stopping, vec![end()], "the agent's word, after a stop"),
            (stopping, vec![end(), exited], "its agent is exited"),
        ] {
            assert_eq!(lines(before, None, events), [format!("session 3: its agent's own turn ended ({how})")]);
        }
    }

    /// Each stop is one line: whose, whether one was under way, and what
    /// was sent.
    #[test]
    fn a_stop_says_what_it_was_of_and_what_was_sent() {
        let of = |of, did, events| lines(IDLE, Some((of, did)), events);
        assert_eq!(
            of(StopOf::Prompt, StopDid::Asked, vec![]),
            ["session 3: a stop (agent ready): the prompt's turn; session/cancel sent"]
        );
        assert_eq!(
            of(StopOf::Prompt, StopDid::Already, vec![]),
            ["session 3: a stop (agent ready): the prompt's turn, stopping already; nothing sent"]
        );
        assert_eq!(
            of(StopOf::Nothing, StopDid::Already, vec![]),
            ["session 3: a stop (agent ready): no turn runs; nothing sent"]
        );
        let stopping = Before { own: AgentTurn::Stopping, agent: "starting", ..IDLE };
        assert_eq!(
            lines(stopping, Some((StopOf::Own, StopDid::AskedAgain)), vec![own(AgentTurn::Idle)]),
            [
                "session 3: a stop (agent starting): the agent's own turn, stopping already; session/cancel sent again",
                "session 3: its agent's own turn ended (without the agent's word)",
            ]
        );
    }

    #[test]
    fn a_session_before_a_step_says_who_stops_it() {
        let acp = AgentSession::new("/w".into(), "0.4.0".into(), brindle_term_core::shell_integration::PathStyle::Posix);
        for (command, asked) in [
            (Command::Cancel, "a stop"),
            (Command::Clear, "a clear's stop"),
            (Command::SendNow, "a stop to send a message now"),
        ] {
            assert_eq!(Before::of(&acp, &Input::Command(command)), Before { asked, agent: "starting", ..IDLE });
        }
    }

    #[test]
    fn only_a_logins_restart_is_said_to_follow_one() {
        assert_eq!(restart_words(Some(Restart::Login)), "after its login");
        for why in [Some(Restart::Clear), Some(Restart::Alone), None] {
            assert!(!restart_words(why).contains("login"), "{why:?}");
        }
    }
}
