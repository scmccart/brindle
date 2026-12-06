//! How a window starts its zones' sessions (OpenSpec change
//! `e2e-move-down`, design D4): one value, [`Starts`], that the `Workspace`
//! owns and hands to each of its tabs' [`super::ZoneTreeView`]s. Its
//! production value starts on the terminal server, with the calls and the
//! arguments a start always made; a test's ([`TestStarts`]) records what
//! each start asked for and gives the zone the test made.
//!
//! This is wiring, not a decision (`fcis R1`): which profile, directory and
//! kind to start is decided before a start reaches it, by the pure code that
//! always decided it, and a [`NewAgent`] carries that result as it is.

use std::path::PathBuf;
#[cfg(test)]
use std::cell::RefCell;
#[cfg(test)]
use std::path::Path;
#[cfg(test)]
use std::rc::Rc;

use gpui::{App, AppContext as _, Entity};

use crate::FirstPrompt;
use crate::agent::Agent;
use crate::agent::model::LaunchChoice;
use crate::agent::spawn::OpenedBy;
use crate::config::Profile;
use crate::server::Host;

/// How the window starts a new zone's agent: on the terminal server, or as
/// a test says.
#[derive(Clone)]
pub enum Starts {
    /// On the terminal server of the zone's host, as Brindle runs:
    /// [`Agent::spawn`], [`Agent::spawn_choosing`] or
    /// [`Agent::spawn_continuing`].
    Server,
    /// A test's: each start is recorded, and the test makes the zone.
    #[cfg(test)]
    Test(Rc<TestStarts>),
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
            #[cfg(test)]
            Self::Test(test) => test.agent(request, cx),
        }
    }
}

#[cfg(test)]
impl NewAgent {
    /// The profile the start asked for.
    pub fn profile(&self) -> &Profile {
        match self {
            Self::Spawn { profile, .. } | Self::Choosing { profile, .. } | Self::Continuing { profile, .. } => profile,
        }
    }

    /// The directory the start asked for (`None`: as the profile and the
    /// opener say, `agent::spawn::directory`).
    pub fn cwd(&self) -> Option<&Path> {
        match self {
            Self::Spawn { cwd, .. } | Self::Choosing { cwd, .. } | Self::Continuing { cwd, .. } => cwd.as_deref(),
        }
    }

    /// The launch's first prompt, which only a new conversation or a
    /// chooser carries.
    pub fn first(&self) -> Option<&FirstPrompt> {
        match self {
            Self::Spawn { first, .. } | Self::Choosing { first, .. } => first.as_ref(),
            Self::Continuing { .. } => None,
        }
    }
}

/// What makes a test's agent zone for a start: given what was asked, in the
/// app.
#[cfg(test)]
pub type MakeAgent = Box<dyn Fn(&NewAgent, &mut App) -> Entity<Agent>>;

/// A test's [`Starts`]: what each start asked for, in order, and the test's
/// own way of making an agent zone for it (one over fake requests, or over
/// a real core).
#[cfg(test)]
pub struct TestStarts {
    asked: RefCell<Vec<NewAgent>>,
    agent: MakeAgent,
}

#[cfg(test)]
impl TestStarts {
    /// Starts that make each agent with `agent`, given what was asked.
    pub fn new(agent: impl Fn(&NewAgent, &mut App) -> Entity<Agent> + 'static) -> Rc<Self> {
        Rc::new(Self { asked: RefCell::default(), agent: Box::new(agent) })
    }

    /// The [`Starts`] a `Workspace` is given.
    pub fn starts(self: &Rc<Self>) -> Starts {
        Starts::Test(self.clone())
    }

    /// What the starts were asked for since the last take, in order.
    pub fn take_asked(&self) -> Vec<NewAgent> {
        std::mem::take(&mut *self.asked.borrow_mut())
    }

    fn agent(&self, request: NewAgent, cx: &mut App) -> Entity<Agent> {
        let agent = (self.agent)(&request, cx);
        self.asked.borrow_mut().push(request);
        agent
    }
}
