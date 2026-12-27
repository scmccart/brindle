//! What an agent session's start asks the terminal server for
//! (`SPAWN_AGENT`): the profile's command and arguments, the directory it
//! starts in, and its environment (design.md decision 2).
//!
//! Pure: the caller reads Brindle's environment, its home directory and
//! the launching command's directory, and passes them in.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::LaunchOption;
use crate::agent::transcript::Conversation;
use crate::agent_options::RememberedValue;
use crate::config::{Config, OptionSetting, Profile, ProfileKind};
use crate::server::Host;
use crate::start_dir::{Inputs, Requested, Source, local_start, remote_start};
pub use crate::server::agent::{AgentRestartRequest, AgentSpawnRequest, Keeping};
use brindle_remote_protocol::client::{AgentConversation, KeptOption, MAX_STARTING_OPTIONS, StartingOption};
use brindle_term_core::directory::normal_dir;
use brindle_term_core::shell_integration::PathStyle;

/// The variables that describe a terminal, which an agent (on plain pipes,
/// with no grid) doesn't get from Brindle: those Brindle sets for its
/// terminals and any it inherited. Brindle sets no shell-integration
/// variables of its own (the scripts are sourced from the user's rc files
/// and read none), so there are none of those to drop.
pub const TERMINAL_ONLY: [&str; 4] = ["TERM", "COLORTERM", "TERM_PROGRAM", "TERM_PROGRAM_VERSION"];

/// What opened the agent tab, which decides the directory a profile with
/// no `cwd` starts in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenedBy {
    /// `brindle agent`, run in this directory (`None` when it couldn't be
    /// read).
    AgentCommand(Option<PathBuf>),
    /// The profile menu, the picker, a shortcut, ctrl-shift-t, a split or
    /// the default profile at launch: no launching shell of its own.
    Window,
}

/// The directory an agent that chooses a conversation starts in (OpenSpec
/// change `agents-resume-asks-directory`, decision 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChoosingDir {
    /// As asked of the start, or `None`: as the profile and what opened it
    /// say ([`directory`]).
    Asked(Option<PathBuf>),
    /// A directory a person chose in the directory palette, as they picked
    /// or typed it: the agent starts there or not at all, never in the home
    /// directory instead.
    Chosen(PathBuf),
}

impl ChoosingDir {
    /// The directory the start names, if it does.
    pub fn dir(&self) -> Option<&std::path::Path> {
        match self {
            Self::Asked(dir) => dir.as_deref(),
            Self::Chosen(dir) => Some(dir),
        }
    }
}

/// `request` continuing `conversation` (an `Offer::Respawn`), in the
/// conversation's directory, which ACP ties it to (the server runs it
/// there whatever `cwd` says), written in its host's `style`
/// ([`normal_dir`], OpenSpec change `directory-normalization`). A
/// continued conversation sends no starting values: it brings `kept`, the
/// values it last had in this Brindle (OpenSpec change
/// `agents-option-restore-fresh`), which the server sets back.
pub fn continuing(
    request: AgentSpawnRequest,
    conversation: &Conversation,
    style: PathStyle,
    kept: Vec<KeptOption>,
) -> AgentSpawnRequest {
    let cwd = normal_dir(&conversation.cwd, style);
    AgentSpawnRequest {
        cwd: Some(cwd.clone()),
        conversation: Some(AgentConversation { id: conversation.id.clone(), cwd, kept }),
        options: Vec::new(),
        ..request
    }
}

/// `dir` written in `style`'s normal form ([`normal_dir`]); one that isn't
/// UTF-8 is left as it is.
pub fn normal_path(dir: PathBuf, style: PathStyle) -> PathBuf {
    match dir.to_str() {
        Some(text) => PathBuf::from(normal_dir(text, style)),
        None => dir,
    }
}

/// The agent profile a continue runs: the one named `name` (the profile
/// the zone's session was started with), while it is still an agent
/// profile. `None` when it is gone or is a terminal profile now.
pub fn continuing_profile<'a>(name: &str, config: &'a Config) -> Option<&'a Profile> {
    config.profile(name).filter(|profile| profile.kind() == ProfileKind::Agent)
}

/// Where an agent of `profile` starts on `host`, in [`remote_start`]'s and
/// [`local_start`]'s order:
/// `asked` (`-d`) wins, then the profile's `cwd` (with `~` as `home` on this
/// machine; as written on a remote endpoint, whose server expands it), then,
/// on a remote, the remote's own `cwd` (`remote_cwd`), then, for `brindle
/// agent` on this machine, the directory it ran in, else `home`. On a remote
/// endpoint the launching command's directory and this machine's home mean
/// nothing, so with none of the others the agent starts in `~` there: always
/// a directory, which the core expands (OpenSpec change
/// `remotes-default-directory`, decision 5). An agent opened at the window
/// that starts without asking and pins no `cwd` (its profile says
/// `ask_cwd = false`) follows the active zone: the window passes that
/// zone's directory as `asked` (`profiles-ask-directory`, `launch::zone_start`).
/// `local` is this machine's path style (the shell's
/// `LOCAL_PATH_STYLE`): the directory is written in
/// `host.path_style(local)`'s normal form ([`normal_path`], OpenSpec
/// change `directory-normalization`), so a zone keeps, shows and compares
/// one spelling, and an older server is given it.
pub fn directory(
    profile: &Profile,
    host: &Host,
    asked: Option<PathBuf>,
    opened: &OpenedBy,
    home: Option<&Path>,
    remote_cwd: Option<&str>,
    local: PathStyle,
) -> Option<PathBuf> {
    let text = |dir: &Path| dir.to_string_lossy().into_owned();
    let requested = asked.map(Requested::path);
    let profile_dir = profile.working_directory(home).filter(|_| profile.pins_directory()).map(|dir| text(&dir));
    let inputs = Inputs { requested: requested.as_ref(), profile_cwd: profile_dir.as_deref() };
    let dir = if host.is_local() {
        let home_text = home.map(text);
        match local_start(&inputs, home_text.as_deref()) {
            Some(start) if start.source != Source::Home => Some(PathBuf::from(start.dir)),
            // Nothing named a directory: `brindle agent`'s own, else home,
            // or none when this machine has no home.
            Some(_) | None => match opened {
                OpenedBy::AgentCommand(Some(dir)) => Some(dir.clone()),
                OpenedBy::AgentCommand(None) | OpenedBy::Window => home.map(Path::to_path_buf),
            },
        }
    } else {
        // On a remote the launching command's directory and this machine's
        // home mean nothing: always a directory there.
        Some(PathBuf::from(remote_start(&inputs, remote_cwd).dir))
    };
    let style = host.path_style(local);
    dir.map(|dir| normal_path(dir, style))
}

/// The environment an agent of `profile` runs with. On this machine: as a
/// terminal's (`vars`, Brindle's own, with the profile's `env` over them,
/// names compared case-insensitively when `ignore_case`, as on Windows),
/// minus the [`TERMINAL_ONLY`] variables Brindle set or inherited. On a
/// remote endpoint: the profile's `env`, over the endpoint's own. A
/// variable the profile's `env` sets itself is kept, whatever its name.
fn environment(
    profile: &Profile,
    host: &Host,
    vars: impl IntoIterator<Item = (OsString, OsString)>,
    ignore_case: bool,
) -> BTreeMap<String, String> {
    if !host.is_local() {
        return profile.env.clone();
    }
    let terminal_only = |name: &OsString| {
        let name = name.to_string_lossy();
        TERMINAL_ONLY.iter().any(|own| if ignore_case { own.eq_ignore_ascii_case(&name) } else { **own == *name })
    };
    let inherited: Vec<(OsString, OsString)> = vars.into_iter().filter(|(name, _)| !terminal_only(name)).collect();
    let set: HashMap<String, String> = profile.env.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    crate::session_env::merged_env(inherited, set, ignore_case)
}

/// The `SPAWN_AGENT` request for an agent of `profile` on `host`, opened by
/// `opened` with `asked` as its `-d`; `vars`, `home`, `ignore_case` and
/// `local` (its path style) are this machine's, and `remote_cwd` is the
/// remote's own default directory ([`crate::start_dir::remote_default`])
/// (see [`directory`] and [`environment`]).
#[allow(clippy::too_many_arguments, reason = "the profile, host and directory asked, and this machine's facts")]
pub fn agent_spawn_request(
    profile: &Profile,
    host: &Host,
    asked: Option<PathBuf>,
    opened: &OpenedBy,
    vars: impl IntoIterator<Item = (OsString, OsString)>,
    home: Option<&Path>,
    remote_cwd: Option<&str>,
    ignore_case: bool,
    local: PathStyle,
) -> AgentSpawnRequest {
    AgentSpawnRequest {
        command: profile.command.clone().unwrap_or_default(),
        args: profile.args.clone(),
        cwd: directory(profile, host, asked, opened, home, remote_cwd, local).map(|dir| dir.to_string_lossy().into_owned()),
        env: environment(profile, host, vars, ignore_case),
        profile: profile.name.clone(),
        conversation: None,
        start: None,
        keeping: Keeping::default(),
        options: starting_options(profile, &[], &[]),
        terminals: profile.terminals(),
        alone: !profile.share_process(),
        billing: profile.billing(),
        tools: profile.brindle_tools(),
        // The zone's to set ([`AgentSpawnRequest::ruled_by`]): they are the
        // config's, and not the profile's alone.
        rules: None,
        rules_paused: false,
        cwd_required: false,
        // `[agent] prompt_suggestions` is the zone's to set
        // ([`AgentSpawnRequest::suggesting`]).
        suggestions: crate::config::Suggestions::On,
    }
}

/// The starting values `SPAWN_AGENT` sends for a new conversation of
/// `profile` with the values it remembers, `remembered` (least recently
/// chosen first; empty unless it sets `remember_options`), opened by a
/// launch with `launch`'s (`brindle agent -o`, empty otherwise), the
/// server setting the model's first: see [`layered`].
pub(crate) fn starting_options(
    profile: &Profile,
    remembered: &[RememberedValue],
    launch: &[LaunchOption],
) -> Vec<StartingOption> {
    layered(profile, remembered, launch).0
}

/// [`starting_options`]' list, and how many values its bound left out.
/// Three layers (OpenSpec changes `agents-option-flags` decision 5 and
/// `agents-option-memory` decisions 3 and 8): the profile's `options` in
/// its table's (sorted) order, then the remembered values in the order
/// chosen, then the launch's in its own order, a later layer's key
/// replacing an earlier entry's with the same key (ASCII case ignored).
/// Past [`MAX_STARTING_OPTIONS`] every launch value is kept, and the
/// profile's are dropped from the end of its table, then the least
/// recently chosen remembered ones: the remembered values, which the
/// command line doesn't show, never fail a launch.
pub(crate) fn layered(
    profile: &Profile,
    remembered: &[RememberedValue],
    launch: &[LaunchOption],
) -> (Vec<StartingOption>, usize) {
    let launched = |key: &str| launch.iter().any(|option| option.option().eq_ignore_ascii_case(key));
    let mut remembered: Vec<&RememberedValue> = remembered.iter().filter(|value| !launched(&value.key)).collect();
    let later = |key: &str| launched(key) || remembered.iter().any(|value| value.key.eq_ignore_ascii_case(key));
    let mut own: Vec<(&String, &OptionSetting)> = profile.options.iter().filter(|(key, _)| !later(key)).collect();
    let mut over = (own.len() + remembered.len() + launch.len()).saturating_sub(MAX_STARTING_OPTIONS);
    let dropped = over;
    let from_own = over.min(own.len());
    own.truncate(own.len() - from_own);
    over -= from_own;
    remembered.drain(..over.min(remembered.len()));
    let options = own
        .into_iter()
        .map(|(option, value)| StartingOption { option: option.clone(), value: value.starting_value() })
        .chain(remembered.into_iter().map(|value| StartingOption { option: value.key.clone(), value: value.value.starting_value() }))
        .chain(launch.iter().map(LaunchOption::starting))
        .collect();
    (options, dropped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, RemoteTarget};

    fn agent(extra: &str) -> Profile {
        let text = format!("[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake-acp\"\nargs = [\"--acp\"]\n{extra}");
        Config::parse(&text).unwrap().config.profiles.remove(0)
    }

    fn ssh() -> Host {
        Host::named("A8", RemoteTarget::Ssh { host: "A8".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() })
    }

    fn vars(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect()
    }

    const HOME: &str = "/home/u";

    fn request(profile: &Profile, host: &Host, asked: Option<&str>, opened: &OpenedBy) -> AgentSpawnRequest {
        request_on(profile, host, asked, opened, None)
    }

    /// [`request`] on a remote whose own `cwd` is `remote_cwd`.
    fn request_on(profile: &Profile, host: &Host, asked: Option<&str>, opened: &OpenedBy, remote_cwd: Option<&str>) -> AgentSpawnRequest {
        let own = vars(&[("PATH", "/usr/bin"), ("TERM", "xterm-256color"), ("LANG", "C.UTF-8")]);
        let home = Some(Path::new(HOME));
        agent_spawn_request(profile, host, asked.map(PathBuf::from), opened, own, home, remote_cwd, false, PathStyle::Posix)
    }

    /// `agents-shared-process` 5.2: `alone` is the profile's
    /// `share_process` turned off, in a new zone's start, a continue (a
    /// fork's continue among them, `continuing_listed`) and a restart.
    #[test]
    fn a_spawn_request_runs_alone_when_its_profile_doesnt_share() {
        let shared = request(&agent(""), &Host::Local, None, &OpenedBy::Window);
        assert!(!shared.alone, "sharing is the default");
        assert!(!shared.clone().restart().alone);
        let own = request(&agent("share_process = false\n"), &Host::Local, None, &OpenedBy::Window);
        assert!(own.alone);
        assert!(continuing(own.clone(), &conversation(), PathStyle::Posix, Vec::new()).alone);
        assert!(own.clone().continuing_listed("fork-1", "/home/u/src", Vec::new()).alone, "a fork's continue");
        assert!(own.restart().alone);
        let fork = shared.continuing_listed("fork-1", "/home/u/src", Vec::new());
        assert!(!fork.alone, "a sharing profile's fork joins its source's process");
    }

    /// `agents-mcp-server` 5.1: `tools` is the profile's `brindle_tools`, on
    /// by default, in a new zone's start, a continue and a restart.
    #[test]
    fn a_spawn_request_carries_its_profiles_brindle_tools() {
        let on = request(&agent(""), &Host::Local, None, &OpenedBy::Window);
        assert!(on.tools, "on by default");
        assert!(on.clone().restart().tools);
        assert!(continuing(on.clone(), &conversation(), PathStyle::Posix, Vec::new()).tools);
        let off = request(&agent("brindle_tools = false\n"), &Host::Local, None, &OpenedBy::Window);
        assert!(!off.tools);
        assert!(!continuing(off.clone(), &conversation(), PathStyle::Posix, Vec::new()).tools);
        assert!(!off.clone().continuing_listed("fork-1", "/home/u/src", Vec::new()).tools);
        assert!(!off.restart().tools);
    }

    /// `agents-billing-plan` 4.1: the profile's `billing` goes with a new
    /// zone's start, a continue (a fork's included) and a restart.
    #[test]
    fn a_spawn_request_carries_its_profiles_billing() {
        use crate::config::ProfileBilling::{Api, Auto, Subscription};
        let start = |extra: &str| request(&agent(extra), &Host::Local, None, &OpenedBy::Window);
        assert_eq!(start("").billing, Auto, "the agent's own report decides by default");
        let api = start("billing = \"api\"\n");
        assert_eq!(api.billing, Api);
        assert_eq!(continuing(api.clone(), &conversation(), PathStyle::Posix, Vec::new()).billing, Api);
        assert_eq!(api.clone().continuing_listed("fork-1", "/home/u/src", Vec::new()).billing, Api, "a fork's continue");
        assert_eq!(api.restart().billing, Api);
        assert_eq!(start("billing = \"subscription\"\n").restart().billing, Subscription);
        assert_eq!(start("billing = \"free\"\n").billing, Auto, "a bad value reads as auto, with a finding");
    }

    #[test]
    fn a_new_spawn_request_leaves_keeping_default() {
        let request = request(&agent(""), &Host::Local, None, &OpenedBy::Window);
        assert_eq!(request.keeping, Keeping::default(), "kept only when asked");
    }

    #[test]
    fn the_request_runs_the_profiles_command_and_arguments() {
        let request = request(&agent(""), &Host::Local, None, &OpenedBy::Window);
        assert_eq!((request.command.as_str(), request.args.as_slice()), ("fake-acp", &["--acp".to_string()][..]));
        assert_eq!(request.profile, "Fake");
    }

    #[test]
    fn each_terminal_variable_is_removed() {
        for name in TERMINAL_ONLY {
            let own = vars(&[(name, "x"), ("PATH", "/usr/bin")]);
            let request = agent_spawn_request(&agent(""), &Host::Local, None, &OpenedBy::Window, own, None, None, false, PathStyle::Posix);
            assert_eq!(request.env.get(name), None, "{name}");
            assert_eq!(request.env.get("PATH").map(String::as_str), Some("/usr/bin"), "{name}");
        }
    }

    /// Brindle's environment under the profile's, as a terminal's, minus
    /// the terminal's variables; the startup tokens go, as for terminals.
    #[test]
    fn the_environment_is_brindles_under_the_profiles() {
        let own = vars(&[
            ("PATH", "/usr/bin"),
            ("TERM", "xterm-256color"),
            ("COLORTERM", "truecolor"),
            ("MODEL", "big"),
            ("XDG_ACTIVATION_TOKEN", "tok"),
        ]);
        let profile = agent("env = { MODEL = \"small\", EXTRA = \"1\" }\n");
        let request = agent_spawn_request(&profile, &Host::Local, None, &OpenedBy::Window, own, None, None, false, PathStyle::Posix);
        let env: Vec<(&str, &str)> = request.env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(env, [("EXTRA", "1"), ("MODEL", "small"), ("PATH", "/usr/bin")]);
    }

    /// A variable the profile sets itself is the user's choice, kept even
    /// when it is one of a terminal's.
    #[test]
    fn a_terminal_variable_the_profile_sets_is_kept() {
        let own = vars(&[("TERM", "xterm-256color")]);
        let profile = agent("env = { TERM = \"dumb\" }\n");
        let request = agent_spawn_request(&profile, &Host::Local, None, &OpenedBy::Window, own, None, None, false, PathStyle::Posix);
        assert_eq!(request.env.get("TERM").map(String::as_str), Some("dumb"));
    }

    /// On Windows names are one variable whatever their case: an inherited
    /// `Term` goes, and a profile's `path` replaces Brindle's `Path` under
    /// the profile's spelling.
    #[test]
    fn the_windows_merge_ignores_case() {
        let own = vars(&[("Path", r"C:\Windows"), ("Term", "x"), ("colorterm", "y"), ("TEMP", r"C:\t")]);
        let profile = agent("env = { path = 'C:\\tools' }\n");
        let request = agent_spawn_request(&profile, &Host::Local, None, &OpenedBy::Window, own.clone(), None, None, true, PathStyle::Posix);
        let env: Vec<(&str, &str)> = request.env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(env, [("TEMP", r"C:\t"), ("path", r"C:\tools")]);
        let request = agent_spawn_request(&profile, &Host::Local, None, &OpenedBy::Window, own, None, None, false, PathStyle::Posix);
        assert!(request.env.contains_key("Term"), "case counts elsewhere: {:?}", request.env);
    }

    #[test]
    fn a_remote_agent_gets_the_profiles_environment_only() {
        let profile = agent("env = { MODEL = \"small\" }\nremote = { type = \"ssh\", host = \"A8\" }\n");
        let request = request(&profile, &ssh(), None, &OpenedBy::Window);
        assert_eq!(request.env, BTreeMap::from([("MODEL".to_string(), "small".to_string())]));
    }

    /// `-d`, then the profile's `cwd`, then for `brindle agent` the
    /// directory it ran in, else home.
    #[test]
    fn the_directory_is_asked_then_the_profiles_then_the_commands_then_home() {
        let here = OpenedBy::AgentCommand(Some(PathBuf::from("/home/u/src/brindle")));
        let with_cwd = agent("cwd = \"/srv\"\n");
        let plain = agent("");
        let dir = |profile: &Profile, asked: Option<&str>, opened: &OpenedBy| request(profile, &Host::Local, asked, opened).cwd;
        assert_eq!(dir(&with_cwd, Some("/tmp"), &here).as_deref(), Some("/tmp"), "-d wins");
        assert_eq!(dir(&with_cwd, None, &here).as_deref(), Some("/srv"), "then the profile's cwd");
        assert_eq!(dir(&plain, None, &here).as_deref(), Some("/home/u/src/brindle"), "then where brindle agent ran");
        assert_eq!(dir(&plain, None, &OpenedBy::Window).as_deref(), Some(HOME), "else home");
        assert_eq!(dir(&plain, None, &OpenedBy::AgentCommand(None)).as_deref(), Some(HOME));
        assert_eq!(dir(&with_cwd, None, &OpenedBy::Window).as_deref(), Some("/srv"));
        assert_eq!(dir(&agent("cwd = \"\"\n"), None, &OpenedBy::Window).as_deref(), Some(HOME), "an empty cwd is none");
        let nowhere = agent_spawn_request(&plain, &Host::Local, None, &OpenedBy::Window, Vec::new(), None, None, false, PathStyle::Posix);
        assert_eq!(nowhere.cwd, None, "no home: the server's own");
    }

    #[test]
    fn a_tilde_in_the_profiles_cwd_is_home_here_and_left_to_a_remote_server() {
        let local = agent("cwd = \"~/src\"\n");
        // Joined onto this machine's home, so with its separator (`\` on Windows).
        let joined = Path::new(HOME).join("src").to_string_lossy().into_owned();
        assert_eq!(request(&local, &Host::Local, None, &OpenedBy::Window).cwd, Some(joined));
        let tilde = agent("cwd = \"~\"\n");
        assert_eq!(request(&tilde, &Host::Local, None, &OpenedBy::Window).cwd.as_deref(), Some(HOME));
        let remote = agent("cwd = \"~/src\"\nremote = { type = \"ssh\", host = \"A8\" }\n");
        assert_eq!(request(&remote, &ssh(), None, &OpenedBy::Window).cwd.as_deref(), Some("~/src"));
    }

    /// The launching command's directory and this machine's home mean
    /// nothing on another machine: the server there starts in its home.
    /// `remotes-default-directory` 2.3: a remote agent with no directory is
    /// sent the remote's `cwd`, else `~` (which the core expands); the
    /// launching command's directory and this machine's home mean nothing
    /// there, and the profile's own `cwd` and `-d` win.
    #[test]
    fn a_remote_agent_without_a_directory_starts_in_the_remotes_default_or_home() {
        let remote = agent("remote = { type = \"ssh\", host = \"A8\" }\n");
        let here = OpenedBy::AgentCommand(Some(PathBuf::from("/home/u/src")));
        for opened in [&here, &OpenedBy::Window, &OpenedBy::AgentCommand(None)] {
            assert_eq!(request(&remote, &ssh(), None, opened).cwd.as_deref(), Some("~"), "{opened:?}");
            let defaulted = request_on(&remote, &ssh(), None, opened, Some("/srv/app"));
            assert_eq!(defaulted.cwd.as_deref(), Some("/srv/app"), "{opened:?}");
            let asked = request_on(&remote, &ssh(), Some("/srv"), opened, Some("/srv/app"));
            assert_eq!(asked.cwd.as_deref(), Some("/srv"), "-d wins");
        }
        let pinned = agent("cwd = \"/var/log\"\nremote = { type = \"ssh\", host = \"A8\" }\n");
        assert_eq!(request_on(&pinned, &ssh(), None, &OpenedBy::Window, Some("/srv/app")).cwd.as_deref(), Some("/var/log"));
        // This machine ignores a remote's default: its own order is as it was.
        let local = request_on(&agent(""), &Host::Local, None, &here, Some("/srv/app"));
        assert_eq!(local.cwd.as_deref(), Some("/home/u/src"), "a local agent still prefers the launch's directory over home");
    }

    /// OpenSpec change `directory-normalization`, decision 4: a zone's
    /// directory is its host's one spelling, this machine's style passed
    /// explicitly so Windows' runs here.
    #[test]
    fn the_directory_is_written_in_its_hosts_normal_form() {
        let plain = agent("");
        let windows = |asked: &str| {
            directory(&plain, &Host::Local, Some(asked.into()), &OpenedBy::Window, None, None, PathStyle::Windows)
        };
        assert_eq!(windows("c:/tmp/air7/proj/"), Some(PathBuf::from(r"C:\tmp\air7\proj")));
        assert_eq!(windows(r"C:\src\api\..\web\."), Some(PathBuf::from(r"C:\src\web")));
        // A remote endpoint is POSIX, whatever this machine is.
        let remote = agent("cwd = \"/srv/app/./api/\"\nremote = { type = \"ssh\", host = \"A8\" }\n");
        let on_remote = |profile: &Profile| directory(profile, &ssh(), None, &OpenedBy::Window, None, None, PathStyle::Windows);
        assert_eq!(on_remote(&remote), Some(PathBuf::from("/srv/app/api")));
        let tilde = agent("cwd = \"~/src\"\nremote = { type = \"ssh\", host = \"A8\" }\n");
        assert_eq!(on_remote(&tilde), Some(PathBuf::from("~/src")), "the endpoint expands ~");
        let posix = directory(&plain, &Host::Local, Some("/home/u//src/./".into()), &OpenedBy::Window, None, None, PathStyle::Posix);
        assert_eq!(posix, Some(PathBuf::from("/home/u/src")));
        let link = directory(&plain, &Host::Local, Some("/home/u/link/..".into()), &OpenedBy::Window, None, None, PathStyle::Posix);
        assert_eq!(link, Some(PathBuf::from("/home/u/link/..")), "a link's parent is the file system's");
    }

    #[test]
    fn a_continued_conversations_directory_is_written_in_its_hosts_normal_form() {
        let start = request(&agent(""), &Host::Local, None, &OpenedBy::Window);
        let written = Conversation { cwd: "C:/x".into(), ..conversation() };
        let continuing = continuing(start, &written, PathStyle::Windows, Vec::new());
        assert_eq!(continuing.cwd.as_deref(), Some(r"C:\x"));
        assert_eq!(continuing.conversation.map(|conversation| conversation.cwd).as_deref(), Some(r"C:\x"));
    }

    #[cfg(unix)]
    #[test]
    fn a_directory_that_isnt_utf8_is_left_as_it_is() {
        use std::os::unix::ffi::OsStrExt;
        let dir = PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff//x/"));
        assert_eq!(normal_path(dir.clone(), PathStyle::Posix), dir);
    }

    fn conversation() -> Conversation {
        Conversation {
            id: "sess-1".into(),
            cwd: "/home/u/src".into(),
            continuation: crate::agent::transcript::Continuation::Resume,
            title: None,
            usage: None,
            retitle: false,
            fork: false,
            details: Default::default(),
        }
    }

    /// A restart is a new zone's start without its directory: the same
    /// command, arguments and environment, terminal variables dropped and
    /// the profile's over Brindle's, here and on a remote endpoint.
    #[test]
    fn a_restart_takes_a_new_zones_command_arguments_and_environment() {
        let own = vars(&[("PATH", "/usr/bin"), ("TERM", "xterm-256color"), ("MODEL", "big")]);
        let profile = agent("env = { MODEL = \"small\" }\ncwd = \"/srv\"\n");
        for host in [Host::Local, ssh()] {
            let start = agent_spawn_request(&profile, &host, None, &OpenedBy::Window, own.clone(), None, None, false, PathStyle::Posix);
            let restart = start.clone().restart();
            assert_eq!(
                restart,
                AgentRestartRequest {
                    command: start.command,
                    args: start.args,
                    env: start.env.clone(),
                    terminals: true,
                    suggestions: crate::config::Suggestions::On,
                    alone: false,
                    billing: crate::config::ProfileBilling::Auto,
                    tools: true,
                }
            );
            assert_eq!(restart.env.get("TERM"), None, "{host:?}");
            assert_eq!(restart.env.get("MODEL").map(String::as_str), Some("small"), "{host:?}");
        }
        // `agents-client-terminals` decision 1: the profile's `terminals`,
        // the same for the restart.
        let off = agent("terminals = false\n");
        let start = agent_spawn_request(&off, &Host::Local, None, &OpenedBy::Window, own.clone(), None, None, false, PathStyle::Posix);
        assert!(!start.terminals);
        assert!(!start.restart().terminals);
    }

    /// A continue in a new session names the conversation and runs in its
    /// directory, whatever the profile's says.
    #[test]
    fn a_continuing_start_names_the_conversation_and_runs_in_its_directory() {
        let profile = agent("cwd = \"/srv\"\n");
        let start = request(&profile, &Host::Local, None, &OpenedBy::Window);
        assert_eq!(start.conversation, None, "a new zone's start continues nothing");
        // It brings the values the conversation last had here
        // (`agents-option-restore-fresh`).
        let kept = vec![KeptOption {
            id: "model".into(),
            name: "Model".into(),
            value: brindle_remote_protocol::client::OptionValue::Choice { value: "sonnet".into() },
            shown: "Sonnet".into(),
        }];
        let continuing = continuing(start.clone(), &conversation(), PathStyle::Posix, kept.clone());
        assert_eq!(continuing.cwd.as_deref(), Some("/home/u/src"));
        assert_eq!(continuing.conversation, Some(AgentConversation { id: "sess-1".into(), cwd: "/home/u/src".into(), kept }));
        assert_eq!((continuing.command, continuing.args, continuing.env), (start.command, start.args, start.env));
    }

    /// A choosing start keeps the directory and asks to choose; a listed
    /// conversation continued in a new session names it and runs in its
    /// directory, choosing nothing (`agents-session-list` decisions 1, 5).
    #[test]
    fn a_choosing_start_and_a_listed_conversations_continue() {
        let profile = agent("cwd = \"/srv\"\n");
        let start = request(&profile, &Host::Local, None, &OpenedBy::Window);
        assert_eq!(start.start, None, "a new zone's start starts a conversation");
        let choosing = start.clone().choosing();
        assert_eq!(choosing.start, Some(brindle_remote_protocol::client::SpawnStart::Choose));
        assert_eq!((choosing.cwd.as_deref(), choosing.conversation.as_ref()), (Some("/srv"), None));
        let listed = choosing.continuing_listed("s7", "/home/u/api", Vec::new());
        assert_eq!(listed.start, None, "a continue never also chooses");
        assert_eq!(listed.cwd.as_deref(), Some("/home/u/api"));
        assert_eq!(listed.conversation, Some(AgentConversation { id: "s7".into(), cwd: "/home/u/api".into(), kept: Vec::new() }));
    }

    /// agents-option-defaults 4.2: a new start carries the profile's
    /// starting values in its table's order, a choosing one keeps them, and
    /// a continue sends none.
    #[test]
    fn a_new_start_carries_the_starting_values_and_a_continue_none() {
        use brindle_remote_protocol::client::StartingValue;
        let profile = agent("options = { mode = \"plan\", fast = true, model = \"Sonnet\" }\n");
        let start = request(&profile, &Host::Local, None, &OpenedBy::Window);
        let value = |option: &str, value: StartingValue| StartingOption { option: option.into(), value };
        let text = |text: &str| StartingValue::Text { text: text.into() };
        let expected = vec![
            value("fast", StartingValue::Flag { on: true }),
            value("mode", text("plan")),
            value("model", text("Sonnet")),
        ];
        assert_eq!(start.options, expected);
        assert_eq!(start.clone().choosing().options, expected);
        assert!(continuing(start.clone(), &conversation(), PathStyle::Posix, Vec::new()).options.is_empty());
        assert!(start.clone().choosing().continuing_listed("s7", "/home/u/api", Vec::new()).options.is_empty());
        assert!(request(&agent(""), &Host::Local, None, &OpenedBy::Window).options.is_empty());
    }

    /// `agents-option-flags` 2.4: a launch's values over the profile's, by
    /// key with ASCII case ignored, set after the profile's others.
    #[test]
    fn a_launchs_values_replace_the_profiles_by_key_and_come_last() {
        use brindle_remote_protocol::client::StartingValue;
        let profile = agent("options = { mode = \"plan\", model = \"sonnet\", fast = true }\n");
        let launch = |args: &[&str]| -> Vec<LaunchOption> {
            args.iter().map(|text| crate::parse_launch_option(text).expect("a value")).collect()
        };
        let sent = |launch: &[LaunchOption]| -> Vec<(String, StartingValue)> {
            starting_options(&profile, &[], launch).into_iter().map(|option| (option.option, option.value)).collect()
        };
        let text = |key: &str, text: &str| (key.to_string(), StartingValue::Text { text: text.into() });
        let flag = |key: &str, on: bool| (key.to_string(), StartingValue::Flag { on });
        assert_eq!(sent(&[]), [flag("fast", true), text("mode", "plan"), text("model", "sonnet")], "the profile's alone");
        assert_eq!(
            sent(&launch(&["model=opus"])),
            [flag("fast", true), text("mode", "plan"), text("model", "opus")],
            "the launch's replaces the profile's"
        );
        assert_eq!(
            sent(&launch(&["Model=haiku"])),
            [flag("fast", true), text("mode", "plan"), text("Model", "haiku")],
            "ASCII case ignored, the launch's spelling kept"
        );
        assert_eq!(
            sent(&launch(&["effort=high", "fast=false"])),
            [text("mode", "plan"), text("model", "sonnet"), text("effort", "high"), flag("fast", false)],
            "other keys both sent, the profile's first, the launch's in its order"
        );
        let plain = agent("");
        assert_eq!(starting_options(&plain, &[], &launch(&["mode=plan"])).len(), 1);
        assert!(starting_options(&plain, &[], &[]).is_empty());
    }

    fn remembered(key: &str, text: &str) -> RememberedValue {
        RememberedValue { key: key.into(), value: OptionSetting::Text(text.into()) }
    }

    /// `agents-option-memory` 2.4: the remembered values over the
    /// profile's by key with ASCII case ignored, the launch's over both,
    /// each later layer's set after the earlier's.
    #[test]
    fn the_remembered_values_go_between_the_profiles_and_the_launchs() {
        use brindle_remote_protocol::client::StartingValue;
        let profile = agent("options = { mode = \"plan\", model = \"sonnet\", fast = true }\n");
        let launch: Vec<LaunchOption> = ["model=haiku"].iter().map(|text| crate::parse_launch_option(text).unwrap()).collect();
        let sent = |remembered: &[RememberedValue], launch: &[LaunchOption]| -> Vec<(String, StartingValue)> {
            starting_options(&profile, remembered, launch).into_iter().map(|option| (option.option, option.value)).collect()
        };
        let text = |key: &str, text: &str| (key.to_string(), StartingValue::Text { text: text.into() });
        let flag = |key: &str, on: bool| (key.to_string(), StartingValue::Flag { on });
        let memory = [remembered("Model", "opus"), remembered("effort", "high")];
        assert_eq!(
            sent(&memory, &[]),
            [flag("fast", true), text("mode", "plan"), text("Model", "opus"), text("effort", "high")],
            "the remembered model over the profile's, set after the profile's others"
        );
        assert_eq!(
            sent(&memory, &launch),
            [flag("fast", true), text("mode", "plan"), text("effort", "high"), text("model", "haiku")],
            "the launch's over both"
        );
        assert_eq!(sent(&[], &[]), [flag("fast", true), text("mode", "plan"), text("model", "sonnet")]);
    }

    /// Past 32 values every launch value is kept, then the profile's that
    /// no later layer names are dropped from the end of its table, then the
    /// least recently chosen remembered ones.
    #[test]
    fn past_32_the_profiles_values_go_first_then_the_oldest_remembered() {
        let own: Vec<String> = (10..30).map(|n| format!("p{n} = \"v\"")).collect();
        let profile = agent(&format!("options = {{ {} }}\n", own.join(", ")));
        let memory: Vec<RememberedValue> = (10..30).map(|n| remembered(&format!("r{n}"), "v")).collect();
        let (options, dropped) = layered(&profile, &memory, &[]);
        assert_eq!((options.len(), dropped), (32, 8));
        let keys: Vec<&str> = options.iter().map(|option| option.option.as_str()).collect();
        assert_eq!(keys.first(), Some(&"p10"));
        assert!(keys.contains(&"p21") && !keys.contains(&"p22"), "the profile's last eight went: {keys:?}");
        assert_eq!(keys.iter().filter(|key| key.starts_with('r')).count(), 20, "every remembered kept");

        let launch: Vec<LaunchOption> = (10..30).map(|n| crate::parse_launch_option(&format!("l{n}=v")).unwrap()).collect();
        let (options, dropped) = layered(&profile, &memory, &launch);
        assert_eq!((options.len(), dropped), (32, 28));
        let keys: Vec<&str> = options.iter().map(|option| option.option.as_str()).collect();
        assert!(keys.iter().all(|key| !key.starts_with('p')), "every profile value went: {keys:?}");
        assert_eq!(keys[..12], ["r18", "r19", "r20", "r21", "r22", "r23", "r24", "r25", "r26", "r27", "r28", "r29"]);
        assert_eq!(keys.iter().filter(|key| key.starts_with('l')).count(), 20, "every launch value kept");
    }

    /// The profile a continue runs is found by the session's profile name,
    /// ignoring case as lookups do, and only while it is an agent profile.
    #[test]
    fn a_continue_runs_the_sessions_agent_profile_only() {
        let config = Config::parse(
            "[[profiles]]\nname = \"Shell\"\n\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake-acp\"\n",
        )
        .unwrap()
        .config;
        assert_eq!(continuing_profile("Fake", &config).map(|p| p.name.as_str()), Some("Fake"));
        assert_eq!(continuing_profile("fake", &config).map(|p| p.name.as_str()), Some("Fake"));
        assert!(continuing_profile("Gone", &config).is_none(), "deleted");
        assert!(continuing_profile("Shell", &config).is_none(), "a terminal profile now");
    }
}
