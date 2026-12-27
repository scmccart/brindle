//! How a window starts its zones' sessions (OpenSpec change
//! `e2e-move-down`, design D4): one value, [`Starts`], that the `Workspace`
//! owns and hands to each of its tabs' [`super::ZoneTreeView`]s. Its
//! production value starts on the terminal server, with the calls and the
//! arguments a start always made; a test's ([`TestStarts`]) records what
//! each start asked for and gives the zone the test made.
//!
//! This is wiring, not a decision (`fcis R1`): which profile, directory,
//! command and kind to start is decided before a start reaches it, by the
//! pure code that always decided it, and a [`NewAgent`] or a
//! [`NewTerminal`] carries that result as it is.

use std::path::PathBuf;
#[cfg(test)]
use std::cell::RefCell;
#[cfg(test)]
use std::path::Path;
#[cfg(test)]
use std::rc::Rc;

use gpui::{App, AppContext as _, Entity};

use crate::{FirstPrompt, LaunchOption};
use crate::agent::Agent;
use crate::agent::model::LaunchChoice;
use crate::agent::spawn::{ChoosingDir, OpenedBy};
use crate::agent_options::RememberedValue;
use crate::config::{Config, Profile};
use crate::server::Host;
use crate::start_dir::Requested;
use crate::terminal::Terminal;
#[cfg(test)]
use crate::terminal::Sink;

/// How the window starts a new zone's session: on the terminal server, or
/// as a test says.
#[derive(Clone)]
pub enum Starts {
    /// On the terminal server of the zone's host, as Brindle runs: an
    /// agent's with [`Agent::spawn`], [`Agent::spawn_choosing`] or
    /// [`Agent::spawn_continuing`], a terminal's with [`Terminal::spawn`].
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
    /// A new conversation, with a launch's first prompt, the values the
    /// profile remembers (`remembered`: OpenSpec change
    /// `agents-option-memory`) over its own, and the launch's starting
    /// values over both ([`Agent::spawn`]).
    Spawn {
        profile: Profile,
        host: Host,
        cwd: Option<PathBuf>,
        opened: OpenedBy,
        first: Option<FirstPrompt>,
        remembered: Vec<RememberedValue>,
        options: Vec<LaunchOption>,
    },
    /// An agent that waits for a conversation to be chosen, then does what
    /// `launch` asked ([`Agent::spawn_choosing`]); in a directory a person
    /// chose when `cwd` says so (OpenSpec change
    /// `agents-resume-asks-directory`).
    Choosing {
        profile: Profile,
        host: Host,
        cwd: ChoosingDir,
        opened: OpenedBy,
        first: Option<FirstPrompt>,
        launch: Option<LaunchChoice>,
        remembered: Vec<RememberedValue>,
    },
    /// A new conversation in the directory a person chose in the directory
    /// palette (OpenSpec change `agents-directory-picker`): started there
    /// or not at all ([`Agent::spawn_in`]).
    Chosen { profile: Profile, host: Host, dir: PathBuf, remembered: Vec<RememberedValue> },
    /// The listed conversation `conversation` continued in a new session
    /// ([`Agent::spawn_continuing`]), bringing `kept`, the values it last
    /// had in this Brindle (OpenSpec change `agents-option-restore-fresh`).
    Continuing {
        profile: Profile,
        host: Host,
        cwd: Option<PathBuf>,
        conversation: String,
        kept: Vec<brindle_remote_protocol::client::KeptOption>,
        /// A fork's, whose source's permission rules were paused
        /// ([`crate::agent::Fork`]).
        rules_paused: bool,
    },
}

/// What a new terminal zone was asked to start: [`Terminal::spawn`]'s
/// arguments, as the code that decided the start gave them. A terminal has
/// one way to start, so this is the one shape.
#[derive(Clone, Debug)]
pub struct NewTerminal {
    /// The profile whose program runs, and whose theme the terminal takes.
    pub profile: Profile,
    /// The host whose terminal server runs the session: the tab's.
    pub host: Host,
    /// A program and its arguments run in place of the profile's
    /// (`brindle terminal -e`).
    pub command: Option<(String, Vec<String>)>,
    /// The directory it starts in, asked for, chosen in the directory
    /// palette or the active zone's ([`Requested`]); `None`: as the profile
    /// says, else the remote's, else home.
    pub cwd: Option<Requested>,
}

impl Starts {
    /// The agent `request` asks for, its session starting.
    pub fn agent(&self, request: NewAgent, cx: &mut App) -> Entity<Agent> {
        match self {
            Self::Server => match request {
                NewAgent::Spawn { profile, host, cwd, opened, first, remembered, options } => {
                    cx.new(|cx| Agent::spawn(&profile, &host, cwd, opened, first, &remembered, &options, cx))
                }
                NewAgent::Choosing { profile, host, cwd, opened, first, launch, remembered } => {
                    cx.new(|cx| Agent::spawn_choosing(&profile, &host, cwd, opened, first, launch, &remembered, cx))
                }
                NewAgent::Chosen { profile, host, dir, remembered } => {
                    cx.new(|cx| Agent::spawn_in(&profile, &host, dir, &remembered, cx))
                }
                NewAgent::Continuing { profile, host, cwd, conversation, kept, rules_paused } => {
                    cx.new(|cx| Agent::spawn_continuing(&profile, &host, cwd, &conversation, kept, rules_paused, cx))
                }
            },
            #[cfg(test)]
            Self::Test(test) => test.agent(request, cx),
        }
    }

    /// The terminal `request` asks for under `config`, its session starting.
    pub fn terminal(&self, request: NewTerminal, config: &Config, cx: &mut App) -> Entity<Terminal> {
        match self {
            Self::Server => {
                let NewTerminal { profile, host, command, cwd } = request;
                cx.new(|cx| Terminal::spawn(&profile, &host, command, cwd, config, cx))
            }
            #[cfg(test)]
            Self::Test(test) => test.terminal(request, config, cx),
        }
    }
}

#[cfg(test)]
impl NewAgent {
    /// The profile the start asked for.
    pub fn profile(&self) -> &Profile {
        match self {
            Self::Spawn { profile, .. }
            | Self::Choosing { profile, .. }
            | Self::Chosen { profile, .. }
            | Self::Continuing { profile, .. } => profile,
        }
    }

    /// The directory the start asked for (`None`: as the profile and the
    /// opener say, `agent::spawn::directory`).
    pub fn cwd(&self) -> Option<&Path> {
        match self {
            Self::Spawn { cwd, .. } | Self::Continuing { cwd, .. } => cwd.as_deref(),
            Self::Choosing { cwd, .. } => cwd.dir(),
            Self::Chosen { dir, .. } => Some(dir),
        }
    }

    /// The starting values the start sends ([`Agent::spawn`]'s
    /// `spawn::starting_options`): a new conversation's profile's with the
    /// remembered ones and its launch's over them, a chooser's and a
    /// chosen directory's the profile's with the remembered ones, and none
    /// for a continue.
    pub fn starting_options(&self) -> Vec<brindle_remote_protocol::client::StartingOption> {
        use crate::agent::spawn::starting_options;
        match self {
            Self::Spawn { profile, remembered, options, .. } => starting_options(profile, remembered, options),
            Self::Choosing { profile, remembered, .. } | Self::Chosen { profile, remembered, .. } => {
                starting_options(profile, remembered, &[])
            }
            Self::Continuing { .. } => Vec::new(),
        }
    }

    /// The launch's first prompt, which only a new conversation or a
    /// chooser carries.
    pub fn first(&self) -> Option<&FirstPrompt> {
        match self {
            Self::Spawn { first, .. } | Self::Choosing { first, .. } => first.as_ref(),
            Self::Chosen { .. } | Self::Continuing { .. } => None,
        }
    }
}

#[cfg(test)]
impl NewTerminal {
    /// The directory the start asked for, however it was given.
    pub fn dir(&self) -> Option<&Path> {
        match &self.cwd {
            Some(Requested::Path(dir) | Requested::Active(dir) | Requested::Chosen(dir)) => Some(Path::new(dir)),
            None => None,
        }
    }
}

#[cfg(all(test, any(target_os = "linux", windows)))]
impl NewTerminal {
    /// What [`Terminal::spawn`] sends the terminal server for this start
    /// under `config`, with `home` as the home directory: the program and
    /// its arguments, the directory, and the environment
    /// (`terminal::spawn_request`, which the spawn calls with the same
    /// arguments).
    pub fn spawn_request(&self, config: &Config, home: Option<PathBuf>) -> crate::server::client::SpawnRequest {
        let (profile, host, command, cwd) = (&self.profile, &self.host, self.command.clone(), self.cwd.clone());
        crate::terminal::spawn_request(profile, host, command, cwd, config, home).0
    }
}

/// One start a [`TestStarts`] was asked for, of either kind.
#[cfg(test)]
#[derive(Clone, Debug)]
pub enum Asked {
    Agent(NewAgent),
    Terminal(NewTerminal),
}

/// What makes a test's agent zone for a start: given what was asked, in the
/// app.
#[cfg(test)]
pub type MakeAgent = Box<dyn Fn(&NewAgent, &mut App) -> Entity<Agent>>;

/// What makes a test's terminal for a start: given what was asked and the
/// config it was asked under, in the app.
#[cfg(test)]
pub type MakeTerminal = Box<dyn Fn(&NewTerminal, &Config, &mut App) -> Entity<Terminal>>;

/// A test's [`Starts`]: what each start asked for, in order, and the test's
/// own way of making a zone for it: an agent zone as the test says (one
/// over fake requests, or over a real core), a terminal fed by the test
/// ([`Terminal::fed`], design D5) unless the test says otherwise.
#[cfg(test)]
pub struct TestStarts {
    asked: RefCell<Vec<Asked>>,
    agent: MakeAgent,
    /// `None`: a fed terminal, its sink kept in `sinks`.
    terminal: Option<MakeTerminal>,
    sinks: RefCell<Vec<Sink>>,
}

#[cfg(test)]
impl TestStarts {
    /// Starts that make each agent with `agent`, given what was asked, and
    /// each terminal fed by the test, in the asking profile's theme: its
    /// sink is the test's ([`TestStarts::take_sinks`]).
    pub fn new(agent: impl Fn(&NewAgent, &mut App) -> Entity<Agent> + 'static) -> Rc<Self> {
        Rc::new(Self { asked: RefCell::default(), agent: Box::new(agent), terminal: None, sinks: RefCell::default() })
    }

    /// Starts whose terminals are each fed by the test, for a test that
    /// starts no agent (one that does fails, naming it).
    pub fn fed() -> Rc<Self> {
        Self::new(|asked, _| panic!("this test starts no agent: {asked:?}"))
    }

    /// Starts that make each terminal with `terminal`, given what was asked
    /// and the config, for a test that starts no agent.
    pub fn terminals(terminal: impl Fn(&NewTerminal, &Config, &mut App) -> Entity<Terminal> + 'static) -> Rc<Self> {
        Self::both(|asked, _| panic!("this test starts no agent: {asked:?}"), terminal)
    }

    /// Starts that make each agent with `agent` and each terminal with
    /// `terminal`, given what was asked (and the config): a test whose
    /// zones of both kinds are its own, such as agents and shells on one
    /// real core.
    pub fn both(
        agent: impl Fn(&NewAgent, &mut App) -> Entity<Agent> + 'static,
        terminal: impl Fn(&NewTerminal, &Config, &mut App) -> Entity<Terminal> + 'static,
    ) -> Rc<Self> {
        Rc::new(Self {
            asked: RefCell::default(),
            agent: Box::new(agent),
            terminal: Some(Box::new(terminal)),
            sinks: RefCell::default(),
        })
    }

    /// The [`Starts`] a `Workspace` is given.
    pub fn starts(self: &Rc<Self>) -> Starts {
        Starts::Test(self.clone())
    }

    /// What the starts were asked for since the last take, of both kinds,
    /// in order.
    pub fn take_asked(&self) -> Vec<Asked> {
        std::mem::take(&mut *self.asked.borrow_mut())
    }

    /// What the agent starts were asked for since the last take, in order;
    /// fails the test, naming them, when a terminal start is among them.
    pub fn take_agents(&self) -> Vec<NewAgent> {
        let asked = self.take_asked();
        let agents: Vec<NewAgent> = asked
            .iter()
            .filter_map(|start| match start {
                Asked::Agent(agent) => Some(agent.clone()),
                Asked::Terminal(_) => None,
            })
            .collect();
        assert_eq!(agents.len(), asked.len(), "a terminal start among the agent starts: {asked:?}");
        agents
    }

    /// What the terminal starts were asked for since the last take, in
    /// order; fails the test, naming them, when an agent start is among
    /// them.
    pub fn take_terminals(&self) -> Vec<NewTerminal> {
        let asked = self.take_asked();
        let terminals: Vec<NewTerminal> = asked
            .iter()
            .filter_map(|start| match start {
                Asked::Terminal(terminal) => Some(terminal.clone()),
                Asked::Agent(_) => None,
            })
            .collect();
        assert_eq!(terminals.len(), asked.len(), "an agent start among the terminal starts: {asked:?}");
        terminals
    }

    /// The sinks of the fed terminals made since the last take, in start
    /// order: what the test writes to one reaches that terminal as its
    /// session's output.
    pub fn take_sinks(&self) -> Vec<Sink> {
        std::mem::take(&mut *self.sinks.borrow_mut())
    }

    fn agent(&self, request: NewAgent, cx: &mut App) -> Entity<Agent> {
        let agent = (self.agent)(&request, cx);
        self.asked.borrow_mut().push(Asked::Agent(request));
        agent
    }

    fn terminal(&self, request: NewTerminal, config: &Config, cx: &mut App) -> Entity<Terminal> {
        let terminal = match &self.terminal {
            Some(make) => make(&request, config, cx),
            None => {
                let (terminal, sink) = Terminal::fed(config.profile_theme(&request.profile), config, cx);
                self.sinks.borrow_mut().push(sink);
                terminal
            }
        };
        self.asked.borrow_mut().push(Asked::Terminal(request));
        terminal
    }
}
