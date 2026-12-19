//! Where a new tab starts, apart from GPUI: the directory a launch asked
//! for, the active tab's, or its profile's own; and what it runs, by its
//! profile's kind.

use std::path::PathBuf;

use crate::{FirstPrompt, LaunchOption};
use crate::agent::model::LaunchChoice;
use crate::agent::spawn::OpenedBy;
use crate::config::{Profile, ProfileKind, RemoteProblem};
use crate::server::Host;

/// What a launch asks of its tab beyond its profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchWith {
    /// The profile as it is: what the window opens (the profile menu, the
    /// picker, a shortcut, ctrl-shift-t, the default tab at launch, a
    /// restore's).
    Profile,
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

/// What a launch's tab runs (design.md decision 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchPlan {
    /// A terminal tab, running `command` or the profile's own.
    Terminal { command: Option<(String, Vec<String>)> },
    /// An agent tab, opened as `opened` says, with its first prompt, its
    /// agent started choosing for `choose` when given, and the launch's
    /// starting values `options` for its first conversation alone
    /// (`agents-option-flags` decision 7).
    Agent { opened: OpenedBy, first: Option<FirstPrompt>, choose: Option<LaunchChoice>, options: Vec<LaunchOption> },
}

/// What a launch opens for a profile of `kind`: the profile's kind decides
/// the tab's. A launch's own profile check (`profile_for`) already matched
/// the kinds, so what the other kind asked (a command for an agent, a
/// first prompt for a terminal) only comes with a profile whose kind a
/// reload changed in between, and is dropped.
pub fn launch_plan(kind: ProfileKind, with: LaunchWith) -> LaunchPlan {
    match (kind, with) {
        (ProfileKind::Terminal, LaunchWith::Command(program, args)) => {
            LaunchPlan::Terminal { command: Some((program, args)) }
        }
        (ProfileKind::Terminal, LaunchWith::Profile | LaunchWith::Agent { .. }) => LaunchPlan::Terminal { command: None },
        (ProfileKind::Agent, LaunchWith::Agent { launched_in, first, choose, options }) => {
            LaunchPlan::Agent { opened: OpenedBy::AgentCommand(launched_in), first, choose, options }
        }
        (ProfileKind::Agent, LaunchWith::Profile | LaunchWith::Command(..)) => {
            LaunchPlan::Agent { opened: OpenedBy::Window, first: None, choose: None, options: Vec::new() }
        }
    }
}

/// What the tab of a launch (or a restored zone) that is refused says, on
/// its notice line: `problem` is why no endpoint could be named for it. The
/// profile is never run on this machine in its place (`railway R6`).
pub fn refused_text(problem: &RemoteProblem) -> String {
    format!("Brindle did not start this tab: {problem}\r\n")
}

/// The directory an agent tab on `host` is asked to start in: the one the
/// launch gave, when it means something there ([`usable_cwd`]). An agent
/// tab never follows the active tab's directory: without one, its profile's
/// `cwd`, the launching command's directory or the home directory decide
/// (`agent::spawn::directory`).
pub fn agent_cwd(requested: Option<PathBuf>, host: &Host) -> Option<PathBuf> {
    usable_cwd(requested, host)
}

/// What a window launch of an agent profile does about its directory
/// (OpenSpec change `agents-directory-picker`, design decision 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentStart {
    /// Start now, in this directory, or as the profile and the host say
    /// when there is none.
    Start(Option<PathBuf>),
    /// Ask which directory in the directory palette first.
    Ask,
}

/// Whether an agent tab on `host` asks for its directory: only when the
/// window opens it (`OpenedBy::Window`) with no usable requested directory,
/// for a profile that pins none (`pins`: a non-empty `cwd`), and in a window
/// that already has a tab (`has_tabs`: escape needs one to go back to). A
/// `brindle agent`, a profile with a `cwd`, a restore and the window's
/// first tab start as they always did.
pub fn agent_start(requested: Option<PathBuf>, host: &Host, pins: bool, opened: &OpenedBy, has_tabs: bool) -> AgentStart {
    match (agent_cwd(requested, host), opened, pins, has_tabs) {
        (Some(cwd), _, _, _) => AgentStart::Start(Some(cwd)),
        (None, OpenedBy::Window, false, true) => AgentStart::Ask,
        (None, OpenedBy::Window, true, _)
        | (None, OpenedBy::Window, false, false)
        | (None, OpenedBy::AgentCommand(_), _, _) => AgentStart::Start(None),
    }
}

/// The directory a started agent zone records as recent
/// (`agents-directory-picker` decision 9): the one it was asked for, the
/// profile's `cwd` as the host would read it (`pinned`), or the directory
/// `brindle agent` ran in; none for a start in the home directory by
/// default.
pub fn recorded_dir(asked: Option<&PathBuf>, pinned: Option<PathBuf>, opened: &OpenedBy) -> Option<PathBuf> {
    asked.cloned().or(pinned).or_else(|| match opened {
        OpenedBy::AgentCommand(dir) => dir.clone(),
        OpenedBy::Window => None,
    })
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

/// The directory a new tab of `profile` on `host` starts in, given the
/// `requested` one. A remote endpoint takes a requested directory only when
/// it means something there: an absolute POSIX path, `~` or `~/…`; this
/// machine takes any. Without a usable request, the tab follows the active
/// tab's directory unless the profile pins one ([`Profile::pins_directory`]:
/// a non-empty `cwd`).
pub fn new_tab_cwd(requested: Option<PathBuf>, host: &Host, profile: &Profile) -> NewTabCwd {
    match (usable_cwd(requested, host), profile.pins_directory()) {
        (Some(cwd), _) => NewTabCwd::Given(cwd),
        (None, false) => NewTabCwd::FollowActive,
        (None, true) => NewTabCwd::ProfileDefault,
    }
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
    use crate::config::RemoteTarget;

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
        let terminal = |command: Option<(&str, &[&str])>| LaunchPlan::Terminal {
            command: command.map(|(p, a)| (p.to_string(), a.iter().map(|a| a.to_string()).collect())),
        };
        assert_eq!(launch_plan(ProfileKind::Terminal, LaunchWith::Profile), terminal(None));
        assert_eq!(launch_plan(ProfileKind::Terminal, command.clone()), terminal(Some(("htop", &["-d"]))));
        assert_eq!(launch_plan(ProfileKind::Terminal, agent.clone()), terminal(None));
        assert_eq!(
            launch_plan(ProfileKind::Agent, agent),
            LaunchPlan::Agent { opened: OpenedBy::AgentCommand(here.clone()), first, choose: Some(LaunchChoice::Last), options: Vec::new() }
        );
        // `-o`'s values go with the launch's plan (`agents-option-flags`
        // decision 7), and not to a terminal.
        assert_eq!(
            launch_plan(ProfileKind::Agent, with_options.clone()),
            LaunchPlan::Agent { opened: OpenedBy::AgentCommand(here), first: None, choose: None, options: plan }
        );
        assert_eq!(launch_plan(ProfileKind::Terminal, with_options), terminal(None));
        let window = LaunchPlan::Agent { opened: OpenedBy::Window, first: None, choose: None, options: Vec::new() };
        assert_eq!(launch_plan(ProfileKind::Agent, LaunchWith::Profile), window);
        assert_eq!(launch_plan(ProfileKind::Agent, command), window);
    }

    /// An agent tab takes a launch's directory where it means something,
    /// and never the active tab's.
    #[test]
    fn an_agent_tab_takes_only_the_directory_it_was_given() {
        let [local, ssh, _] = hosts();
        assert_eq!(agent_cwd(None, &local), None);
        assert_eq!(agent_cwd(Some("/srv".into()), &local), Some("/srv".into()));
        assert_eq!(agent_cwd(Some("/srv".into()), &ssh), Some("/srv".into()));
        assert_eq!(agent_cwd(Some("src".into()), &ssh), None);
    }

    /// Only the window, with nothing asked or pinned, in a window with a
    /// tab, asks.
    #[test]
    fn a_window_launch_with_no_directory_and_a_tab_to_return_to_asks() {
        let [local, ssh, _] = hosts();
        let here = Some(PathBuf::from("/work"));
        for host in [&local, &ssh] {
            assert_eq!(agent_start(None, host, false, &OpenedBy::Window, true), AgentStart::Ask);
            // The window's first tab has no tab to go back to.
            assert_eq!(agent_start(None, host, false, &OpenedBy::Window, false), AgentStart::Start(None));
            // A profile's `cwd` is the answer already.
            assert_eq!(agent_start(None, host, true, &OpenedBy::Window, true), AgentStart::Start(None));
            // `brindle agent`, whatever its directory.
            for launched in [None, here.clone()] {
                for pins in [false, true] {
                    for tabs in [false, true] {
                        assert_eq!(
                            agent_start(None, host, pins, &OpenedBy::AgentCommand(launched.clone()), tabs),
                            AgentStart::Start(None)
                        );
                    }
                }
            }
        }
        // A requested directory (`-d`, a restored tab's) starts there; one that means
        // nothing on a remote endpoint doesn't count.
        assert_eq!(agent_start(Some("/srv".into()), &ssh, false, &OpenedBy::Window, true), AgentStart::Start(Some("/srv".into())));
        assert_eq!(agent_start(Some("src".into()), &ssh, false, &OpenedBy::Window, true), AgentStart::Ask);
        assert_eq!(agent_start(Some("src".into()), &local, false, &OpenedBy::Window, true), AgentStart::Start(Some("src".into())));
    }

    #[test]
    fn the_recorded_directory_is_the_one_asked_for_never_the_home_default() {
        let asked = PathBuf::from("/a");
        let pinned = PathBuf::from("/p");
        let launched = OpenedBy::AgentCommand(Some(PathBuf::from("/l")));
        assert_eq!(recorded_dir(Some(&asked), Some(pinned.clone()), &launched), Some(asked.clone()));
        assert_eq!(recorded_dir(None, Some(pinned.clone()), &launched), Some(pinned));
        assert_eq!(recorded_dir(None, None, &launched), Some(PathBuf::from("/l")));
        assert_eq!(recorded_dir(None, None, &OpenedBy::AgentCommand(None)), None);
        assert_eq!(recorded_dir(None, None, &OpenedBy::Window), None, "a start at home by default");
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
