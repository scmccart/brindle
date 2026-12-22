//! Where a new tab starts, apart from GPUI: the directory a launch asked
//! for, the active tab's, or its profile's own, or whether it asks for one
//! first; and what it runs, by its profile's kind.

use std::path::PathBuf;

use crate::{FirstPrompt, LaunchOption};
use crate::agent::model::LaunchChoice;
use crate::agent::spawn::OpenedBy;
use crate::config::{AskCwd, ProfileKind, RemoteProblem};
use crate::server::Host;

/// What a launch asks of its tab beyond its profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchWith {
    /// The profile as it is, as a person opens it at the window (the
    /// profile menu, the picker, a shortcut, ctrl-shift-t, the default tab
    /// at launch): it may ask for its directory ([`zone_start`]).
    Profile,
    /// The profile as it is, opened by no person at the window: `brindle
    /// terminal` without `-e`, or a restored tab with no record. It never
    /// asks for its directory (OpenSpec change `profiles-ask-directory`,
    /// D7.2).
    Scripted,
    /// `brindle terminal -e`: this program and its arguments instead of
    /// the profile's.
    Command(String, Vec<String>),
    /// `brindle agent`, run in `launched_in` (`None` when that couldn't be
    /// read), with its first prompt, `-c` or `-r` as `choose` (OpenSpec
    /// change `agents-session-list` decision 8), and `-o`'s starting values
    /// as `options` (`agents-option-flags`; never with `choose`).
    Agent {
        launched_in: Option<PathBuf>,
        first: Option<FirstPrompt>,
        choose: Option<LaunchChoice>,
        options: Vec<LaunchOption>,
    },
}

/// Who opened a new zone, which decides whether it may ask for its
/// directory (OpenSpec change `profiles-ask-directory`, D7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opener {
    /// A person at the window: the profile menu, the picker, a shortcut,
    /// ctrl-shift-t, a split.
    Window,
    /// A launch command (`brindle terminal`, `brindle agent`) or a restore:
    /// it never asks.
    Launch,
}

/// Who opened an agent tab: the two things that follow from it, where
/// `brindle agent` ran ([`OpenedBy`]) and whether a person is at the window
/// ([`Opener`]), come from one value, so no pairing of them that means
/// nothing can be built (`types R1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentOpener {
    /// `brindle agent`, run in this directory (`None` when it couldn't be
    /// read).
    Command(Option<PathBuf>),
    /// A person at the window.
    Window,
    /// No person and no command: a restored tab with no record, or a
    /// launch whose profile a reload made an agent's.
    Scripted,
}

impl AgentOpener {
    /// Where the agent was opened, which its start directory and its
    /// recent directory read.
    pub fn opened(&self) -> OpenedBy {
        match self {
            Self::Command(dir) => OpenedBy::AgentCommand(dir.clone()),
            Self::Window | Self::Scripted => OpenedBy::Window,
        }
    }

    /// Whether it may ask for its directory ([`zone_start`]).
    pub fn opener(&self) -> Opener {
        match self {
            Self::Window => Opener::Window,
            Self::Command(_) | Self::Scripted => Opener::Launch,
        }
    }
}

/// What a launch's tab runs (design.md decision 3), and who opened it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchPlan {
    /// A terminal tab, running `command` or the profile's own.
    Terminal { command: Option<(String, Vec<String>)>, opener: Opener },
    /// An agent tab, opened as `by` says, with its first prompt, its agent
    /// started choosing for `choose` when given, and the launch's starting
    /// values `options` for its first conversation alone
    /// (`agents-option-flags` decision 7).
    Agent {
        by: AgentOpener,
        first: Option<FirstPrompt>,
        choose: Option<LaunchChoice>,
        options: Vec<LaunchOption>,
    },
}

/// What a launch opens for a profile of `kind`: the profile's kind decides
/// the tab's. A launch's own profile check (`profile_for`) already matched
/// the kinds, so what the other kind asked (a command for an agent, a
/// first prompt for a terminal) only comes with a profile whose kind a
/// reload changed in between, and is dropped. Only [`LaunchWith::Profile`]
/// is opened at the window ([`Opener::Window`]).
pub fn launch_plan(kind: ProfileKind, with: LaunchWith) -> LaunchPlan {
    match (kind, with) {
        (ProfileKind::Terminal, LaunchWith::Command(program, args)) => {
            LaunchPlan::Terminal { command: Some((program, args)), opener: Opener::Launch }
        }
        (ProfileKind::Terminal, LaunchWith::Profile) => LaunchPlan::Terminal { command: None, opener: Opener::Window },
        (ProfileKind::Terminal, LaunchWith::Scripted | LaunchWith::Agent { .. }) => {
            LaunchPlan::Terminal { command: None, opener: Opener::Launch }
        }
        (ProfileKind::Agent, LaunchWith::Agent { launched_in, first, choose, options }) => {
            LaunchPlan::Agent { by: AgentOpener::Command(launched_in), first, choose, options }
        }
        (ProfileKind::Agent, LaunchWith::Profile) => {
            LaunchPlan::Agent { by: AgentOpener::Window, first: None, choose: None, options: Vec::new() }
        }
        (ProfileKind::Agent, LaunchWith::Scripted | LaunchWith::Command(..)) => {
            LaunchPlan::Agent { by: AgentOpener::Scripted, first: None, choose: None, options: Vec::new() }
        }
    }
}

/// What the tab of a launch (or a restored zone) that is refused says, on
/// its notice line: `problem` is why no endpoint could be named for it. The
/// profile is never run on this machine in its place (`railway R6`).
pub fn refused_text(problem: &RemoteProblem) -> String {
    format!("Brindle did not start this tab: {problem}\r\n")
}

/// Where an agent tab started choosing (`brindle agent -c`, `-r`) on `host`
/// starts: the directory the launch gave, when it means something there
/// ([`usable_cwd`]), else its profile's default. A launch command never
/// asks, and its agent never follows the active zone: without a directory,
/// its profile's `cwd`, the launching command's directory or the home
/// directory decide (`agent::spawn::directory`). An agent opened at the
/// window starts as [`zone_start`] says.
pub fn agent_cwd(requested: Option<PathBuf>, host: &Host) -> NewTabCwd {
    usable_cwd(requested, host).map_or(NewTabCwd::ProfileDefault, NewTabCwd::Given)
}

/// What a new tab of either kind does about its directory (OpenSpec
/// changes `agents-directory-picker`, design decision 1, and
/// `profiles-ask-directory`, decision 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirStart {
    /// Start now, in the directory this says.
    Start(NewTabCwd),
    /// Ask which directory in the directory palette first.
    Ask,
}

/// Whether a profile of `kind` that says `ask` (and pins a directory when
/// `pins`: a non-empty `cwd`) asks for its directory when nothing else
/// gives one: always with `ask_cwd = true`, never with `false`, and without
/// the key an agent that pins none.
fn asks(kind: ProfileKind, ask: AskCwd, pins: bool) -> bool {
    match (ask, kind) {
        (AskCwd::Always, ProfileKind::Terminal | ProfileKind::Agent) => true,
        (AskCwd::Never, ProfileKind::Terminal | ProfileKind::Agent) | (AskCwd::KindDefault, ProfileKind::Terminal) => false,
        (AskCwd::KindDefault, ProfileKind::Agent) => !pins,
    }
}

/// What Continue Agent Conversation… does about the directory it lists
/// (OpenSpec change `agents-resume-asks-directory`, decision 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListStart {
    /// Ask which directory in the directory palette first, for `host`.
    Ask { host: Host },
    /// List now, `dir` of `host`: the pane's, the profile's, or home.
    In { host: Host, dir: Option<PathBuf> },
}

/// What listing the conversations of the agent profile `profile` does about
/// its directory, given `listed`, the host and directory a list from the
/// pane would be for (`list_dir`): it asks exactly when a new tab of the
/// profile, opened at the window, would ([`asks`]), so no second setting is
/// kept in step with `ask_cwd`.
pub fn list_start(profile: &crate::config::Profile, listed: (Host, Option<PathBuf>)) -> ListStart {
    let (host, dir) = listed;
    if asks(ProfileKind::Agent, profile.ask_cwd, profile.pins_directory()) {
        ListStart::Ask { host }
    } else {
        ListStart::In { host, dir }
    }
}

/// What a new tab of a profile of `kind` on `host` does about its
/// directory, given the `requested` one. A usable request ([`usable_cwd`]:
/// `-d`, a restore's, a forwarded launch's) always starts there. Otherwise
/// it asks only when [`asks`] says so, opened at the window
/// ([`Opener::Window`]) in a window that already has a tab (`has_tabs`:
/// escape needs one to go back to): the window's first tab, a launch
/// command and a restore never ask. A tab that starts without a request
/// follows the active zone ([`NewTabCwd::FollowActive`]) unless its profile
/// pins a directory, but an agent a launch command opened starts as its
/// profile and its command say (`agent::spawn::directory`).
pub fn zone_start(
    requested: Option<PathBuf>,
    host: &Host,
    kind: ProfileKind,
    ask: AskCwd,
    pins: bool,
    opener: Opener,
    has_tabs: bool,
) -> DirStart {
    let cwd = usable_cwd(requested, host);
    if cwd.is_none() && asks(kind, ask, pins) && opener == Opener::Window && has_tabs {
        return DirStart::Ask;
    }
    let start = match (cwd, pins, kind, opener) {
        (Some(cwd), _, _, _) => NewTabCwd::Given(cwd),
        (None, true, _, _) | (None, false, ProfileKind::Agent, Opener::Launch) => NewTabCwd::ProfileDefault,
        (None, false, ProfileKind::Terminal, _) | (None, false, ProfileKind::Agent, Opener::Window) => NewTabCwd::FollowActive,
    };
    DirStart::Start(start)
}

/// The directory a started agent zone records as recent
/// (`agents-directory-picker` decision 9), by where it starts (`start`):
/// the one it was given, else the profile's `cwd` as the host would read
/// it (`pinned`), else the directory `brindle agent` ran in; none for a
/// start in the home directory by default, and none for one that follows
/// the active zone, which nobody chose (`profiles-ask-directory`, "Matched
/// to main").
pub fn recorded_dir(start: &NewTabCwd, pinned: Option<PathBuf>, opened: &OpenedBy) -> Option<PathBuf> {
    match start {
        NewTabCwd::Given(dir) => Some(dir.clone()),
        NewTabCwd::FollowActive => None,
        NewTabCwd::ProfileDefault => pinned.or_else(|| match opened {
            OpenedBy::AgentCommand(dir) => dir.clone(),
            OpenedBy::Window => None,
        }),
    }
}

/// The directory a new tab on some host starts in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewTabCwd {
    /// The one the launch asked for (`brindle terminal -d`, a restored
    /// tab's, the forwarded
    /// working directory).
    Given(PathBuf),
    /// The active tab's current directory, which the window looks up only
    /// then, and only when the active tab runs on the same endpoint.
    FollowActive,
    /// The profile's own: its `cwd`, else the session's default.
    ProfileDefault,
}

/// `requested`, when it means something on `host`: any path on this
/// machine, an absolute POSIX path, `~` or `~/…` on a remote endpoint.
fn usable_cwd(requested: Option<PathBuf>, host: &Host) -> Option<PathBuf> {
    requested.filter(|cwd| match host {
        Host::Local => true,
        Host::Remote { .. } => {
            let cwd = cwd.to_string_lossy();
            cwd.starts_with('/') || cwd == "~" || cwd.starts_with("~/")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Profile, RemoteTarget};

    /// `Workspace::launch_on`'s choice before this function: the request
    /// filtered for the host, else the active tab's directory unless the
    /// profile pins one (`active` stands for what that lookup gives).
    fn before(requested: Option<PathBuf>, host: &Host, pins: bool, active: Option<PathBuf>) -> Option<PathBuf> {
        let requested_cwd = requested.filter(|cwd| {
            if host.is_local() {
                return true;
            }
            let cwd = cwd.to_string_lossy();
            cwd.starts_with('/') || cwd == "~" || cwd.starts_with("~/")
        });
        requested_cwd.or(if !pins { active } else { None })
    }

    /// A profile that pins a directory, or one that doesn't.
    fn pinning(pins: bool) -> Profile {
        Profile { cwd: pins.then(|| "/pinned".to_string()), ..Default::default() }
    }

    /// A new terminal tab's directory as [`zone_start`] gives it for
    /// `profile`, which sets no `ask_cwd` and so never asks.
    fn new_tab_cwd(requested: Option<PathBuf>, host: &Host, profile: &Profile) -> NewTabCwd {
        let pins = profile.pins_directory();
        match zone_start(requested, host, ProfileKind::Terminal, AskCwd::KindDefault, pins, Opener::Window, true) {
            DirStart::Start(cwd) => cwd,
            DirStart::Ask => panic!("a terminal profile without ask_cwd never asks"),
        }
    }

    fn hosts() -> [Host; 3] {
        let ssh = RemoteTarget::Ssh { host: "A8".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() };
        let container = RemoteTarget::Container { engine: "docker".into(), container: "box".into(), user: None };
        [Host::Local, Host::named("A8", ssh), Host::named("box", container)]
    }

    /// Over every host kind, request and pin: what the window then does
    /// with the answer is what it did before.
    #[test]
    fn the_directory_is_the_one_it_was() {
        let requests = [None, Some("/srv/app"), Some("~"), Some("~/src"), Some("src"), Some(r"C:\src"), Some("~other")];
        let active = PathBuf::from("/active");
        for host in hosts() {
            for requested in requests.map(|r| r.map(PathBuf::from)) {
                for pins in [false, true] {
                    let applied = match new_tab_cwd(requested.clone(), &host, &pinning(pins)) {
                        NewTabCwd::Given(cwd) => Some(cwd),
                        NewTabCwd::FollowActive => Some(active.clone()),
                        NewTabCwd::ProfileDefault => None,
                    };
                    let expected = before(requested.clone(), &host, pins, Some(active.clone()));
                    assert_eq!(applied, expected, "{} {requested:?} pins={pins}", host.name());
                }
            }
        }
    }

    #[test]
    fn a_refused_tab_says_why_and_never_names_this_machine_as_the_place() {
        let unknown = refused_text(&RemoteProblem::Unknown("gone".into()));
        assert_eq!(unknown, "Brindle did not start this tab: remote `gone` isn't defined in the config\r\n");
        let inline = refused_text(&RemoteProblem::InlineTable);
        assert!(inline.contains("inline remote table is no longer read") && inline.contains("[remotes.<name>]"), "{inline}");
    }

    #[test]
    fn a_remote_endpoint_takes_only_paths_that_mean_something_there() {
        let [local, ssh, container] = hosts();
        let given = |cwd: &str| NewTabCwd::Given(PathBuf::from(cwd));
        for host in [&ssh, &container] {
            assert_eq!(new_tab_cwd(Some("/srv".into()), host, &pinning(true)), given("/srv"));
            assert_eq!(new_tab_cwd(Some("~".into()), host, &pinning(true)), given("~"));
            assert_eq!(new_tab_cwd(Some("~/src".into()), host, &pinning(true)), given("~/src"));
            assert_eq!(new_tab_cwd(Some("src".into()), host, &pinning(false)), NewTabCwd::FollowActive);
            assert_eq!(new_tab_cwd(Some(r"C:\src".into()), host, &pinning(true)), NewTabCwd::ProfileDefault);
            assert_eq!(new_tab_cwd(Some("~other".into()), host, &pinning(true)), NewTabCwd::ProfileDefault);
        }
        assert_eq!(new_tab_cwd(Some("src".into()), &local, &pinning(true)), given("src"));
        assert_eq!(new_tab_cwd(Some(r"C:\src".into()), &local, &pinning(false)), given(r"C:\src"));
    }

    /// The profile's kind decides the tab's: a terminal profile keeps a
    /// command and drops an agent launch's extras; an agent profile is
    /// opened by its command (with the launch's directory and prompt) or
    /// by the window.
    #[test]
    fn the_profile_kind_decides_what_a_launch_runs() {
        let first = FirstPrompt::new("hi".into()).ok();
        let here = Some(PathBuf::from("/work"));
        let agent =
            LaunchWith::Agent { launched_in: here.clone(), first: first.clone(), choose: Some(LaunchChoice::Last), options: Vec::new() };
        let plan = crate::parse_launch_option("mode=plan").map(|option| vec![option]).expect("a value");
        let with_options = LaunchWith::Agent { launched_in: here.clone(), first: None, choose: None, options: plan.clone() };
        let command = LaunchWith::Command("htop".into(), vec!["-d".into()]);
        let terminal = |command: Option<(&str, &[&str])>, opener| LaunchPlan::Terminal {
            command: command.map(|(p, a)| (p.to_string(), a.iter().map(|a| a.to_string()).collect())),
            opener,
        };
        assert_eq!(launch_plan(ProfileKind::Terminal, LaunchWith::Profile), terminal(None, Opener::Window));
        // `brindle terminal`, with `-e` or without, and a restore are no
        // person at the window.
        assert_eq!(launch_plan(ProfileKind::Terminal, LaunchWith::Scripted), terminal(None, Opener::Launch));
        assert_eq!(launch_plan(ProfileKind::Terminal, command.clone()), terminal(Some(("htop", &["-d"])), Opener::Launch));
        assert_eq!(launch_plan(ProfileKind::Terminal, agent.clone()), terminal(None, Opener::Launch));
        assert_eq!(
            launch_plan(ProfileKind::Agent, agent),
            LaunchPlan::Agent { by: AgentOpener::Command(here.clone()), first, choose: Some(LaunchChoice::Last), options: Vec::new() }
        );
        // `-o`'s values go with the launch's plan (`agents-option-flags`
        // decision 7), and not to a terminal.
        assert_eq!(
            launch_plan(ProfileKind::Agent, with_options.clone()),
            LaunchPlan::Agent { by: AgentOpener::Command(here), first: None, choose: None, options: plan }
        );
        assert_eq!(launch_plan(ProfileKind::Terminal, with_options), terminal(None, Opener::Launch));
        let by = |by| LaunchPlan::Agent { by, first: None, choose: None, options: Vec::new() };
        assert_eq!(launch_plan(ProfileKind::Agent, LaunchWith::Profile), by(AgentOpener::Window));
        assert_eq!(launch_plan(ProfileKind::Agent, LaunchWith::Scripted), by(AgentOpener::Scripted));
        assert_eq!(launch_plan(ProfileKind::Agent, command), by(AgentOpener::Scripted));
    }

    /// Who opened an agent tab gives both where it was opened and whether
    /// it may ask: only a person at the window may, and only `brindle
    /// agent` has a directory it ran in.
    #[test]
    fn an_agent_tabs_opener_gives_where_and_whether_it_may_ask() {
        let here = Some(PathBuf::from("/work"));
        let command = AgentOpener::Command(here.clone());
        assert_eq!((command.opened(), command.opener()), (OpenedBy::AgentCommand(here), Opener::Launch));
        assert_eq!((AgentOpener::Window.opened(), AgentOpener::Window.opener()), (OpenedBy::Window, Opener::Window));
        assert_eq!((AgentOpener::Scripted.opened(), AgentOpener::Scripted.opener()), (OpenedBy::Window, Opener::Launch));
    }

    /// An agent tab takes a launch's directory where it means something,
    /// and never the active tab's.
    #[test]
    fn an_agent_tab_takes_only_the_directory_it_was_given() {
        let [local, ssh, _] = hosts();
        assert_eq!(agent_cwd(None, &local), NewTabCwd::ProfileDefault);
        assert_eq!(agent_cwd(Some("/srv".into()), &local), NewTabCwd::Given("/srv".into()));
        assert_eq!(agent_cwd(Some("/srv".into()), &ssh), NewTabCwd::Given("/srv".into()));
        assert_eq!(agent_cwd(Some("src".into()), &ssh), NewTabCwd::ProfileDefault);
    }

    /// `profiles-ask-directory` 2.3: over kind × `ask_cwd` × pins × opener ×
    /// a tab to return to, with nothing requested, a tab asks exactly when
    /// the profile asks ([`asks`]: always with `true`, never with `false`,
    /// without it an agent that pins nothing), a person at the window opens
    /// it, and the window has a tab; and one that starts follows the active
    /// zone unless it pins or is an agent a launch command opened.
    #[test]
    fn a_tab_asks_only_when_its_profile_asks_and_a_person_opens_it_where_there_is_a_tab() {
        let [local, ssh, _] = hosts();
        let kinds = [ProfileKind::Terminal, ProfileKind::Agent];
        let asks_cwd = [AskCwd::KindDefault, AskCwd::Always, AskCwd::Never];
        for host in [&local, &ssh] {
            for (kind, ask, pins) in kinds.iter().flat_map(|k| asks_cwd.iter().flat_map(move |a| [(*k, *a, false), (*k, *a, true)])) {
                for opener in [Opener::Window, Opener::Launch] {
                    for has_tabs in [false, true] {
                        let profile_asks = match ask {
                            AskCwd::Always => true,
                            AskCwd::Never => false,
                            AskCwd::KindDefault => kind == ProfileKind::Agent && !pins,
                        };
                        let expected = if profile_asks && opener == Opener::Window && has_tabs {
                            DirStart::Ask
                        } else if pins || (kind == ProfileKind::Agent && opener == Opener::Launch) {
                            DirStart::Start(NewTabCwd::ProfileDefault)
                        } else {
                            DirStart::Start(NewTabCwd::FollowActive)
                        };
                        let got = zone_start(None, host, kind, ask, pins, opener, has_tabs);
                        assert_eq!(got, expected, "{kind:?} {ask:?} pins={pins} {opener:?} tabs={has_tabs} {}", host.name());
                    }
                }
            }
        }
        // The rows the spec names.
        let start = |kind, ask, pins, opener, tabs| zone_start(None, &local, kind, ask, pins, opener, tabs);
        let (terminal, agent) = (ProfileKind::Terminal, ProfileKind::Agent);
        assert_eq!(start(terminal, AskCwd::Always, true, Opener::Window, true), DirStart::Ask, "asks with a cwd too");
        assert_eq!(start(terminal, AskCwd::Always, true, Opener::Window, false), DirStart::Start(NewTabCwd::ProfileDefault), "the first tab");
        assert_eq!(start(terminal, AskCwd::Always, false, Opener::Launch, true), DirStart::Start(NewTabCwd::FollowActive), "brindle terminal");
        assert_eq!(start(terminal, AskCwd::KindDefault, false, Opener::Window, true), DirStart::Start(NewTabCwd::FollowActive));
        assert_eq!(start(agent, AskCwd::KindDefault, false, Opener::Window, true), DirStart::Ask, "today's agent palette");
        assert_eq!(start(agent, AskCwd::KindDefault, true, Opener::Window, true), DirStart::Start(NewTabCwd::ProfileDefault));
        assert_eq!(start(agent, AskCwd::Never, false, Opener::Window, true), DirStart::Start(NewTabCwd::FollowActive), "never asks: follows");
        assert_eq!(start(agent, AskCwd::Always, false, Opener::Launch, true), DirStart::Start(NewTabCwd::ProfileDefault), "brindle agent");
    }

    /// OpenSpec change `agents-resume-asks-directory`, decision 1: a list for
    /// an agent profile asks exactly when a new tab of it opened at the
    /// window would, whatever its `ask_cwd` and whether it sets a `cwd`;
    /// otherwise it lists the host and directory it was given.
    #[test]
    fn a_list_asks_exactly_when_a_new_tab_of_the_profile_would() {
        let [local, ssh, _] = hosts();
        for host in [&local, &ssh] {
            for ask in [AskCwd::KindDefault, AskCwd::Always, AskCwd::Never] {
                for cwd in [None, Some("/work".to_string()), Some(String::new())] {
                    let profile = Profile { ask_cwd: ask, cwd: cwd.clone(), ..Default::default() };
                    let listed = (host.clone(), Some(PathBuf::from("/pane")));
                    let tab = zone_start(None, host, ProfileKind::Agent, ask, profile.pins_directory(), Opener::Window, true);
                    let expected = match tab {
                        DirStart::Ask => ListStart::Ask { host: host.clone() },
                        DirStart::Start(_) => ListStart::In { host: host.clone(), dir: Some(PathBuf::from("/pane")) },
                    };
                    assert_eq!(list_start(&profile, listed), expected, "{ask:?} cwd={cwd:?} {}", host.name());
                }
            }
        }
        // The rows the spec names.
        let with = |ask, cwd: Option<&str>| Profile { ask_cwd: ask, cwd: cwd.map(str::to_string), ..Default::default() };
        let listed = || (Host::Local, None);
        assert_eq!(list_start(&with(AskCwd::KindDefault, None), listed()), ListStart::Ask { host: Host::Local }, "no cwd, no ask_cwd");
        assert_eq!(list_start(&with(AskCwd::Always, Some("~/src")), listed()), ListStart::Ask { host: Host::Local }, "ask_cwd = true");
        assert_eq!(list_start(&with(AskCwd::KindDefault, Some("~/notes")), listed()), ListStart::In { host: Host::Local, dir: None });
        assert_eq!(list_start(&with(AskCwd::Never, None), listed()), ListStart::In { host: Host::Local, dir: None }, "ask_cwd = false");
    }

    /// A requested directory (`-d`, a restored tab's) always starts there,
    /// whatever the profile says; one that means nothing on a remote
    /// endpoint doesn't count, so the profile may still ask.
    #[test]
    fn a_usable_request_always_starts_and_an_unusable_one_doesnt_count() {
        let [local, ssh, _] = hosts();
        let given = |cwd: &str| DirStart::Start(NewTabCwd::Given(cwd.into()));
        for kind in [ProfileKind::Terminal, ProfileKind::Agent] {
            for ask in [AskCwd::KindDefault, AskCwd::Always, AskCwd::Never] {
                assert_eq!(zone_start(Some("/srv".into()), &ssh, kind, ask, false, Opener::Window, true), given("/srv"));
                assert_eq!(zone_start(Some("src".into()), &local, kind, ask, false, Opener::Window, true), given("src"));
            }
        }
        assert_eq!(zone_start(Some("src".into()), &ssh, ProfileKind::Agent, AskCwd::KindDefault, false, Opener::Window, true), DirStart::Ask);
        assert_eq!(zone_start(Some("src".into()), &ssh, ProfileKind::Terminal, AskCwd::Always, false, Opener::Window, true), DirStart::Ask);
    }

    #[test]
    fn the_recorded_directory_is_the_one_asked_for_never_the_home_default() {
        let asked = NewTabCwd::Given(PathBuf::from("/a"));
        let default = NewTabCwd::ProfileDefault;
        let pinned = PathBuf::from("/p");
        let launched = OpenedBy::AgentCommand(Some(PathBuf::from("/l")));
        assert_eq!(recorded_dir(&asked, Some(pinned.clone()), &launched), Some(PathBuf::from("/a")));
        assert_eq!(recorded_dir(&default, Some(pinned.clone()), &launched), Some(pinned.clone()));
        assert_eq!(recorded_dir(&default, None, &launched), Some(PathBuf::from("/l")));
        assert_eq!(recorded_dir(&default, None, &OpenedBy::AgentCommand(None)), None);
        assert_eq!(recorded_dir(&default, None, &OpenedBy::Window), None, "a start at home by default");
        // `profiles-ask-directory`: an agent that never asks follows the
        // active zone, which nobody chose, so nothing is recorded, pin or
        // not.
        assert_eq!(recorded_dir(&NewTabCwd::FollowActive, None, &OpenedBy::Window), None, "followed");
        assert_eq!(recorded_dir(&NewTabCwd::FollowActive, Some(pinned), &OpenedBy::Window), None, "followed");
    }

    #[test]
    fn without_a_request_a_pin_wins_over_the_active_tab() {
        for host in hosts() {
            assert_eq!(new_tab_cwd(None, &host, &pinning(false)), NewTabCwd::FollowActive);
            assert_eq!(new_tab_cwd(None, &host, &pinning(true)), NewTabCwd::ProfileDefault);
        }
    }

    /// A blank `cwd` is none: the tab follows the active tab, as the start
    /// order's own rule has it (`start_dir`), and as an agent's does.
    #[test]
    fn a_blank_cwd_doesnt_pin_a_new_tab() {
        let blank = Profile { cwd: Some(String::new()), ..Default::default() };
        for host in hosts() {
            assert_eq!(new_tab_cwd(None, &host, &blank), NewTabCwd::FollowActive, "{}", host.name());
        }
    }
}
