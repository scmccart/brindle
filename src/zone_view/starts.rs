//! How a window starts its zones' sessions (OpenSpec change
//! `e2e-move-down`, design D4): one value, [`Starts`], that the `Workspace`
//! owns and hands to each of its tabs' [`super::ZoneTreeView`]s. Its
//! production value starts on the terminal server, with the calls and the
//! arguments a start always made.
//!
//! This is wiring, not a decision (`fcis R1`): which profile, directory and
//! kind to start is decided before a start reaches it, by the pure code that
//! always decided it, and a [`NewAgent`] carries that result as it is.

use std::path::PathBuf;

use gpui::{App, AppContext as _, Entity};

use crate::FirstPrompt;
use crate::agent::Agent;
use crate::agent::model::LaunchChoice;
use crate::agent::spawn::OpenedBy;
use crate::config::Profile;
use crate::server::Host;

/// How the window starts a new zone's agent.
#[derive(Clone)]
pub enum Starts {
    /// On the terminal server of the zone's host, as Brindle runs:
    /// [`Agent::spawn`], [`Agent::spawn_choosing`] or
    /// [`Agent::spawn_continuing`].
    Server,
}

/// What a new agent zone was asked to start: the arguments of the
/// [`Agent`] start of the same name, as the code that decided the start
/// gave them.
#[derive(Clone, Debug)]
pub enum NewAgent {
    /// A new conversation, with a launch's first prompt ([`Agent::spawn`]).
    Spawn { profile: Profile, host: Host, cwd: Option<PathBuf>, opened: OpenedBy, first: Option<FirstPrompt> },
    /// An agent that waits for a conversation to be chosen, then does what
    /// `launch` asked ([`Agent::spawn_choosing`]).
    Choosing {
        profile: Profile,
        host: Host,
        cwd: Option<PathBuf>,
        opened: OpenedBy,
        first: Option<FirstPrompt>,
        launch: Option<LaunchChoice>,
    },
    /// The listed conversation `conversation` continued in a new session
    /// ([`Agent::spawn_continuing`]).
    Continuing { profile: Profile, host: Host, cwd: Option<PathBuf>, conversation: String },
}

impl Starts {
    /// The agent `request` asks for, its session starting.
    pub fn agent(&self, request: NewAgent, cx: &mut App) -> Entity<Agent> {
        match self {
            Self::Server => match request {
                NewAgent::Spawn { profile, host, cwd, opened, first } => {
                    cx.new(|cx| Agent::spawn(&profile, &host, cwd, opened, first, cx))
                }
                NewAgent::Choosing { profile, host, cwd, opened, first, launch } => {
                    cx.new(|cx| Agent::spawn_choosing(&profile, &host, cwd, opened, first, launch, cx))
                }
                NewAgent::Continuing { profile, host, cwd, conversation } => {
                    cx.new(|cx| Agent::spawn_continuing(&profile, &host, cwd, &conversation, cx))
                }
            },
        }
    }
}
