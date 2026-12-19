//! Which terminal server a session runs in: this machine's, or a remote
//! endpoint's (an SSH host or a container), reached through a relay. Tabs
//! and zones keep the one they opened on, so it is built on every platform.

use std::hash::{Hash, Hasher};

use crate::config::{Config, Profile, ProfileRemote, RemoteName, RemoteProblem, RemoteTarget};
use brindle_term_core::shell_integration::PathStyle;

/// An endpoint the process keeps one connection to (`server::client::shared`).
///
/// A remote endpoint is its remote's name: two names for one SSH host are two
/// endpoints, and one name whose keys changed (its host, user or port) is the
/// same endpoint. What the state files record, the connections, the client
/// tokens, the sessions palette's groups and the Usage section's cards are
/// keyed by it.
#[derive(Clone, Debug)]
pub enum Host {
    Local,
    Remote {
        name: RemoteName,
        /// How to reach it, as the remote's keys said when this `Host` was
        /// resolved. It is not part of the identity.
        target: RemoteTarget,
    },
}

/// What tells one endpoint from another.
#[derive(PartialEq, Eq, Hash)]
enum Identity<'a> {
    Local,
    Remote(&'a RemoteName),
}

impl Host {
    /// The endpoint a profile's sessions run on, resolved against the
    /// config's remotes; the problem when its remote is no remote.
    pub fn of(config: &Config, profile: &Profile) -> Result<Self, RemoteProblem> {
        match config.profile_remote(profile) {
            ProfileRemote::Local => Ok(Self::Local),
            ProfileRemote::Remote(name, remote) => Ok(Self::Remote { name: name.clone(), target: remote.target.clone() }),
            ProfileRemote::Unusable(problem) => Err(problem),
        }
    }

    /// The endpoint a state file recorded as the remote called `name`, with
    /// that remote's current keys; `Unknown` when no remote has the name.
    pub fn recorded(config: &Config, name: &RemoteName) -> Result<Self, RemoteProblem> {
        match config.remotes.get_key_value(name) {
            Some((name, remote)) => Ok(Self::Remote { name: name.clone(), target: remote.target.clone() }),
            None => Err(RemoteProblem::Unknown(name.to_string())),
        }
    }

    /// The remote endpoint `name`, reached through `target`: a test's
    /// stand-in for resolving a config's remote.
    #[cfg(test)]
    pub fn named(name: &str, target: RemoteTarget) -> Self {
        Self::Remote { name: RemoteName::new(name).expect("a test's remote name"), target }
    }

    /// The remote target, for a remote endpoint.
    pub fn target(&self) -> Option<&RemoteTarget> {
        match self {
            Self::Local => None,
            Self::Remote { target, .. } => Some(target),
        }
    }

    /// The remote's name, for a remote endpoint: what a state file records.
    pub fn remote_name(&self) -> Option<&RemoteName> {
        match self {
            Self::Local => None,
            Self::Remote { name, .. } => Some(name),
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self, Self::Local)
    }

    /// The path style of the directory reports a session here sends: `local`,
    /// this machine's, for a local session, and POSIX on a remote endpoint,
    /// which is Linux (the relay runs nowhere else).
    pub fn path_style(&self, local: PathStyle) -> PathStyle {
        match self {
            Self::Local => local,
            Self::Remote { .. } => PathStyle::Posix,
        }
    }

    fn identity(&self) -> Identity<'_> {
        match self {
            Self::Local => Identity::Local,
            Self::Remote { name, target: _ } => Identity::Remote(name),
        }
    }

    /// The endpoint as the config names it: its remote's name (`A8`), and
    /// "this machine" locally. A terminal's refusal of a directory chosen
    /// for it says where by this ([`named_place`]; OpenSpec change
    /// `profiles-ask-directory`, decision 4). Every remote endpoint has a
    /// name (`remotes-named`: a `[remotes.<name>]` key is never empty, and an
    /// inline remote table is refused), so none falls back to its target.
    pub fn label(&self) -> String {
        match self {
            Self::Local => "this machine".to_string(),
            Self::Remote { name, .. } => name.to_string(),
        }
    }

    /// The endpoint as messages name it: `dev@A8:2222`, `A8`, `devbox`.
    pub fn name(&self) -> String {
        match self {
            Self::Local => "this machine".to_string(),
            Self::Remote { target: RemoteTarget::Ssh { host, user, port, .. }, .. } => {
                let user = user.as_ref().map(|user| format!("{user}@")).unwrap_or_default();
                let port = port.map(|port| format!(":{port}")).unwrap_or_default();
                format!("{user}{host}{port}")
            }
            Self::Remote { target: RemoteTarget::Container { container, user, .. }, .. } => match user {
                Some(user) => format!("{user}@{container}"),
                None => container.clone(),
            },
        }
    }
}

/// The core's refusal of a directory a person chose says it isn't one
/// "here" (`SPAWN`'s and `SPAWN_AGENT`'s `cwd_required`); a tab or an agent
/// zone says where, `place` being the endpoint as it names it (OpenSpec
/// changes `agents-directory-picker`, decision 8, and
/// `profiles-ask-directory`, decision 4). Any other cause is as it came.
pub fn named_place(cause: &str, place: &str) -> String {
    match cause.strip_suffix(" isn't a directory here") {
        Some(dir) => format!("{dir} isn't a directory on {place}"),
        None => cause.to_string(),
    }
}

impl PartialEq for Host {
    fn eq(&self, other: &Self) -> bool {
        self.identity() == other.identity()
    }
}

impl Eq for Host {}

impl Hash for Host {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.identity().hash(state);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn ssh(user: Option<&str>, port: Option<u16>) -> RemoteTarget {
        RemoteTarget::Ssh {
            host: "A8".into(),
            user: user.map(Into::into),
            port,
            identity_file: Some("~/.ssh/a8".into()),
            ssh_args: vec!["-o".into(), "BatchMode=yes".into()],
        }
    }

    fn container() -> RemoteTarget {
        RemoteTarget::Container { engine: "docker".into(), container: "devbox".into(), user: None }
    }

    fn config(text: &str) -> Config {
        Config::parse(text).expect("the test config").config
    }

    const REMOTES: &str = "[remotes.A8]\ntype = \"ssh\"\nhost = \"A8\"\nuser = \"dev\"\n\
        [remotes.lab]\ntype = \"ssh\"\nhost = \"A8\"\nuser = \"dev\"\n\
        [remotes.box]\ntype = \"container\"\ncontainer = \"devbox\"\n\
        [[profiles]]\nname = \"A8\"\nremote = \"A8\"\n\
        [[profiles]]\nname = \"htop on A8\"\nremote = \"A8\"\ncommand = \"htop\"\n\
        [[profiles]]\nname = \"Lab\"\nremote = \"lab\"\n\
        [[profiles]]\nname = \"Box\"\nremote = \"box\"\n\
        [[profiles]]\nname = \"Gone\"\nremote = \"gone\"\n\
        [[profiles]]\nname = \"Inline\"\nremote = { type = \"ssh\", host = \"A8\" }\n\
        [[profiles]]\nname = \"Shell\"\n";

    #[test]
    fn profiles_naming_one_remote_share_a_host() {
        let config = config(REMOTES);
        let [a8, htop, lab, boxed, gone, inline, shell] = [0, 1, 2, 3, 4, 5, 6].map(|ix| Host::of(&config, &config.profiles[ix]));
        assert_eq!(a8, htop);
        let hosts: HashSet<Host> = [a8.clone().unwrap(), htop.unwrap()].into();
        assert_eq!(hosts.len(), 1);
        assert_eq!(shell, Ok(Host::Local));
        assert_ne!(a8, shell);
        assert_ne!(boxed, a8);
        // Two names for one target are two endpoints.
        assert_eq!(lab.as_ref().unwrap().target(), a8.as_ref().unwrap().target());
        assert_ne!(lab, a8);
        assert_eq!(a8.as_ref().unwrap().remote_name().map(RemoteName::as_str), Some("A8"));
        // A profile with no usable remote has no endpoint.
        assert_eq!(gone, Err(RemoteProblem::Unknown("gone".into())));
        assert_eq!(inline, Err(RemoteProblem::InlineTable));
    }

    /// The identity is the name: the keys it is reached with are not in it,
    /// so a remote edited under its name is the same endpoint.
    #[test]
    fn one_name_with_changed_keys_is_one_host() {
        let name = RemoteName::new("lab").unwrap();
        let base = Host::Remote { name: name.clone(), target: ssh(Some("dev"), Some(22)) };
        let moved = [
            ssh(Some("root"), Some(22)),
            ssh(None, Some(22)),
            ssh(Some("dev"), Some(2222)),
            RemoteTarget::Ssh { host: "B9".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
            container(),
        ];
        let hasher = |host: &Host| {
            use std::hash::BuildHasher as _;
            std::hash::BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default().hash_one(host)
        };
        for target in moved {
            let host = Host::Remote { name: name.clone(), target: target.clone() };
            assert_eq!(base, host, "{target:?}");
            assert_eq!(hasher(&base), hasher(&host), "{target:?}");
            assert_ne!(host.target(), base.target());
        }
        // Another name with the same keys is another host.
        let other = Host::named("other", ssh(Some("dev"), Some(22)));
        assert_ne!(base, other);
        assert_ne!(base, Host::Local);
    }

    /// `remotes-default-directory` 1.2: a remote's `cwd` isn't part of the
    /// endpoint, so changing it keeps the host, its hash and its target.
    #[test]
    fn a_remotes_cwd_is_not_part_of_its_host() {
        let with = |cwd: &str| {
            config(&format!("[remotes.A8]\ntype = \"ssh\"\nhost = \"A8\"\n{cwd}\n[[profiles]]\nname = \"A8\"\nremote = \"A8\"\n"))
        };
        let (before, after) = (with(""), with("cwd = \"/srv/app\""));
        let [before, after] = [&before, &after].map(|config| Host::of(config, &config.profiles[0]).unwrap());
        let hasher = |host: &Host| {
            use std::hash::BuildHasher as _;
            std::hash::BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default().hash_one(host)
        };
        assert_eq!(before, after);
        assert_eq!(hasher(&before), hasher(&after));
        assert_eq!(before.target(), after.target());
    }

    #[test]
    fn a_recorded_name_is_resolved_with_the_remotes_current_keys() {
        let config = config(REMOTES);
        let lab = RemoteName::new("lab").unwrap();
        let host = Host::recorded(&config, &lab).unwrap();
        assert_eq!(host.name(), "dev@A8");
        assert_eq!(host, Host::of(&config, &config.profiles[2]).unwrap());
        assert_eq!(
            Host::recorded(&config, &RemoteName::new("lab2").unwrap()),
            Err(RemoteProblem::Unknown("lab2".into())),
            "a name no remote has"
        );
    }

    #[test]
    fn a_local_host_takes_this_machines_path_style() {
        for style in [PathStyle::Posix, PathStyle::Windows] {
            assert_eq!(Host::Local.path_style(style), style);
        }
    }

    #[test]
    fn a_remote_host_reports_posix_paths() {
        for host in [Host::named("A8", ssh(Some("dev"), Some(22))), Host::named("box", container())] {
            for local in [PathStyle::Posix, PathStyle::Windows] {
                assert_eq!(host.path_style(local), PathStyle::Posix, "{host:?} from {local:?}");
            }
        }
    }

    #[test]
    fn hosts_are_named_for_messages() {
        assert_eq!(Host::named("a", ssh(Some("dev"), Some(2222))).name(), "dev@A8:2222");
        assert_eq!(Host::named("a", ssh(None, None)).name(), "A8");
        assert_eq!(Host::named("b", container()).name(), "devbox");
        assert_eq!(Host::Local.name(), "this machine");
    }

    /// `profiles-ask-directory`: the label is the remote's own name, never
    /// its SSH target or container, and "this machine" locally.
    #[test]
    fn hosts_are_labelled_by_their_remotes_name() {
        assert_eq!(Host::named("a8", ssh(Some("dev"), Some(2222))).label(), "a8");
        assert_eq!(Host::named("build", container()).label(), "build");
        assert_eq!(Host::Local.label(), "this machine");
    }

    /// The core's "here" in a refused directory becomes the place; any
    /// other cause is as it came.
    #[test]
    fn a_refused_directory_names_its_place() {
        assert_eq!(named_place("/srv/gone isn't a directory here", "A8"), "/srv/gone isn't a directory on A8");
        assert_eq!(named_place("/srv/gone isn't a directory here", "this machine"), "/srv/gone isn't a directory on this machine");
        assert_eq!(named_place("the holder ended", "A8"), "the holder ended");
    }
}
