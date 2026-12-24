//! Rewind and Fork on a user message (OpenSpec change
//! `agents-air-session-management`, decision 10): which of a user
//! message's actions show, the rewind confirmation's words, the draft a
//! rewind puts back, a refusal's words, the rows of the rewind and fork
//! palettes, and the dump's words for them.
//!
//! The agent's point on a user entry says what it allows (decision 3), so
//! the zone needs no word of the agent's `sessionRewind` or its ACP
//! version: a point allows rewind only where the agent serves it. A whole
//! pure module (`fcis R1`–`R3`): plain values in and out.

use brindle_remote_protocol::RequestId;

use crate::agent::close::CloseText;
use crate::agent::transcript::{Conversation, Entry, EntryId, PointUse};

use super::ChatModel;
use super::list::blocks::{BlockBody, Splice};
use super::ledger::Sent;
use super::queue::{attachment_count, without_session};

/// Which of a user message's actions show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MessageActions {
    pub rewind: bool,
    pub fork: bool,
}

/// What the agent is, as the actions read it: ready, and whether its
/// terminal server takes the four management requests (`WELCOME.manage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentNow {
    pub ready: bool,
    pub manages: bool,
}

/// What the zone's turn is doing, as the actions read it: a turn runs; a
/// prompt waits in the slot; a rewind or clear sent from here is under
/// way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurnNow {
    pub running: bool,
    pub waiting: bool,
    pub managing: bool,
}

impl TurnNow {
    /// Whether nothing stops a request that changes the conversation.
    fn settled(self) -> bool {
        !self.running && !self.managing
    }
}

/// The actions user entry `entry` shows (decision 10): Rewind when its
/// point allows rewind, the agent is ready and its server manages, no turn
/// runs, no prompt waits and no rewind or clear is under way; Fork when its
/// point allows fork, the conversation forks, and the same but a waiting
/// prompt. While a turn runs neither is drawn, rather than drawn disabled.
/// Any other entry, or one without a point, shows none.
pub fn message_actions(entry: &Entry, conversation: Option<&Conversation>, agent: AgentNow, turn: TurnNow) -> MessageActions {
    let Some(point) = entry.point() else { return MessageActions::default() };
    if !agent.ready || !agent.manages || !turn.settled() {
        return MessageActions::default();
    }
    MessageActions {
        rewind: point.uses.rewinds() && !turn.waiting,
        fork: point.uses.forks() && conversation.is_some_and(|conversation| conversation.fork),
    }
}

/// Whether the whole conversation can be forked now: the conversation
/// forks, the agent is ready and its server manages, no turn runs and no
/// rewind or clear is under way.
pub fn whole_fork(conversation: Option<&Conversation>, agent: AgentNow, turn: TurnNow) -> bool {
    conversation.is_some_and(|conversation| conversation.fork) && agent.ready && agent.manages && turn.settled()
}

/// The rewind confirmation's words, `agent` being the agent's name
/// (decision 10): an Alert Dialog, as the close confirmation's.
pub fn rewind_text(agent: &str) -> CloseText {
    CloseText {
        title: "Rewind the conversation?".into(),
        lines: vec![format!("{agent} forgets this message and everything after it. Files it changed aren't changed back.")],
        action: "Rewind",
    }
}

/// The draft a rewind puts back (decision 4): the removed message's text,
/// only into an empty prompt input, and never its attachments (the cut
/// dropped the entry that referred to their kept files). `None` leaves the
/// input as it is.
pub fn restored_draft(input: &str, removed: &str) -> Option<String> {
    (input.is_empty() && !removed.is_empty()).then(|| removed.to_string())
}

/// What the window's notice line says for a refused rewind: the server's
/// words (the reducer's, or the agent's) without the session's prefix.
pub fn rewind_refused(why: &str) -> String {
    format!("the conversation wasn't rewound: {}", without_session(why))
}

/// What the window's notice line says for a refused fork.
pub fn fork_refused(why: &str) -> String {
    format!("the conversation wasn't forked: {}", without_session(why))
}

/// The Rewind button's name and tooltip (decision 10).
pub const REWIND_TO_HERE: &str = "Rewind to here";

/// The Fork button's name and tooltip (decision 10).
pub const FORK_FROM_HERE: &str = "Fork from here";

/// The notice line's words when Escape leaves a fork's question unanswered
/// (decision 5): the fork stays a conversation to open later.
pub const FORK_UNOPENED: &str = "The fork wasn't opened. It's under Agent Conversations…";

/// The rewind palette's title (`agent_rewind`).
pub const REWIND_PALETTE_TITLE: &str = "Rewind the conversation to…";

/// The fork palette's title (`agent_fork`).
pub const FORK_PALETTE_TITLE: &str = "Fork the conversation from…";

/// The title of the question of where a fork opens.
pub const FORK_PLACE_TITLE: &str = "Open the fork in…";

/// The first row of the fork palette, while the whole conversation forks.
pub const WHOLE_CONVERSATION: &str = "Whole conversation";

/// A row of the rewind or the fork palette: the user message it acts on
/// (`None`: the whole conversation), and its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRow {
    pub entry: Option<EntryId>,
    pub label: String,
}

/// A user message's label in a palette: its first line that isn't blank,
/// else its attachments counted, else "Empty message".
fn first_line(text: &str, attachments: usize) -> String {
    match text.lines().map(str::trim).find(|line| !line.is_empty()) {
        Some(line) => line.to_string(),
        None => attachment_count(attachments).unwrap_or_else(|| "Empty message".into()),
    }
}

/// The user messages of `log` (in id order) whose actions `allows`,
/// newest first, each by its first line.
fn message_rows(log: &[(EntryId, Entry)], allows: impl Fn(&Entry) -> bool) -> Vec<MessageRow> {
    log.iter()
        .rev()
        .filter(|(_, entry)| allows(entry))
        .filter_map(|(id, entry)| match entry {
            Entry::User { text, attachments, .. } => Some(MessageRow { entry: Some(*id), label: first_line(text, attachments.len()) }),
            Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        })
        .collect()
}

/// The rewind palette's rows (`agent_rewind`): the messages that offer
/// Rewind, newest first.
pub fn rewind_rows(log: &[(EntryId, Entry)], conversation: Option<&Conversation>, agent: AgentNow, turn: TurnNow) -> Vec<MessageRow> {
    message_rows(log, |entry| message_actions(entry, conversation, agent, turn).rewind)
}

/// The fork palette's rows (`agent_fork`): "Whole conversation" first while
/// the whole conversation forks, then the messages that offer Fork, newest
/// first.
pub fn fork_rows(log: &[(EntryId, Entry)], conversation: Option<&Conversation>, agent: AgentNow, turn: TurnNow) -> Vec<MessageRow> {
    let whole = whole_fork(conversation, agent, turn).then(|| MessageRow { entry: None, label: WHOLE_CONVERSATION.into() });
    whole.into_iter().chain(message_rows(log, |entry| message_actions(entry, conversation, agent, turn).fork)).collect()
}

/// Which of the two palette actions are listed in an agent zone now:
/// each only while its palette has a row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PaletteActions {
    pub rewind: bool,
    pub fork: bool,
}

/// What every user message's actions read beside its own point
/// ([`ChatModel::actions_key`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionsKey {
    agent: AgentNow,
    turn: TurnNow,
    forks: bool,
}

/// Whether a block is a user message's: its text and its attachments, one
/// bubble.
pub fn user_part(body: &BlockBody) -> bool {
    match body {
        BlockBody::UserText { .. } => true,
        BlockBody::AgentPart { .. }
        | BlockBody::Tool { .. }
        | BlockBody::Thought { .. }
        | BlockBody::Permission { .. }
        | BlockBody::Notice { .. }
        | BlockBody::Failure { .. }
        | BlockBody::Relayed { .. }
        | BlockBody::Commentary { .. }
        | BlockBody::Compaction { .. }
        | BlockBody::Question { .. }
        | BlockBody::Sent { .. }
        | BlockBody::Subagent { .. }
        | BlockBody::SubagentMessage { .. }
        | BlockBody::Steps { .. } => false,
    }
}

/// The dump's word for a point's uses (` point=…` on a user entry).
pub fn point_word(uses: PointUse) -> &'static str {
    match uses {
        PointUse::Fork => "fork",
        PointUse::Rewind => "rewind",
        PointUse::ForkAndRewind => "fork,rewind",
    }
}

/// The dump's line for the rewind confirmation, open on zone `zone`'s user
/// entry `entry`.
pub fn confirm_line(zone: u64, entry: EntryId) -> String {
    format!("--- confirm rewind target=zone:{zone} entry={entry}\n")
}

impl ChatModel {
    /// Whether the session's core takes the four management requests (its
    /// `WELCOME`'s `manage`): true when it changed, so the zone draws
    /// again.
    pub fn set_manages(&mut self, manages: bool) -> bool {
        let changed = self.manages != manages;
        self.manages = manages;
        changed
    }

    /// Whether a rewind sent from here is waiting for its answer.
    pub fn rewinding(&self) -> bool {
        self.ledger.holds(|sent| matches!(sent, Sent::Rewind { .. }))
    }

    /// Whether a fork sent from here is waiting for its answer, which the
    /// core refuses a rewind, a clear or another fork beside.
    pub fn forking(&self) -> bool {
        self.ledger.holds(|sent| matches!(sent, Sent::Fork))
    }

    /// Whether a fork before user entry `entry`, or of the whole
    /// conversation with `None`, is offered now ([`message_actions`],
    /// [`whole_fork`]).
    pub fn forks_now(&self, entry: Option<EntryId>) -> bool {
        match entry {
            Some(entry) => self.message_actions(entry).fork,
            None => {
                let (agent, turn) = self.actions_now();
                whole_fork(self.session.conversation(), agent, turn)
            }
        }
    }

    /// `AGENT_FORKED` answered `request`: true when it was the fork sent
    /// from here, which the shell then opens.
    pub fn forked(&mut self, request: RequestId) -> bool {
        matches!(self.ledger.take(request), Some(Sent::Fork))
    }

    fn actions_now(&self) -> (AgentNow, TurnNow) {
        let agent = AgentNow { ready: super::suggestion::agent_ready(self.session.phase()), manages: self.manages };
        let waiting = match self.session.slot() {
            crate::agent::transcript::Slot::Empty => false,
            crate::agent::transcript::Slot::Waiting { .. }
            | crate::agent::transcript::Slot::Held { .. }
            | crate::agent::transcript::Slot::Sending { .. } => true,
        };
        let managing = self.rewinding() || self.clearing() || self.forking();
        let turn = TurnNow { running: self.turn_running(), waiting, managing };
        (agent, turn)
    }

    /// What every user message's actions read beside its own point: the
    /// agent, the turn and whether the conversation forks. A change of it
    /// redraws the messages ([`ChatModel::actions_redraw`]).
    pub fn actions_key(&self) -> ActionsKey {
        let (agent, turn) = self.actions_now();
        ActionsKey { agent, turn, forks: self.session.conversation().is_some_and(|conversation| conversation.fork) }
    }

    /// The user messages that show an action now, with their actions, in
    /// id order.
    pub fn actions_shown(&self) -> Vec<(EntryId, MessageActions)> {
        let (agent, turn) = self.actions_now();
        let conversation = self.session.conversation();
        self.list
            .entries()
            .iter()
            .filter(|(_, entry)| matches!(entry, Entry::User { .. }))
            .map(|(id, entry)| (*id, message_actions(entry, conversation, agent, turn)))
            .filter(|(_, actions)| *actions != MessageActions::default())
            .collect()
    }

    /// A splice for the last part of each user message in `entries`, whose
    /// footer holds its actions: the list measures them again, since the
    /// footer's height follows whether it holds the actions.
    pub fn actions_redraw(&self, entries: &[EntryId]) -> Vec<Splice> {
        self.blocks()
            .iter()
            .enumerate()
            .filter(|(_, block)| block.last && user_part(&block.body) && entries.contains(&block.entry))
            .map(|(ix, _)| Splice { range: ix..ix + 1, count: 1 })
            .collect()
    }

    /// The actions user entry `entry` shows now ([`message_actions`]).
    pub fn message_actions(&self, entry: EntryId) -> MessageActions {
        let Some(held) = self.held(entry) else { return MessageActions::default() };
        let (agent, turn) = self.actions_now();
        message_actions(held, self.session.conversation(), agent, turn)
    }

    /// The rewind palette's rows now ([`rewind_rows`]).
    pub fn rewind_rows(&self) -> Vec<MessageRow> {
        let (agent, turn) = self.actions_now();
        rewind_rows(self.list.entries(), self.session.conversation(), agent, turn)
    }

    /// The fork palette's rows now ([`fork_rows`]).
    pub fn fork_rows(&self) -> Vec<MessageRow> {
        let (agent, turn) = self.actions_now();
        fork_rows(self.list.entries(), self.session.conversation(), agent, turn)
    }

    /// Which of `agent_rewind` and `agent_fork` the palette lists now.
    pub fn palette_actions(&self) -> PaletteActions {
        PaletteActions { rewind: !self.rewind_rows().is_empty(), fork: !self.fork_rows().is_empty() }
    }

    /// What the ledger records for a rewind to user entry `entry`, when it
    /// offers one now: the entry and its text, which goes back into an
    /// empty input once the agent rewound ([`restored_draft`]).
    pub fn rewind_to(&self, entry: EntryId) -> Option<Sent> {
        if !self.message_actions(entry).rewind {
            return None;
        }
        match self.held(entry)? {
            Entry::User { text, .. } => Some(Sent::Rewind { entry, text: text.clone() }),
            Entry::Agent { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            | Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
            | Entry::Compaction { .. } => None,
        }
    }

    /// The prompt input's text as last typed, which a rewind's draft reads.
    pub(super) fn input_text(&self) -> &str {
        &self.draft.0
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::super::*;
    use super::*;
    use crate::agent::transcript::{Continuation, Event, Point, StopReason};

    fn pointed(text: &str, uses: PointUse) -> Entry {
        Entry::User { text: text.into(), attachments: Vec::new(), point: Some(Point { cursor: format!("c-{text}"), uses }), steered: false }
    }

    fn forking() -> Conversation {
        Conversation { fork: true, ..conversation(Continuation::Resume) }
    }

    const READY: AgentNow = AgentNow { ready: true, manages: true };
    const IDLE: TurnNow = TurnNow { running: false, waiting: false, managing: false };

    fn shown(entry: &Entry, conversation: Option<&Conversation>, agent: AgentNow, turn: TurnNow) -> (bool, bool) {
        let actions = message_actions(entry, conversation, agent, turn);
        (actions.rewind, actions.fork)
    }

    /// Decision 10's conditions, one at a time: the point's uses, the
    /// conversation's fork, the agent ready, the server managing, no turn,
    /// an empty slot (rewind only), and no rewind or clear under way.
    #[test]
    fn each_condition_of_the_message_actions() {
        let both = pointed("hi", PointUse::ForkAndRewind);
        let fork = forking();
        assert_eq!(shown(&both, Some(&fork), READY, IDLE), (true, true));
        assert_eq!(shown(&pointed("a", PointUse::Rewind), Some(&fork), READY, IDLE), (true, false), "rewind only");
        assert_eq!(shown(&pointed("a", PointUse::Fork), Some(&fork), READY, IDLE), (false, true), "fork only");
        assert_eq!(shown(&user("no point"), Some(&fork), READY, IDLE), (false, false), "no point");
        assert_eq!(shown(&agent("a"), Some(&fork), READY, IDLE), (false, false), "not a user message");
        let unforked = conversation(Continuation::Resume);
        assert_eq!(shown(&both, Some(&unforked), READY, IDLE), (true, false), "the conversation doesn't fork");
        assert_eq!(shown(&both, None, READY, IDLE), (true, false), "no conversation");
        assert_eq!(shown(&both, Some(&fork), AgentNow { ready: false, ..READY }, IDLE), (false, false), "not ready");
        assert_eq!(shown(&both, Some(&fork), AgentNow { manages: false, ..READY }, IDLE), (false, false), "an older core");
        assert_eq!(shown(&both, Some(&fork), READY, TurnNow { running: true, ..IDLE }), (false, false), "a turn runs");
        assert_eq!(shown(&both, Some(&fork), READY, TurnNow { waiting: true, ..IDLE }), (false, true), "a prompt waits");
        assert_eq!(shown(&both, Some(&fork), READY, TurnNow { managing: true, ..IDLE }), (false, false), "a rewind is out");
    }

    #[test]
    fn the_whole_conversation_forks_while_nothing_stops_it() {
        let fork = forking();
        assert!(whole_fork(Some(&fork), READY, IDLE));
        assert!(whole_fork(Some(&fork), READY, TurnNow { waiting: true, ..IDLE }), "a waiting prompt doesn't stop a fork");
        assert!(!whole_fork(Some(&conversation(Continuation::Resume)), READY, IDLE));
        assert!(!whole_fork(None, READY, IDLE));
        assert!(!whole_fork(Some(&fork), AgentNow { manages: false, ..READY }, IDLE));
        assert!(!whole_fork(Some(&fork), AgentNow { ready: false, ..READY }, IDLE));
        assert!(!whole_fork(Some(&fork), READY, TurnNow { running: true, ..IDLE }));
        assert!(!whole_fork(Some(&fork), READY, TurnNow { managing: true, ..IDLE }));
    }

    #[test]
    fn the_rewind_confirmations_words() {
        let text = rewind_text("Claude");
        assert_eq!(text.title, "Rewind the conversation?");
        assert_eq!(text.lines, ["Claude forgets this message and everything after it. Files it changed aren't changed back."]);
        assert_eq!(text.action, "Rewind");
    }

    /// Decision 4: the text goes back only into an empty input.
    #[test]
    fn a_rewinds_draft_goes_only_into_an_empty_input() {
        assert_eq!(restored_draft("", "Fix the test").as_deref(), Some("Fix the test"));
        assert_eq!(restored_draft("typed", "Fix the test"), None);
        assert_eq!(restored_draft(" ", "Fix the test"), None, "whitespace is the person's");
        assert_eq!(restored_draft("", ""), None, "an attachments-only message has no text to restore");
    }

    #[test]
    fn a_refusal_reads_without_the_session() {
        assert_eq!(
            rewind_refused("session 4: background work is running, and rewinding would stop it"),
            "the conversation wasn't rewound: background work is running, and rewinding would stop it"
        );
        assert_eq!(fork_refused("the agent can't fork conversations"), "the conversation wasn't forked: the agent can't fork conversations");
    }

    /// The palettes' rows: newest first, each by its first line; the fork
    /// palette's "Whole conversation" first.
    #[test]
    fn the_rewind_and_fork_palettes_rows() {
        let log = vec![
            (EntryId(1), pointed("\n  First prompt  \nmore", PointUse::Fork)),
            (EntryId(2), agent("answer")),
            (EntryId(3), pointed("Second", PointUse::ForkAndRewind)),
            (EntryId(4), user("no point")),
            (EntryId(5), Entry::User { text: String::new(), attachments: Vec::new(), point: Some(Point { cursor: "c5".into(), uses: PointUse::Rewind }), steered: false }),
        ];
        let fork = forking();
        let row = |entry: Option<u64>, label: &str| MessageRow { entry: entry.map(EntryId), label: label.into() };
        assert_eq!(rewind_rows(&log, Some(&fork), READY, IDLE), [row(Some(5), "Empty message"), row(Some(3), "Second")]);
        assert_eq!(
            fork_rows(&log, Some(&fork), READY, IDLE),
            [row(None, WHOLE_CONVERSATION), row(Some(3), "Second"), row(Some(1), "First prompt")]
        );
        let unforked = conversation(Continuation::Resume);
        assert!(fork_rows(&log, Some(&unforked), READY, IDLE).is_empty(), "no fork, no rows");
        assert!(rewind_rows(&log, Some(&fork), READY, TurnNow { running: true, ..IDLE }).is_empty());
        assert_eq!(first_line("", 2), "2 attachments");
    }

    #[test]
    fn the_dumps_words() {
        assert_eq!(point_word(PointUse::Fork), "fork");
        assert_eq!(point_word(PointUse::Rewind), "rewind");
        assert_eq!(point_word(PointUse::ForkAndRewind), "fork,rewind");
        assert_eq!(confirm_line(3, EntryId(7)), "--- confirm rewind target=zone:3 entry=7\n");
    }

    fn managing_zone() -> Zone {
        let mut zone = Zone::ready();
        zone.model.set_manages(true);
        zone.feed(&[
            Event::Conversation { conversation: forking() },
            added(1, pointed("Fix the test", PointUse::ForkAndRewind)),
            added(2, agent("Done.")),
            turn(TurnState::Ended { stop: StopReason::EndTurn }),
        ]);
        zone
    }

    /// The model reads the session's facts: a turn hides both, a waiting
    /// prompt hides Rewind, an older core shows none, and the palette
    /// actions follow the rows.
    #[test]
    fn the_zone_shows_the_actions_its_session_allows() {
        let mut zone = managing_zone();
        assert_eq!(zone.model.message_actions(EntryId(1)), MessageActions { rewind: true, fork: true });
        assert_eq!(zone.model.message_actions(EntryId(2)), MessageActions::default());
        assert_eq!(zone.model.palette_actions(), PaletteActions { rewind: true, fork: true });
        zone.feed(&[turn(TurnState::Working)]);
        assert_eq!(zone.model.message_actions(EntryId(1)), MessageActions::default(), "a turn runs");
        assert_eq!(zone.model.palette_actions(), PaletteActions::default());
        zone.feed(&[queue(Slot::Waiting { text: "next".into(), attachments: Vec::new() })]);
        zone.feed(&[turn(TurnState::Ended { stop: StopReason::EndTurn })]);
        assert_eq!(zone.model.message_actions(EntryId(1)), MessageActions { rewind: false, fork: true }, "a prompt waits");
        zone.feed(&[queue(Slot::Empty)]);
        assert!(zone.model.set_manages(false));
        assert!(!zone.model.set_manages(false), "unchanged");
        assert_eq!(zone.model.message_actions(EntryId(1)), MessageActions::default(), "an older core");
        assert_eq!(zone.model.rewind_to(EntryId(1)), None);
    }

    /// A rewind sent from here: the zone reads `rewinding`, which hides the
    /// actions; its OK puts the message's text back into an empty input
    /// only; a refusal goes to the notice line in words.
    #[test]
    fn a_rewinds_answer() {
        let mut zone = managing_zone();
        let sent = zone.model.rewind_to(EntryId(1)).unwrap();
        assert_eq!(sent, Sent::Rewind { entry: EntryId(1), text: "Fix the test".into() });
        zone.model.sent(4, sent.clone());
        assert!(zone.model.rewinding());
        assert_eq!(zone.model.message_actions(EntryId(1)), MessageActions::default(), "a rewind is out");
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.lines().next().is_some_and(|line| line.ends_with(" continue=none:not-ended rewinding")), "{dump}");
        assert_eq!(zone.model.replied(4, Ok(())), Replied::SetDraft("Fix the test".into()));
        assert!(!zone.model.rewinding());

        zone.model.typed("half typed", 10, false);
        zone.model.sent(5, sent.clone());
        assert_eq!(zone.model.replied(5, Ok(())), Replied::Nothing, "the input holds the person's text");

        zone.model.sent(6, sent.clone());
        assert_eq!(
            zone.model.replied(6, Err(ReplyError::Failed("session 2: the agent is busy; try again once it's idle".into()))),
            Replied::RewindRefused("the conversation wasn't rewound: the agent is busy; try again once it's idle".into())
        );
        assert_eq!(zone.model.refusal(), None, "not beside the input");
        assert_eq!(
            zone.model.not_sent(sent.clone(), NotSent::LinkDown),
            Replied::RewindRefused(format!("the conversation wasn't rewound: {LINK_DOWN}"))
        );
        assert_eq!(zone.model.not_sent(sent, NotSent::Starting), Replied::Nothing);
        assert!(!zone.model.rewinding());
    }

    /// The dump: ` point=` on a pointed user entry, nothing on one without.
    #[test]
    fn the_dump_shows_a_user_entrys_point() {
        let mut zone = managing_zone();
        zone.feed(&[added(3, user("plain"))]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- entry 1 user point=fork,rewind \"Fix the test\"\n"), "{dump}");
        assert!(dump.contains("--- entry 3 user \"plain\"\n"), "{dump}");
        assert!(!dump.contains(" rewinding"), "{dump}");
    }
}
