//! The home directory of each remote host, as its terminal server said it
//! (OpenSpec change `agents-remote-home-paths`, decisions 2 and 3): what
//! `~` stands for there.
//!
//! [`HostHome`] is a `WELCOME`'s `home` once checked, and [`HostHomes`] the
//! last one each endpoint said, a GPUI global kept while Brindle runs and
//! never written to disk: a stale one would shorten paths wrongly with
//! nothing to correct it until a connection. An agent zone brings it in as
//! its session runs, the directory palette with a lookup's answer, and
//! whoever shows a host's directories observes the global. This machine's
//! home is its own (`dirs::home_dir`), whatever its terminal server says.

use std::sync::Arc;

use brindle_remote_protocol::client::MAX_DIR_PATH;
use brindle_term_core::directory::normal_dir;
use brindle_term_core::shell_integration::{PathStyle, is_absolute_path};
use brindle_term_core::status::is_text_control;

use super::Host;

/// A host's home directory: an absolute path of at most [`MAX_DIR_PATH`]
/// bytes in the host's normal form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostHome(Arc<str>);

impl HostHome {
    /// The home directory a terminal server `said`, on a host whose paths
    /// are in `style`; `None` for text that can't be one there (relative,
    /// empty, or too long) or that would act on the text shown around it
    /// (a control character, one that turns the text's direction
    /// included), which is as good as not said.
    pub fn parse(said: &str, style: PathStyle) -> Option<Self> {
        let whole = said.len() <= MAX_DIR_PATH && is_absolute_path(said, style) && !said.chars().any(is_text_control);
        whole.then(|| Self(normal_dir(said, style).into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The last home directory each remote endpoint said.
#[derive(Debug, Default)]
pub struct HostHomes {
    said: Vec<(Host, HostHome)>,
}

impl gpui::Global for HostHomes {}

impl HostHomes {
    /// Whether `a` and `b` are one endpoint: a remote's name and the keys it
    /// is reached by. Hosts are equal by name alone, and one learned while
    /// the remote's keys named another machine isn't its.
    fn one(a: &Host, b: &Host) -> bool {
        a == b && a.target() == b.target()
    }

    /// The home directory of the endpoint `host`.
    fn get(&self, host: &Host) -> Option<&HostHome> {
        self.said.iter().find(|(known, _)| Self::one(known, host)).map(|(_, home)| home)
    }

    /// `host` said its home directory is `home`, in place of an earlier one.
    fn set(&mut self, host: &Host, home: HostHome) {
        self.said.retain(|(known, _)| !Self::one(known, host));
        self.said.push((host.clone(), home));
    }

    /// `host`'s connection says its home directory is `home`: kept, telling
    /// who observes the global, when it is news. `None` (a server from
    /// before it said so, or no link yet) leaves what is known.
    pub fn learn(host: &Host, home: Option<HostHome>, cx: &mut gpui::App) {
        let Some(home) = home.filter(|_| !host.is_local()) else { return };
        if cx.try_global::<Self>().and_then(|homes| homes.get(host)) != Some(&home) {
            cx.default_global::<Self>().set(host, home);
        }
    }
}

/// `host`'s home directory as far as it is known now: this machine's own,
/// or the last a remote's terminal server said. Never waits for a host.
pub fn home_of(host: &Host, cx: &gpui::App) -> Option<String> {
    match host {
        Host::Local => dirs::home_dir().map(|home| home.to_string_lossy().into_owned()),
        Host::Remote { .. } => Some(cx.try_global::<HostHomes>()?.get(host)?.as_str().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RemoteTarget;

    fn ssh(host: &str) -> RemoteTarget {
        RemoteTarget::Ssh { host: host.into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() }
    }

    #[test]
    fn a_home_directory_is_a_full_path_in_its_hosts_normal_form() {
        let parsed = |said: &str, style| HostHome::parse(said, style).map(|home| home.as_str().to_string());
        assert_eq!(parsed("/home/u", PathStyle::Posix).as_deref(), Some("/home/u"));
        assert_eq!(parsed("/home//u/", PathStyle::Posix).as_deref(), Some("/home/u"));
        assert_eq!(parsed("/", PathStyle::Posix).as_deref(), Some("/"));
        assert_eq!(parsed("c:/Users/u/", PathStyle::Windows).as_deref(), Some(r"C:\Users\u"));
        for style in [PathStyle::Posix, PathStyle::Windows] {
            for not_one in ["", "home/u", "~", "~/src", r"Users\u"] {
                assert_eq!(parsed(not_one, style), None, "{not_one:?} in {style:?}");
            }
            // Nor one that acts on the text around it: a control character,
            // or one that turns its direction.
            for control in ['\n', '\t', '\u{0}', '\u{1b}', '\u{7f}', '\u{9b}', '\u{202e}', '\u{2066}', '\u{200f}'] {
                let root = match style {
                    PathStyle::Posix => "/home/u",
                    PathStyle::Windows => r"C:\Users\u",
                };
                assert_eq!(parsed(&format!("{root}{control}x"), style), None, "{control:?} in {style:?}");
            }
        }
        assert_eq!(parsed("/home/José 日本", PathStyle::Posix).as_deref(), Some("/home/José 日本"));
        assert_eq!(parsed(r"C:\Users\u", PathStyle::Posix), None, "another style's");
        assert_eq!(parsed("/home/u", PathStyle::Windows), None);
        // The bound is the protocol's, on what was said.
        let long = |bytes: usize| format!("/{}", "a".repeat(bytes - 1));
        assert!(parsed(&long(MAX_DIR_PATH), PathStyle::Posix).is_some());
        assert_eq!(parsed(&long(MAX_DIR_PATH + 1), PathStyle::Posix), None);
    }

    /// Kept per endpoint, the last one said; not one learned under a
    /// remote's earlier keys, nor for this machine.
    #[test]
    fn each_endpoints_last_home_is_known() {
        let mut homes = HostHomes::default();
        let (a8, b9) = (Host::named("A8", ssh("a8")), Host::named("B9", ssh("b9")));
        let home = |path| HostHome::parse(path, PathStyle::Posix).unwrap();
        homes.set(&a8, home("/home/u"));
        homes.set(&b9, home("/root"));
        assert_eq!((homes.get(&a8), homes.get(&b9)), (Some(&home("/home/u")), Some(&home("/root"))));
        homes.set(&a8, home("/home/v"));
        assert_eq!(homes.get(&a8), Some(&home("/home/v")), "the last said");
        assert_eq!(homes.get(&Host::named("C1", ssh("a8"))), None, "an endpoint is its remote's name");

        let moved = Host::named("A8", ssh("other"));
        assert_eq!(homes.get(&moved), None, "the remote names another machine now");
        // A zone opened before the remote's keys were edited keeps its own
        // endpoint, so both are kept, and neither is news to the other.
        homes.set(&moved, home("/srv/u"));
        assert_eq!((homes.get(&moved), homes.get(&a8)), (Some(&home("/srv/u")), Some(&home("/home/v"))));
        homes.set(&a8, home("/home/w"));
        assert_eq!((homes.get(&moved), homes.get(&a8)), (Some(&home("/srv/u")), Some(&home("/home/w"))));
        assert_eq!(homes.said.len(), 3, "one home per endpoint");
    }

    #[test]
    fn what_a_host_says_is_told_once_and_nothing_said_changes_nothing() {
        let cx = gpui::TestAppContext::single();
        let a8 = Host::named("A8", ssh("a8"));
        let told = std::rc::Rc::new(std::cell::Cell::new(0));
        cx.update(|cx| {
            let told = told.clone();
            cx.observe_global::<HostHomes>(move |_| told.set(told.get() + 1)).detach();
        });
        let home = || HostHome::parse("/home/u", PathStyle::Posix);
        cx.update(|cx| {
            HostHomes::learn(&a8, None, cx);
            assert_eq!(home_of(&a8, cx), None);
        });
        assert_eq!(told.get(), 0, "nothing said");
        cx.update(|cx| HostHomes::learn(&a8, home(), cx));
        cx.update(|cx| {
            HostHomes::learn(&a8, home(), cx);
            HostHomes::learn(&a8, None, cx);
            assert_eq!(home_of(&a8, cx).as_deref(), Some("/home/u"));
        });
        assert_eq!(told.get(), 1, "news once");
        // This machine's is its own, whatever its server said.
        cx.update(|cx| {
            HostHomes::learn(&Host::Local, home(), cx);
            assert_eq!(home_of(&Host::Local, cx), dirs::home_dir().map(|home| home.to_string_lossy().into_owned()));
        });
        assert_eq!(told.get(), 1);
    }
}
