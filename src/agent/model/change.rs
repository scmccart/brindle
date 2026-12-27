//! An absorb's two halves (OpenSpec change `agents-absorb-cost`, decisions
//! 2 and 3), as the model composes them: [`ChatModel::copy_changes`] runs
//! under `AgentShared`'s lock and copies only what changed, the entries'
//! copies sized by the conversation list ([`super::list::change`]);
//! [`ChatModel::absorb`] applies the copy with the lock released, deciding
//! and marking but rendering nothing. The draw that follows is the list's.

use crate::agent::shared::Changes;
use crate::agent::transcript::{
    Activity, AgentState, AgentTurn, Conversation, EntryId, Plan, SessionOption, Slot, SlashCommand, Transcript, TurnState,
    Window,
};

use super::list::change::Copied;
use super::{Absorbed, ChatModel};

/// The slash commands, the session's options, Remote Control's state (OpenSpec
/// change `agents-remote-control`), and the permission rules' (OpenSpec change
/// `agents-permission-rules`).
#[derive(Debug, Clone, PartialEq)]
struct Lists {
    commands: Vec<SlashCommand>,
    options: Vec<SessionOption>,
    remote: Option<crate::agent::transcript::RemoteControl>,
    rules: Option<crate::agent::transcript::RulesState>,
}

/// What the first half copied under the lock: the changes as taken, the
/// entries that changed, and the session's values when they may have
/// moved (decision 2).
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeCopy {
    changes: Changes,
    /// Copies of the entries that changed, in id order.
    entries: Vec<(EntryId, Copied)>,
    /// The turn, the agent, the conversation and the activity, when
    /// `reset`, `turn_or_agent` or `added_from` says they may have moved.
    session: Option<SessionCopy>,
    /// The slot, when `reset` or `slot_changed`.
    slot: Option<Slot>,
    /// The transcript's window, as every absorb follows it.
    window: Option<Window>,
    /// What the prompt input's footer and palettes read, when `reset` or
    /// `lists_changed`.
    lists: Option<Lists>,
    /// The agent's plans, when `reset` or `plans_changed` (OpenSpec change
    /// `agents-plans`, decision 12).
    plans: Option<Vec<Plan>>,
    /// The agent's predicted next prompt, when `reset` or
    /// `suggestion_changed` (OpenSpec change `agents-air-extensions`,
    /// decision 8).
    suggestion: Option<Option<String>>,
    /// The subagents, tasks and goal, when `reset`, `background_changed`
    /// (OpenSpec change `agents-air-background-work`), or `asks_changed`,
    /// with the subagents' requests when one of the first and the last.
    background: Option<super::children::BackgroundCopy>,
}

/// The session's values an absorb copies.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionCopy {
    turn: TurnState,
    /// The agent's own turn (OpenSpec change `agents-form-elicitation`,
    /// decision 14).
    agent_turn: AgentTurn,
    activity: Activity,
    agent: AgentState,
    conversation: Option<Conversation>,
}

/// A [`SessionCopy`]'s values, in its fields' order, for
/// [`super::Session::apply`].
pub(super) type SessionParts = (TurnState, AgentTurn, Activity, AgentState, Option<Conversation>);

impl SessionCopy {
    /// A copy of these values, as a test builds one.
    #[cfg(test)]
    pub(super) fn new(
        turn: TurnState,
        agent_turn: AgentTurn,
        activity: Activity,
        agent: AgentState,
        conversation: Option<Conversation>,
    ) -> Self {
        Self { turn, agent_turn, activity, agent, conversation }
    }

    /// The agent's state the copy carries.
    pub(super) fn agent(&self) -> &AgentState {
        &self.agent
    }

    /// The copy's values, taken apart.
    pub(super) fn into_parts(self) -> SessionParts {
        let Self { turn, agent_turn, activity, agent, conversation } = self;
        (turn, agent_turn, activity, agent, conversation)
    }
}

impl ChatModel {
    /// The first half (decision 2), run under `AgentShared`'s lock: copies
    /// of what changed, sized by the zone's own copy. Reads the model and
    /// writes nothing.
    pub fn copy_changes(&self, transcript: &Transcript, changes: Changes) -> ChangeCopy {
        let entries = self.list.copy_entries(transcript, &changes);
        let session = (changes.reset || changes.turn_or_agent || changes.added_from.is_some()).then(|| SessionCopy {
            turn: transcript.turn().clone(),
            agent_turn: transcript.agent_turn(),
            activity: transcript.activity(),
            agent: transcript.agent().clone(),
            conversation: transcript.conversation().cloned(),
        });
        let slot = (changes.reset || changes.slot_changed).then(|| transcript.slot().clone());
        let lists = (changes.reset || changes.lists_changed)
            .then(|| Lists {
                commands: transcript.commands().to_vec(),
                options: transcript.options().to_vec(),
                remote: transcript.remote_control().cloned(),
                rules: transcript.rules().cloned(),
            });
        let plans = (changes.reset || changes.plans_changed).then(|| transcript.plans().to_vec());
        let suggestion =
            (changes.reset || changes.suggestion_changed).then(|| transcript.suggestion().map(str::to_string));
        let background = Self::copy_background(transcript, &changes);
        ChangeCopy { changes, entries, session, slot, window: transcript.window(), lists, plans, suggestion, background }
    }

    /// The second half (decision 3), with the lock released: applies the
    /// copy, keeps the facts, marks what changed and decides what the
    /// change means. Renders nothing; a trim's splice comes back at once,
    /// the rest with the next [`draw`](Self::draw).
    pub fn absorb(&mut self, taken: ChangeCopy) -> Absorbed {
        let before = self.before();
        let activity = self.activity();
        let offers = self.zone_offers();
        let ChangeCopy { changes, entries, session, slot, window, lists, plans, suggestion, background } = taken;
        if let Some(suggestion) = suggestion {
            self.suggestion = suggestion;
        }
        if changes.reset {
            // A fetch in flight belongs to the copy that is gone.
            self.ledger.forget_fetches();
        }
        if changes.reset {
            self.sent.renumbered();
        }
        if changes.cleared.is_some() {
            self.sent.start_over();
        }
        let absorbing = self.list.absorb(&changes, entries);
        if !changes.reset && changes.trimmed_through.is_some() {
            // The sheet closes with its entry gone.
            self.sheet_follows();
        }
        self.image_follows();
        if let Some(copy) = session {
            // A clear the server took ends when the agent settles again,
            // whether or not it cut (`agents-clear-rename`).
            if self.clear == super::options::ClearProgress::Accepted
                && super::options::settles_clear(self.session.phase(), copy.agent())
            {
                self.clear = super::options::ClearProgress::None;
            }
            if self.session.apply(copy).turn {
                self.list.turn_moved();
            }
        }
        // The cut ends a clear; so does a replay, which says where the
        // session is now. `/rename`'s route follows the conversation.
        if changes.cleared.is_some() || (changes.reset && self.clear == super::options::ClearProgress::Accepted) {
            self.clear = super::options::ClearProgress::None;
        }
        if self.zone_offers() != offers {
            self.refresh_completion();
        }
        if absorbing.last_user_moved {
            self.list.turn_moved();
        }
        if let Some(slot) = slot {
            // "A prompt is already queued" is true only while one is: it
            // goes when the queued prompt is sent or taken away. Said of a
            // remembered enter, it goes with that.
            if matches!(slot, Slot::Empty) && !self.enter_behind() && self.refusal.as_deref() == Some(super::prompt::ALREADY_QUEUED) {
                self.refusal = None;
            }
            self.session.set_slot(slot);
        }
        if let Some(Lists { commands, options, remote, rules }) = lists {
            self.commands = commands;
            self.options = options;
            self.remote = remote;
            self.rules = rules;
            self.refresh_completion();
        }
        // The plan block's parts are built here, outside the lock.
        let plans_changed = plans.is_some_and(|plans| self.take_plans(&plans));
        self.pages.follow(window, changes.reset, changes.prepended.is_some());
        // The reconnect's replay says whether a prompt whose answer was
        // lost with the link was taken (decision 5).
        let replied =
            if changes.reset { self.ledger.take_uncertain().map(|uncertain| self.settle_uncertain(uncertain, None)) } else { None };
        // Each waiting question has a draft, and an answered one none
        // (`agents-form-elicitation`, decision 9).
        self.follow_drafts();
        // What the zone shows changed: a `done` or `error` seen before is
        // news again.
        if self.activity() != activity {
            self.seen = false;
        }
        // The subagents, tasks and goal (`agents-air-background-work`): a
        // shown subagent whose record or log went sends the zone back to
        // main, and a subagent's or task's change can move a tool row.
        let unwatch = background.is_some_and(|copy| {
            self.list.background_moved();
            self.subagent_background_moved();
            let back = self.absorb_background(copy, changes.reset);
            // A task's sheet closes with its task gone.
            self.sheet_follows();
            back
        });
        Absorbed {
            replied,
            plans_changed,
            cleared: changes.cleared,
            unwatch,
            ..self.finish(before, absorbing.splices, changes.status_from)
        }
    }
}

#[cfg(test)]
impl ChangeCopy {
    /// The entries' copies, as the tests read them.
    pub(super) fn copied(&self) -> &[(EntryId, Copied)] {
        &self.entries
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::super::*;
    use crate::agent::transcript::{Event, StopReason};

    /// `agents-air-extensions` 4.2 and 4.7: the predicted prompt comes over
    /// with its event, shows once the turn ends, and a reload turning
    /// `[agent] prompt_suggestions` off hides it at once.
    #[test]
    fn a_prediction_shows_after_the_turn_and_a_reload_hides_it() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), Event::Suggested { text: Some("Run the tests".into()) }]);
        assert_eq!(zone.model.suggestion(), None, "not while the turn works");
        zone.feed(&[turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        assert_eq!(zone.model.suggestion(), Some("Run the tests"));
        assert!(zone.model.set_suggestions(crate::config::Suggestions::Off), "a change draws again");
        assert_eq!(zone.model.suggestion(), None);
        assert!(!zone.model.set_suggestions(crate::config::Suggestions::Off), "no change");
        assert!(zone.model.set_suggestions(crate::config::Suggestions::On));
        assert_eq!(zone.model.suggestion(), Some("Run the tests"));
        zone.feed(&[Event::Suggested { text: None }]);
        assert_eq!(zone.model.suggestion(), None, "withdrawn");
    }
}
