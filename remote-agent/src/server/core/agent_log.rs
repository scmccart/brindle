//! What the core's log says of an agent session's turns, stops and restarts
//! (OpenSpec change `agents-stop-own-turn`, decision 5), so that a turn that
//! never ends, or a stop that does nothing, can be told from the log alone.
//! Pure: lines from what the session was before a step and what the step
//! gave. No line holds anything of the conversation, nor an agent's own
//! words (a failure's message, a stop reason it made up).

use std::time::{Duration, Instant};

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
    /// Whether no permission rule allows a call of it any more.
    in_doubt: bool,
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
            in_doubt: acp.calls_in_doubt(),
        }
    }
}

/// The lines for a step of session `id` at `now`, in order: the stop it
/// took, then each turn that started or ended, those the agent starts and
/// ends at will as `flips` lets them. And once a conversation, that its
/// permission rules allow nothing more, and why (OpenSpec change
/// `agents-permission-rules`, decision 5).
pub(super) fn step_lines(id: SessionId, before: Before, output: &Output, flips: &mut Flips, now: Instant) -> Vec<String> {
    let mut lines = Vec::new();
    let again = output.stop.is_some_and(|stopped| stopped.did == StopDid::AskedAgain);
    if let Some(stopped) = output.stop {
        lines.push(format!("session {id}: {} (agent {}): {}", before.asked, before.agent, stop_words(stopped)));
    }
    if output.calls_in_doubt && !before.in_doubt {
        lines.push(format!(
            "session {id}: a message of its agent couldn't be read or was lost, so no permission rule allows a call until the conversation is cleared or the agent starts again"
        ));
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
                (AgentTurn::Idle, AgentTurn::Running) if flips.admit(now) => {
                    lines.push(format!("session {id}: its agent's own turn starts"));
                }
                (AgentTurn::Running | AgentTurn::Stopping, AgentTurn::Idle) => {
                    // Its cause, and whether the agent alone chose the moment.
                    let (how, flip) = if before.clearing {
                        // A clear of an empty log, which no `Cleared` tells.
                        (CLEARED.to_owned(), false)
                    } else if let Some(agent) = gone {
                        (format!("its agent is {agent}"), false)
                    } else if again {
                        ("without the agent's word".to_owned(), false)
                    } else if own == AgentTurn::Stopping {
                        ("the agent's word, after a stop".to_owned(), false)
                    } else {
                        ("the agent's word".to_owned(), true)
                    };
                    if !flip || flips.admit(now) {
                        lines.push(format!("session {id}: its agent's own turn ended ({how})"));
                    }
                }
                (AgentTurn::Idle, AgentTurn::Running | AgentTurn::Stopping | AgentTurn::Idle)
                | (AgentTurn::Running | AgentTurn::Stopping, AgentTurn::Running | AgentTurn::Stopping) => {}
            }
            own = *state;
        } else if let Event::Cleared { .. } = event {
            if own != AgentTurn::Idle {
                lines.push(format!("session {id}: its agent's own turn ended ({CLEARED})"));
            }
            own = AgentTurn::Idle;
        }
    }
    if flips.just_flooded() {
        lines.push(format!(
            "session {id}: its agent's own turn started and ended over {MAX_FLIPS} times within a minute; no more of these are logged until it slows down"
        ));
    }
    lines
}

/// The most lines a minute for a session's agent starting and ending turns
/// of its own at will. Stops, prompts' turns, and what a stop led to aren't
/// counted: a person or a process's end is behind each.
const MAX_FLIPS: u32 = 20;

/// The span [`MAX_FLIPS`] is counted over.
const FLIPS_SPAN: Duration = Duration::from_secs(60);

/// How often a session's agent has started and ended turns of its own, so
/// that one switching without end gives the log one line more and then
/// none, until a whole span stays within the bound. In the core's memory
/// only: a new core counts from none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Flips {
    since: Option<Instant>,
    count: u32,
    flood: Flood,
}

/// Whether a session's lines are left out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Flood {
    #[default]
    None,
    /// Since this step, whose line says so.
    Starts,
    Runs,
}

impl Flips {
    /// Counts a line at `now`: whether it is written.
    fn admit(&mut self, now: Instant) -> bool {
        let passed = self.since.map(|since| now.saturating_duration_since(since));
        if passed.is_none_or(|passed| passed >= FLIPS_SPAN) {
            // Over once the span before this one kept within the bound, or
            // had nothing at all.
            let quiet = self.count <= MAX_FLIPS || passed.is_none_or(|passed| passed >= 2 * FLIPS_SPAN);
            if quiet {
                self.flood = Flood::None;
            }
            self.since = Some(now);
            self.count = 0;
        }
        self.count = self.count.saturating_add(1);
        if self.count > MAX_FLIPS && self.flood == Flood::None {
            self.flood = Flood::Starts;
        }
        self.flood == Flood::None
    }

    /// Whether the flood started since this was last asked.
    fn just_flooded(&mut self) -> bool {
        let starts = self.flood == Flood::Starts;
        if starts {
            self.flood = Flood::Runs;
        }
        starts
    }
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
        StopOf::Request => "a request waiting with no turn",
        StopOf::RemoteControl => "a change of Remote Control",
    };
    match stopped.did {
        StopDid::Asked => format!("{of}; session/cancel sent"),
        StopDid::AskedAgain => format!("{of}, stopping already; session/cancel sent again"),
        StopDid::Already => format!("{of}, stopping already; nothing sent"),
        StopDid::TooSoon => format!("{of}, stopped just before; nothing sent"),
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
        Before { asked: "a stop", agent: "ready", prompt: false, own: AgentTurn::Idle, clearing: false, in_doubt: false };

    fn turn(state: TurnState) -> Event {
        Event::Turn { state }
    }

    fn own(state: AgentTurn) -> Event {
        Event::AgentTurn { state }
    }

    fn lines(before: Before, stop: Option<(StopOf, StopDid)>, events: Vec<Event>) -> Vec<String> {
        let stop = stop.map(|(of, did)| Stopped { of, did });
        step_lines(3, before, &Output { events, stop, ..Output::default() }, &mut Flips::default(), Instant::now())
    }

    /// An agent that starts and ends its own turn without end: 20 lines,
    /// one that says so, and nothing more until a minute within the bound.
    /// A stop in between is still told, and what came of it.
    #[test]
    fn an_agent_switching_its_own_turn_without_end_gives_a_bounded_log() {
        let (mut flips, start) = (Flips::default(), Instant::now());
        let mut said = |at: Duration, before: Before, stop: Option<Stopped>, state| {
            let output = Output { events: vec![own(state)], stop, ..Output::default() };
            step_lines(3, before, &output, &mut flips, start + at)
        };
        let running = Before { own: AgentTurn::Running, ..IDLE };
        let mut lines = Vec::new();
        for tenth in 0..3_000u32 {
            let at = Duration::from_millis(100) * tenth;
            lines.extend(said(at, IDLE, None, AgentTurn::Running));
            lines.extend(said(at, running, None, AgentTurn::Idle));
        }
        assert_eq!(lines.len(), 21, "{lines:#?}");
        assert!(lines[20].contains("over 20 times within a minute"), "{}", lines[20]);
        // Five minutes on, still flooding: a second stop and its end.
        let at = Duration::from_secs(300);
        let stopping = Before { own: AgentTurn::Stopping, ..IDLE };
        let again = Some(Stopped { of: StopOf::Own, did: StopDid::AskedAgain });
        assert_eq!(said(at, stopping, again, AgentTurn::Idle).len(), 2);
        // A turn after a quiet while is told again.
        assert_eq!(said(at + 3 * FLIPS_SPAN, IDLE, None, AgentTurn::Running), ["session 3: its agent's own turn starts"]);
    }

    /// One within the bound is always told, however long it goes on.
    #[test]
    fn an_agent_that_works_by_itself_now_and_then_is_always_logged() {
        let (mut flips, start) = (Flips::default(), Instant::now());
        for n in 0..200 {
            let output = Output { events: vec![own(AgentTurn::Running)], ..Output::default() };
            assert_eq!(step_lines(3, IDLE, &output, &mut flips, start + Duration::from_secs(4) * n).len(), 1, "{n}");
        }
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

    /// Told once, by the step that lost it.
    #[test]
    fn a_conversation_whose_rules_allow_nothing_more_says_why_once() {
        let mut acp = AgentSession::new("/w".into(), "0.4.0".into(), brindle_term_core::shell_integration::PathStyle::Posix);
        let mut said = |input: Input<'_>| {
            let (before, now) = (Before::of(&acp, &input), Instant::now());
            let output = crate::acp::reduce::step(&mut acp, input, now);
            step_lines(3, before, &output, &mut Flips::default(), now)
        };
        assert!(said(Input::Tick).is_empty());
        let lost = "session 3: a message of its agent couldn't be read or was lost, so no permission rule allows a call until the conversation is cleared or the agent starts again";
        assert_eq!(said(Input::OutputLost), [lost]);
        assert!(said(Input::OutputLost).is_empty());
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
