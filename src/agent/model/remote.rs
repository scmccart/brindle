//! Remote Control beside the session's options (OpenSpec change
//! `agents-remote-control`, design decision 7): what the `Remote` button and
//! its menu show, what the command palette lists, and what each does.
//!
//! The state is the server's, never what was pressed: it says on only once
//! the agent has. The session's link is in the state alone: the dump and the
//! log never have it.

use crate::agent::transcript::{RemoteControl, RemoteLink, offers_remote_control};

use super::{ChatModel, Sent};

/// Why the menu's Turn On and Turn Off do nothing while a turn runs.
pub const AGENT_WORKING: &str = "The agent is working";
/// A palette command chosen while the agent works.
pub const REMOTE_WHILE_WORKING: &str = "Remote Control can't be changed while the agent is working";

/// How the button reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteLook {
    /// With the dot.
    On,
    /// Muted.
    Off,
    /// Drawn as off, and named without a word of the state.
    Unknown,
    /// The agent was asked, and hasn't answered: muted, with a spinner, and
    /// no menu.
    Changing,
}

impl RemoteLook {
    /// The menu's heading.
    pub fn heading(self) -> &'static str {
        match self {
            Self::On => "Remote Control connected",
            Self::Off | Self::Unknown | Self::Changing => "Remote Control",
        }
    }

    /// What assistive technology calls the button, whose visible word says
    /// nothing of the state.
    pub fn name(self) -> &'static str {
        match self {
            Self::On => "Remote Control, connected",
            Self::Off => "Remote Control, not connected",
            Self::Unknown => "Remote Control",
            Self::Changing => "Remote Control, changing",
        }
    }
}

/// What a row of the menu does, and a palette command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteAct {
    OpenLink,
    CopyLink,
    TurnOn,
    TurnOff,
}

impl RemoteAct {
    pub const ALL: [Self; 4] = [Self::OpenLink, Self::CopyLink, Self::TurnOn, Self::TurnOff];

    pub fn label(self) -> &'static str {
        match self {
            Self::OpenLink => "Open Session Link",
            Self::CopyLink => "Copy Session Link",
            Self::TurnOn => "Turn On",
            Self::TurnOff => "Turn Off",
        }
    }

    /// Its menu item's key.
    pub fn key(self) -> &'static str {
        match self {
            Self::OpenLink => "open",
            Self::CopyLink => "copy",
            Self::TurnOn => "on",
            Self::TurnOff => "off",
        }
    }

    /// The act whose key is `key`.
    pub fn keyed(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|act| act.key() == key)
    }
}

/// A row of the menu: what it does, and why it can't now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteRow {
    pub act: RemoteAct,
    pub disabled: Option<&'static str>,
}

/// The button and its menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteView {
    pub look: RemoteLook,
    pub rows: Vec<RemoteRow>,
}

/// Decision 7's table: what is drawn for `state`, or nothing when the agent
/// doesn't offer Remote Control (`offered`) or the server can't change it
/// (`takes`). `working` is whether a turn runs.
pub fn remote_view(offered: bool, takes: bool, state: Option<&RemoteControl>, working: bool) -> Option<RemoteView> {
    if !offered || !takes {
        return None;
    }
    let change = |act| RemoteRow { act, disabled: working.then_some(AGENT_WORKING) };
    let link = |act| RemoteRow { act, disabled: None };
    Some(match state {
        Some(RemoteControl::On { link: Some(_) }) => RemoteView {
            look: RemoteLook::On,
            rows: vec![link(RemoteAct::OpenLink), link(RemoteAct::CopyLink), change(RemoteAct::TurnOff)],
        },
        Some(RemoteControl::On { link: None }) => {
            RemoteView { look: RemoteLook::On, rows: vec![change(RemoteAct::TurnOff)] }
        }
        Some(RemoteControl::Off) => RemoteView { look: RemoteLook::Off, rows: vec![change(RemoteAct::TurnOn)] },
        None => RemoteView { look: RemoteLook::Unknown, rows: vec![change(RemoteAct::TurnOn)] },
        Some(RemoteControl::Changing { .. }) => RemoteView { look: RemoteLook::Changing, rows: Vec::new() },
    })
}

/// Which of the palette's commands apply: each while the menu has its row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RemoteActions {
    pub on: bool,
    pub off: bool,
    pub copy: bool,
}

/// What choosing an act does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteDoes {
    /// Ask the server to turn it on, or off.
    Change { on: bool },
    Open(RemoteLink),
    Copy(RemoteLink),
    /// Nothing, and the notice line says why.
    Refused(String),
    /// Nothing: the act no longer applies.
    Nothing,
}

/// The server's refusal of a change, as the notice line says it.
pub fn remote_refused(why: &str) -> String {
    format!("Remote Control wasn't changed: {}", super::queue::without_session(why))
}

impl ChatModel {
    /// Whether the session's core takes `AGENT_REMOTE` (its `WELCOME`'s
    /// `remote`): true when it changed, so the zone draws again.
    pub fn set_takes_remote(&mut self, takes: bool) -> bool {
        let changed = self.takes_remote != takes;
        self.takes_remote = takes;
        changed
    }

    /// The `Remote` button and its menu, while it shows.
    pub fn remote_view(&self) -> Option<RemoteView> {
        remote_view(
            offers_remote_control(&self.commands),
            self.takes_remote,
            self.remote.as_ref(),
            self.session.turn_running(),
        )
    }

    /// The palette's commands that apply now.
    pub fn remote_actions(&self) -> RemoteActions {
        let rows = self.remote_view().map(|view| view.rows).unwrap_or_default();
        let has = |act| rows.iter().any(|row| row.act == act);
        RemoteActions { on: has(RemoteAct::TurnOn), off: has(RemoteAct::TurnOff), copy: has(RemoteAct::CopyLink) }
    }

    /// Whether a change of Remote Control is out, which a stop ends
    /// (decision 4).
    pub(super) fn remote_changing(&self) -> bool {
        matches!(self.remote, Some(RemoteControl::Changing { .. }))
    }

    /// What `act` does now, from its row or its command: a row that went
    /// while its menu was open does nothing, nor does a change while the
    /// request for one is out.
    pub fn remote_does(&self, act: RemoteAct) -> RemoteDoes {
        let row = self.remote_view().and_then(|view| view.rows.into_iter().find(|row| row.act == act));
        let link = self.remote.as_ref().and_then(RemoteControl::link).cloned();
        let asked = self.ledger.holds(|sent| matches!(sent, Sent::RemoteControl));
        match (row, act, link) {
            (None, ..) => RemoteDoes::Nothing,
            (Some(RemoteRow { disabled: Some(_), .. }), ..) => RemoteDoes::Refused(REMOTE_WHILE_WORKING.into()),
            (Some(_), RemoteAct::TurnOn | RemoteAct::TurnOff, _) if asked => RemoteDoes::Nothing,
            (Some(_), RemoteAct::TurnOn, _) => RemoteDoes::Change { on: true },
            (Some(_), RemoteAct::TurnOff, _) => RemoteDoes::Change { on: false },
            (Some(_), RemoteAct::OpenLink, Some(link)) => RemoteDoes::Open(link),
            (Some(_), RemoteAct::CopyLink, Some(link)) => RemoteDoes::Copy(link),
            (Some(_), RemoteAct::OpenLink | RemoteAct::CopyLink, None) => RemoteDoes::Nothing,
        }
    }

    /// The dump's `--- remote-control` line while the button shows: the
    /// state, and never its link.
    pub(super) fn remote_line(&self) -> String {
        if self.remote_view().is_none() {
            return String::new();
        }
        format!("--- remote-control remote={}\n", self.remote.as_ref().map_or("unknown", RemoteControl::name))
    }
}

#[cfg(test)]
mod tests {
    use super::super::ReplyError;
    use super::super::harness::*;
    use super::*;
    use crate::agent::transcript::{AgentTurn, Event, SlashCommand, StopReason, TurnState};

    const LINK: &str = "https://claude.ai/code/session_1";

    fn on(link: Option<&str>) -> RemoteControl {
        RemoteControl::On { link: link.map(|link| RemoteLink::parse(link).expect("a link")) }
    }

    fn state(state: Option<RemoteControl>) -> Event {
        Event::RemoteControl { state }
    }

    fn command(name: &str, hint: &str) -> SlashCommand {
        SlashCommand {
            name: name.into(),
            description: "d".into(),
            hint: Some(hint.into()),
            skill: None,
            sets: None,
            prefix: false,
        }
    }

    /// A ready zone whose agent offers Remote Control, on a server that
    /// takes changes.
    fn offering() -> Zone {
        let mut zone = Zone::ready();
        zone.feed(&[Event::commands(vec![command("remote-control", "[session name | off]")])]);
        assert!(zone.model.set_takes_remote(true));
        assert!(!zone.model.set_takes_remote(true), "no change");
        zone
    }

    fn acts(view: &RemoteView) -> Vec<RemoteAct> {
        view.rows.iter().map(|row| row.act).collect()
    }

    /// Decision 7's table, each row of it, and what a running turn disables.
    #[test]
    fn every_state_has_its_button_and_menu() {
        use RemoteAct::*;
        let changing = |on| RemoteControl::Changing { on };
        let table: [(Option<RemoteControl>, RemoteLook, &str, &[RemoteAct]); 6] = [
            (Some(on(Some(LINK))), RemoteLook::On, "Remote Control connected", &[OpenLink, CopyLink, TurnOff]),
            (Some(on(None)), RemoteLook::On, "Remote Control connected", &[TurnOff]),
            (Some(RemoteControl::Off), RemoteLook::Off, "Remote Control", &[TurnOn]),
            (None, RemoteLook::Unknown, "Remote Control", &[TurnOn]),
            (Some(changing(true)), RemoteLook::Changing, "Remote Control", &[]),
            (Some(changing(false)), RemoteLook::Changing, "Remote Control", &[]),
        ];
        for (state, look, heading, rows) in table {
            let view = remote_view(true, true, state.as_ref(), false).expect("offered");
            assert_eq!((view.look, view.look.heading(), acts(&view)), (look, heading, rows.to_vec()), "{state:?}");
            assert!(view.rows.iter().all(|row| row.disabled.is_none()));
            let working = remote_view(true, true, state.as_ref(), true).expect("offered");
            assert_eq!((working.look, acts(&working)), (look, rows.to_vec()));
            for row in working.rows {
                let changes = matches!(row.act, TurnOn | TurnOff);
                assert_eq!(row.disabled, changes.then_some(AGENT_WORKING), "{:?}", row.act);
            }
            for (offered, takes) in [(false, true), (true, false), (false, false)] {
                assert_eq!(remote_view(offered, takes, state.as_ref(), false), None);
            }
        }
        // The name says the state, and claims none when it isn't known.
        let looks = [RemoteLook::On, RemoteLook::Off, RemoteLook::Changing, RemoteLook::Unknown];
        let names = ["Remote Control, connected", "Remote Control, not connected", "Remote Control, changing", "Remote Control"];
        assert_eq!(looks.map(RemoteLook::name), names);
        for act in RemoteAct::ALL {
            assert_eq!(RemoteAct::keyed(act.key()), Some(act));
        }
        assert_eq!(RemoteAct::keyed("remote"), None);
    }

    /// The model follows the server's state, and offers nothing without the
    /// command or a server that takes a change.
    #[test]
    fn the_model_shows_the_servers_state() {
        let mut zone = Zone::ready();
        zone.model.set_takes_remote(true);
        assert_eq!(zone.model.remote_view(), None, "no command");
        zone.feed(&[Event::commands(vec![command("remote-control", "[device]")])]);
        assert_eq!(zone.model.remote_view(), None, "a person's own command");
        let mut zone = offering();
        let look = |zone: &Zone| zone.model.remote_view().map(|view| view.look);
        assert_eq!(look(&zone), Some(RemoteLook::Unknown));
        zone.feed(&[state(Some(RemoteControl::Changing { on: true }))]);
        assert_eq!(look(&zone), Some(RemoteLook::Changing));
        assert_eq!(zone.model.remote_actions(), RemoteActions::default());
        assert_eq!(zone.model.remote_does(RemoteAct::TurnOn), RemoteDoes::Nothing);
        zone.feed(&[state(Some(on(Some(LINK))))]);
        assert_eq!(look(&zone), Some(RemoteLook::On));
        assert_eq!(zone.model.remote_actions(), RemoteActions { on: false, off: true, copy: true });
        zone.feed(&[state(Some(on(None)))]);
        assert_eq!(zone.model.remote_actions(), RemoteActions { on: false, off: true, copy: false });
        assert_eq!(zone.model.remote_does(RemoteAct::CopyLink), RemoteDoes::Nothing);
        zone.feed(&[state(None)]);
        assert_eq!(zone.model.remote_actions(), RemoteActions { on: true, off: false, copy: false });
        zone.model.set_takes_remote(false);
        assert_eq!((look(&zone), zone.model.remote_actions()), (None, RemoteActions::default()), "an older server");
        // A replay brings it too.
        let mut zone = offering();
        zone.replay(&[ready(), Event::commands(vec![command("remote-control", "off")]), state(Some(on(None)))]);
        assert_eq!(look(&zone), Some(RemoteLook::On));
        zone.replay(&[ready(), Event::commands(vec![command("remote-control", "off")])]);
        assert_eq!(look(&zone), Some(RemoteLook::Unknown));
    }

    /// While a change is out a stop goes to the server, whatever the zone
    /// shows, and none once it is over; with the request for one out, a
    /// second press asks nothing.
    #[test]
    fn a_change_can_be_stopped_and_is_asked_for_once() {
        let mut zone = offering();
        assert!(!zone.model.cancel(), "nothing to stop");
        zone.model.sent(5, Sent::RemoteControl);
        assert_eq!(zone.model.remote_does(RemoteAct::TurnOn), RemoteDoes::Nothing, "asked already");
        zone.feed(&[state(Some(RemoteControl::Changing { on: true }))]);
        assert!(zone.model.cancel());
        zone.model.replied(5, Ok(()));
        assert!(zone.model.cancel(), "also a second time");
        zone.feed(&[state(None)]);
        assert!(!zone.model.cancel());
        assert_eq!(zone.model.remote_does(RemoteAct::TurnOn), RemoteDoes::Change { on: true });
        zone.model.sent(6, Sent::RemoteControl);
        zone.model.replied(6, Err(ReplyError::Failed("session 1: the agent is working".into())));
        assert_eq!(zone.model.remote_does(RemoteAct::TurnOn), RemoteDoes::Change { on: true }, "refused, so again");
    }

    /// While the agent works, by a prompt or on its own, a change says so
    /// and the link still copies.
    #[test]
    fn while_the_agent_works_only_the_link_is_live() {
        let link = RemoteLink::parse(LINK).expect("a link");
        let mut zone = offering();
        zone.feed(&[state(Some(on(Some(LINK))))]);
        assert_eq!(zone.model.remote_does(RemoteAct::TurnOff), RemoteDoes::Change { on: false });
        for (begins, ends) in [
            (turn(TurnState::Working), turn(TurnState::Ended { stop: StopReason::EndTurn })),
            (agent_turn(AgentTurn::Running), agent_turn(AgentTurn::Idle)),
        ] {
            zone.feed(&[begins]);
            assert_eq!(zone.model.remote_does(RemoteAct::TurnOff), RemoteDoes::Refused(REMOTE_WHILE_WORKING.into()));
            assert_eq!(zone.model.remote_does(RemoteAct::CopyLink), RemoteDoes::Copy(link.clone()));
            assert_eq!(zone.model.remote_does(RemoteAct::OpenLink), RemoteDoes::Open(link.clone()));
            zone.feed(&[ends]);
        }
        zone.feed(&[state(Some(RemoteControl::Off))]);
        assert_eq!(zone.model.remote_does(RemoteAct::TurnOn), RemoteDoes::Change { on: true });
        assert_eq!(zone.model.remote_does(RemoteAct::TurnOff), RemoteDoes::Nothing, "its row went");
    }

    /// The dump says the state while the button shows, and never the link.
    #[test]
    fn the_dump_never_holds_the_link() {
        let mut zone = offering();
        let dump = |zone: &Zone| {
            zone.model.describe(1, true, &found(&zone.model), &linux, crate::agent::model::EpochSeconds(0))
        };
        for (now, word) in [
            (None, "unknown"),
            (Some(on(Some(LINK))), "on"),
            (Some(RemoteControl::Changing { on: false }), "changing"),
            (Some(RemoteControl::Off), "off"),
        ] {
            zone.feed(&[state(now)]);
            let dump = dump(&zone);
            assert!(dump.contains(&format!("--- remote-control remote={word}\n")), "{dump}");
            assert!(!dump.contains("claude.ai") && !dump.contains("session_1"), "{dump}");
        }
        zone.model.set_takes_remote(false);
        assert!(!dump(&zone).contains("remote-control"));
    }

    #[test]
    fn a_refusal_drops_the_session_it_names() {
        assert_eq!(
            remote_refused("session 3: the agent is working"),
            "Remote Control wasn't changed: the agent is working"
        );
    }
}
