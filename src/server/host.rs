//! Which terminal server a session runs in: this machine's, or a remote
//! endpoint's (an SSH host or a container), reached through a relay. Tabs
//! and zones keep the one they opened on, so it is built on every platform.

use std::hash::{Hash, Hasher};

use crate::config::{Profile, RemoteTarget};
use brindle_term_core::shell_integration::PathStyle;

/// An endpoint the process keeps one connection to (`server::client::shared`).
///
/// Remote endpoints are equal when their targets name the same endpoint:
/// an SSH target's host, user, port, identity file and SSH arguments, or a
/// container target's engine, container and user. Anything else a target
/// may carry (such as whether it connects at launch) isn't part of that.
#[derive(Clone, Debug)]
pub enum Host {
    Local,
    Remote(RemoteTarget),
}

/// What tells one endpoint from another.
#[derive(PartialEq, Eq, Hash)]
enum Identity<'a> {
    Local,
    Ssh {
        host: &'a str,
        user: Option<&'a str>,
        port: Option<u16>,
        identity_file: Option<&'a str>,
        ssh_args: &'a [String],
    },
    Container {
        engine: &'a str,
        container: &'a str,
        user: Option<&'a str>,
    },
}

impl Host {
    /// The endpoint a profile's sessions run on. Its target carries no
    /// `connect_at_launch` ([`RemoteTarget::endpoint`]), so a tab's recorded
    /// target never has it.
    pub fn of(profile: &Profile) -> Self {
        profile
            .remote
            .as_ref()
            .map_or(Self::Local, |target| Self::Remote(target.endpoint()))
    }

    /// The remote target, for a remote endpoint.
    pub fn target(&self) -> Option<&RemoteTarget> {
        match self {
            Self::Local => None,
            Self::Remote(target) => Some(target),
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
            Self::Remote(_) => PathStyle::Posix,
        }
    }

    fn identity(&self) -> Identity<'_> {
        // Every field is named, so a field added to a target has to be
        // placed here: part of the identity, or not.
        match self {
            Self::Local => Identity::Local,
            // Whether a profile connects at launch says nothing of where.
            // Nor where its agents keep attached text.
            Self::Remote(RemoteTarget::Ssh {
                host,
                user,
                port,
                identity_file,
                ssh_args,
                connect_at_launch: _,
                attachments_dir: _,
            }) => Identity::Ssh {
                host,
                user: user.as_deref(),
                port: *port,
                identity_file: identity_file.as_deref(),
                ssh_args,
            },
            Self::Remote(RemoteTarget::Container {
                engine,
                container,
                user,
                connect_at_launch: _,
                attachments_dir: _,
            }) => Identity::Container {
                engine,
                container,
                user: user.as_deref(),
            },
        }
    }

    /// The endpoint as messages name it: `dev@A8:2222`, `A8`, `devbox`.
    pub fn name(&self) -> String {
        match self {
            Self::Local => "this machine".to_string(),
            Self::Remote(RemoteTarget::Ssh {
                host, user, port, ..
            }) => {
                let user = user
                    .as_ref()
                    .map(|user| format!("{user}@"))
                    .unwrap_or_default();
                let port = port.map(|port| format!(":{port}")).unwrap_or_default();
                format!("{user}{host}{port}")
            }
            Self::Remote(RemoteTarget::Container {
                container, user, ..
            }) => match user {
                Some(user) => format!("{user}@{container}"),
                None => container.clone(),
            },
        }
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
            connect_at_launch: false,
            attachments_dir: None,
        }
    }

    fn profile(name: &str, remote: Option<RemoteTarget>) -> Profile {
        Profile {
            name: name.into(),
            remote,
            ..Default::default()
        }
    }

    #[test]
    fn profiles_with_the_same_target_share_a_host() {
        // Different profiles (names, commands, themes) on one endpoint.
        let mut htop = profile("htop on A8", Some(ssh(Some("dev"), Some(22))));
        htop.command = Some("htop".into());
        let shell = profile("A8", Some(ssh(Some("dev"), Some(22))));
        assert_eq!(Host::of(&htop), Host::of(&shell));
        let hosts: HashSet<Host> = [Host::of(&htop), Host::of(&shell)].into();
        assert_eq!(hosts.len(), 1);
        assert_eq!(Host::of(&profile("Shell", None)), Host::Local);
        assert_ne!(Host::of(&shell), Host::Local);
    }

    #[test]
    fn another_user_port_or_option_is_another_host() {
        let base = Host::Remote(ssh(Some("dev"), Some(22)));
        let others = [
            Host::Remote(ssh(Some("root"), Some(22))),
            Host::Remote(ssh(None, Some(22))),
            Host::Remote(ssh(Some("dev"), Some(2222))),
            Host::Remote(ssh(Some("dev"), None)),
            Host::Remote(RemoteTarget::Ssh {
                host: "A8".into(),
                user: Some("dev".into()),
                port: Some(22),
                identity_file: Some("~/.ssh/a8".into()),
                ssh_args: Vec::new(),
                connect_at_launch: false,
                attachments_dir: None,
            }),
            Host::Remote(RemoteTarget::Ssh {
                host: "A8".into(),
                user: Some("dev".into()),
                port: Some(22),
                identity_file: None,
                ssh_args: vec!["-o".into(), "BatchMode=yes".into()],
                connect_at_launch: false,
                attachments_dir: None,
            }),
        ];
        let mut hosts: HashSet<Host> = HashSet::from([base.clone()]);
        for other in others {
            assert_ne!(base, other, "{other:?}");
            assert!(hosts.insert(other));
        }
    }

    #[test]
    fn containers_are_told_apart_by_engine_container_and_user() {
        let container = |engine: &str, container: &str, user: Option<&str>| {
            Host::Remote(RemoteTarget::Container {
                engine: engine.into(),
                container: container.into(),
                user: user.map(Into::into),
                connect_at_launch: false,
                attachments_dir: None,
            })
        };
        let base = container("docker", "devbox", None);
        assert_eq!(base, container("docker", "devbox", None));
        assert_ne!(base, container("podman", "devbox", None));
        assert_ne!(base, container("docker", "other", None));
        assert_ne!(base, container("docker", "devbox", Some("1000")));
        // An SSH host named like the container is another endpoint.
        let ssh = Host::Remote(RemoteTarget::Ssh {
            host: "devbox".into(),
            user: None,
            port: None,
            identity_file: None,
            ssh_args: Vec::new(),
            connect_at_launch: false,
            attachments_dir: None,
        });
        assert_ne!(base, ssh);
    }

    /// 8.1: a profile that connects at launch is on the same endpoint as
    /// one that doesn't, and its host's target (which a tab records) doesn't
    /// carry the setting.
    #[test]
    fn connecting_at_launch_is_no_part_of_the_endpoint() {
        let eager = |target: RemoteTarget| match target {
            RemoteTarget::Ssh {
                connect_at_launch: _,
                host,
                user,
                port,
                identity_file,
                ssh_args,
                attachments_dir,
            } => RemoteTarget::Ssh {
                host,
                user,
                port,
                identity_file,
                ssh_args,
                connect_at_launch: true,
                attachments_dir,
            },
            RemoteTarget::Container {
                connect_at_launch: _,
                engine,
                container,
                user,
                attachments_dir,
            } => RemoteTarget::Container {
                engine,
                container,
                user,
                connect_at_launch: true,
                attachments_dir,
            },
        };
        let container = RemoteTarget::Container {
            engine: "docker".into(),
            container: "devbox".into(),
            user: None,
            connect_at_launch: false,
            attachments_dir: None,
        };
        for target in [ssh(Some("dev"), Some(22)), container] {
            let on = profile("eager", Some(eager(target.clone())));
            let off = profile("lazy", Some(target.clone()));
            assert_eq!(Host::of(&on), Host::of(&off));
            assert_eq!(
                Host::Remote(eager(target.clone())),
                Host::Remote(target.clone())
            );
            assert_eq!(Host::of(&on).target(), Some(&target), "the endpoint alone");
            assert!(!Host::of(&on).target().unwrap().connects_at_launch());
        }
    }

    #[test]
    fn a_local_host_takes_this_machines_path_style() {
        for style in [PathStyle::Posix, PathStyle::Windows] {
            assert_eq!(Host::Local.path_style(style), style);
        }
    }

    #[test]
    fn a_remote_host_reports_posix_paths() {
        let container = RemoteTarget::Container {
            engine: "docker".into(),
            container: "devbox".into(),
            user: None,
            connect_at_launch: false,
            attachments_dir: None,
        };
        for host in [
            Host::Remote(ssh(Some("dev"), Some(22))),
            Host::Remote(container),
        ] {
            for local in [PathStyle::Posix, PathStyle::Windows] {
                assert_eq!(
                    host.path_style(local),
                    PathStyle::Posix,
                    "{host:?} from {local:?}"
                );
            }
        }
    }

    #[test]
    fn hosts_are_named_for_messages() {
        assert_eq!(
            Host::Remote(ssh(Some("dev"), Some(2222))).name(),
            "dev@A8:2222"
        );
        assert_eq!(Host::Remote(ssh(None, None)).name(), "A8");
        let container = RemoteTarget::Container {
            engine: "docker".into(),
            container: "devbox".into(),
            user: None,
            connect_at_launch: false,
            attachments_dir: None,
        };
        assert_eq!(Host::Remote(container).name(), "devbox");
    }
}
