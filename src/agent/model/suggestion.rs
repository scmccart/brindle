//! The predicted next prompt (OpenSpec change `agents-air-extensions`,
//! decision 8): whether its button shows above the prompt input, and the
//! button's one-line label. A whole pure module (`fcis R1`–`R3`): plain
//! values in and out.

use crate::agent::transcript::{AgentState, TurnState};
use crate::config::Suggestions;

use super::{AgentPhase, QueueRow, Which};

/// Whether the agent in `phase` is ready (started, not choosing, not
/// logging in, not ended).
pub(super) fn agent_ready(phase: &AgentPhase) -> bool {
    match phase {
        AgentPhase::Live(AgentState::Ready { .. }) => true,
        AgentPhase::Live(
            AgentState::Starting { .. }
            | AgentState::Choosing { .. }
            | AgentState::LoginRequired { .. }
            | AgentState::LoggingIn { .. }
            | AgentState::Failed { .. }
            | AgentState::Exited { .. }
            | AgentState::Lost { .. },
        )
        | AgentPhase::Connecting
        | AgentPhase::NotStarted(_)
        | AgentPhase::Lost { .. }
        | AgentPhase::Broken { .. } => false,
    }
}

/// The prediction the button shows: `suggestion` while no turn works, is
/// blocked or is cancelling, the agent in `agent` is ready, the queue row
/// (`slot`) holds no prompt, the setting is on and the main conversation is
/// shown (`shown`); else none. Like the prompt input, the button isn't
/// drawn while a subagent's conversation shows, since a press sends to the
/// main conversation (OpenSpec change `agents-air-background-work`,
/// decision 13). Whether the prompt input holds a draft doesn't matter.
pub fn shown_suggestion<'a>(
    turn: &TurnState,
    agent: &AgentPhase,
    slot: &QueueRow,
    setting: Suggestions,
    shown: Which,
    suggestion: Option<&'a str>,
) -> Option<&'a str> {
    let main = match shown {
        Which::Main => true,
        Which::Subagent => false,
    };
    let idle = match turn {
        TurnState::Idle | TurnState::Ended { .. } | TurnState::Failed { .. } => true,
        TurnState::Working | TurnState::Blocked | TurnState::Cancelling => false,
    };
    let empty = match slot {
        QueueRow::None => true,
        QueueRow::Waiting { .. } | QueueRow::Held { .. } => false,
    };
    let on = match setting {
        Suggestions::On => true,
        Suggestions::Off => false,
    };
    suggestion.filter(|text| idle && empty && on && main && agent_ready(agent) && !text.trim().is_empty())
}

/// The button's label: the prediction on one line, each run of line
/// breaks (and the spaces around them) one space, its ends trimmed. The
/// press sends the prediction whole, as it is.
pub fn suggestion_label(text: &str) -> String {
    text.split(['\r', '\n']).map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::{HoldReason, StopReason};

    fn ready() -> AgentPhase {
        AgentPhase::Live(AgentState::Ready { name: None, version: None })
    }

    fn shown(turn: &TurnState, agent: &AgentPhase, slot: &QueueRow, setting: Suggestions) -> Option<String> {
        shown_suggestion(turn, agent, slot, setting, Which::Main, Some("Run the tests")).map(str::to_string)
    }

    #[test]
    fn a_shown_subagent_hides_it() {
        let idle = TurnState::Idle;
        let shows = |which| shown_suggestion(&idle, &ready(), &QueueRow::None, Suggestions::On, which, Some("Run the tests"));
        assert_eq!(shows(Which::Subagent), None);
        assert_eq!(shows(Which::Main), Some("Run the tests"));
    }

    #[test]
    fn it_shows_while_no_turn_runs() {
        let shows = |turn: TurnState| shown(&turn, &ready(), &QueueRow::None, Suggestions::On).is_some();
        assert!(shows(TurnState::Idle));
        assert!(shows(TurnState::Ended { stop: StopReason::EndTurn }));
        assert!(shows(TurnState::Failed { message: "boom".into() }));
        assert!(!shows(TurnState::Working));
        assert!(!shows(TurnState::Blocked));
        assert!(!shows(TurnState::Cancelling));
    }

    #[test]
    fn it_needs_a_ready_agent() {
        let idle = TurnState::Idle;
        for phase in [
            AgentPhase::Connecting,
            AgentPhase::Live(AgentState::starting()),
            AgentPhase::Live(AgentState::Choosing { message: None }),
            AgentPhase::Live(AgentState::Exited { code: Some(0), stderr: String::new() }),
            AgentPhase::Lost { reason: "gone".into() },
        ] {
            assert_eq!(shown(&idle, &phase, &QueueRow::None, Suggestions::On), None, "{phase:?}");
        }
        assert_eq!(shown(&idle, &ready(), &QueueRow::None, Suggestions::On).as_deref(), Some("Run the tests"));
    }

    #[test]
    fn a_queued_or_held_prompt_hides_it() {
        let idle = TurnState::Idle;
        let waiting = QueueRow::Waiting { text: "next".into(), attachments: 0 };
        assert_eq!(shown(&idle, &ready(), &waiting, Suggestions::On), None);
        let held = QueueRow::Held {
            text: "next".into(),
            attachments: 0,
            reason: HoldReason::Failed,
            why: "the turn failed".into(),
            resend: super::super::Resend::Available,
        };
        assert_eq!(shown(&idle, &ready(), &held, Suggestions::On), None);
    }

    #[test]
    fn the_setting_off_hides_it() {
        assert_eq!(shown(&TurnState::Idle, &ready(), &QueueRow::None, Suggestions::Off), None);
    }

    #[test]
    fn a_draft_doesnt_matter_and_nothing_shows_without_a_prediction() {
        // The draft isn't an argument: the input's text never hides it.
        let idle = TurnState::Idle;
        assert_eq!(shown_suggestion(&idle, &ready(), &QueueRow::None, Suggestions::On, Which::Main, None), None);
        assert_eq!(
            shown_suggestion(&idle, &ready(), &QueueRow::None, Suggestions::On, Which::Main, Some(" \n ")),
            None,
            "blank"
        );
    }

    #[test]
    fn the_label_is_one_line() {
        assert_eq!(suggestion_label("Run the tests"), "Run the tests");
        assert_eq!(suggestion_label("Fix it\n\nthen\r\n  run the tests\n"), "Fix it then run the tests");
        assert_eq!(suggestion_label("  padded  "), "padded");
    }
}
