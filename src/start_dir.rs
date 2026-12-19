//! Where a new zone starts (OpenSpec change `remotes-default-directory`,
//! design decision 1): the one order every start follows, as pure
//! functions. A directory asked for or chosen in the directory palette, or
//! the active zone's (when the profile sets no `cwd`), then the profile's
//! `cwd`, then a remote's `cwd`, then home.
//!
//! A remote start always holds a directory: [`remote_start`] has no "send
//! nothing", so a remote terminal can't start in the terminal server's own
//! directory (`types R1`). Its home is `~`, which its host expands. This
//! machine's start ([`local_start`]) names none only when no home is known,
//! which the caller sees as `None`, never as a stand-in path (`types R7`).
//! Nothing here reads the environment (`fcis R2`): the callers gather the
//! facts and pass them in.

use crate::config::{Config, Remote};
use crate::server::Host;

/// A directory a start was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Requested {
    /// `-d`, a restore's record, a split's zone: a directory to try, with a
    /// fallback to home when it isn't one (`terminal::with_checked_dir`).
    /// It wins over the profile's `cwd`.
    Path(String),
    /// The active zone's directory, for a new tab on the same host. It is
    /// followed only when the profile sets no `cwd`: a pin stops following.
    Active(String),
    /// A directory a person chose in the directory palette (OpenSpec change
    /// `profiles-ask-directory`, decision 4): started there or not at all,
    /// never replaced by home when it isn't a directory (the core refuses
    /// it, `SPAWN`'s `cwd_required`). It wins over the profile's `cwd`.
    Chosen(String),
}

impl Requested {
    /// A directory asked for.
    pub fn path(dir: impl AsRef<std::path::Path>) -> Self {
        Self::Path(dir.as_ref().to_string_lossy().into_owned())
    }

    /// The active zone's directory.
    pub fn active(dir: impl AsRef<std::path::Path>) -> Self {
        Self::Active(dir.as_ref().to_string_lossy().into_owned())
    }

    /// A directory chosen in the directory palette.
    pub fn chosen(dir: impl AsRef<std::path::Path>) -> Self {
        Self::Chosen(dir.as_ref().to_string_lossy().into_owned())
    }
}

/// What decides a start, wherever it runs.
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    pub requested: Option<&'a Requested>,
    /// The profile's `cwd`, as its host reads it.
    pub profile_cwd: Option<&'a str>,
}

/// Which input a start's directory came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Requested,
    /// [`Requested::Chosen`]: the start requires it.
    Chosen,
    ActiveZone,
    Profile,
    Remote,
    Home,
}

/// Where a zone starts, and what said so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartDir {
    pub dir: String,
    pub source: Source,
}

/// `text`, unless it is empty (a blank key is none).
fn given(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

/// The first rung that names a directory, from the request down to the
/// profile: the asked directory, else the active zone's (only when the
/// profile sets no `cwd`: a pin stops following), else the profile's `cwd`.
fn named<'a>(inputs: &Inputs<'a>) -> Option<(&'a str, Source)> {
    let profile = given(inputs.profile_cwd);
    let requested = match inputs.requested {
        Some(Requested::Path(dir)) => given(Some(dir)).map(|dir| (dir, Source::Requested)),
        Some(Requested::Chosen(dir)) => given(Some(dir)).map(|dir| (dir, Source::Chosen)),
        Some(Requested::Active(dir)) if profile.is_none() => given(Some(dir)).map(|dir| (dir, Source::ActiveZone)),
        Some(Requested::Active(_)) | None => None,
    };
    requested.or_else(|| profile.map(|dir| (dir, Source::Profile)))
}

/// Where a new zone on a remote starts: what [`named`] gives, else the
/// remote's `cwd` ([`remote_default`]), else `~`, which the remote's host
/// expands. The remote's `cwd` sits below the profile's and below following
/// the active zone, so it is a default and never a pin. Always a directory.
pub fn remote_start(inputs: &Inputs<'_>, remote_cwd: Option<&str>) -> StartDir {
    let (dir, source) = named(inputs)
        .or_else(|| given(remote_cwd).map(|dir| (dir, Source::Remote)))
        .unwrap_or(("~", Source::Home));
    StartDir { dir: dir.to_string(), source }
}

/// Where a new zone on this machine starts: what [`named`] gives, else
/// `home`, this machine's home directory. `None` when nothing names a
/// directory and no home is known: the session then starts in its server's
/// own directory, as it always did.
pub fn local_start(inputs: &Inputs<'_>, home: Option<&str>) -> Option<StartDir> {
    named(inputs)
        .or_else(|| given(home).map(|dir| (dir, Source::Home)))
        .map(|(dir, source)| StartDir { dir: dir.to_string(), source })
}

/// The default directory of the remote `host` runs on, in `config`: its
/// `cwd` when it sets a usable one. None on this machine, for a remote the
/// config no longer has, and for one with no `cwd`.
pub fn remote_default<'a>(config: &'a Config, host: &Host) -> Option<&'a str> {
    match host {
        Host::Local => None,
        Host::Remote { name, .. } => config.remote(name).and_then(Remote::default_dir),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RemoteName;

    const HOME: &str = "/home/me";

    fn asked(dir: &str) -> Requested {
        Requested::Path(dir.into())
    }

    fn following(dir: &str) -> Requested {
        Requested::Active(dir.into())
    }

    fn blank<'a>() -> Inputs<'a> {
        Inputs { requested: None, profile_cwd: None }
    }

    fn remote(inputs: Inputs<'_>, remote_cwd: Option<&str>) -> (String, Source) {
        let start = remote_start(&inputs, remote_cwd);
        (start.dir, start.source)
    }

    fn local(inputs: Inputs<'_>, home: Option<&str>) -> Option<(String, Source)> {
        local_start(&inputs, home).map(|start| (start.dir, start.source))
    }

    fn found(dir: &str, source: Source) -> (String, Source) {
        (dir.to_string(), source)
    }

    /// Every rung, on both kinds of host, with all the rungs below it set.
    #[test]
    fn each_rung_wins_over_the_ones_below_it() {
        let (path, active) = (asked("/asked"), following("/active"));
        let all = |requested| Inputs { requested, profile_cwd: Some("/profile") };
        let unpinned = |requested| Inputs { requested, profile_cwd: None };
        // A directory asked for wins over the profile's.
        assert_eq!(remote(all(Some(&path)), Some("/remote")), found("/asked", Source::Requested));
        assert_eq!(local(all(Some(&path)), Some(HOME)), Some(found("/asked", Source::Requested)));
        // The profile pins: the active zone no longer wins.
        assert_eq!(remote(all(Some(&active)), Some("/remote")), found("/profile", Source::Profile));
        assert_eq!(local(all(Some(&active)), Some(HOME)), Some(found("/profile", Source::Profile)));
        // Without a pin the active zone wins over the remote's `cwd` and home.
        assert_eq!(remote(unpinned(Some(&active)), Some("/remote")), found("/active", Source::ActiveZone));
        assert_eq!(local(unpinned(Some(&active)), Some(HOME)), Some(found("/active", Source::ActiveZone)));
        // The profile's over the remote's and home.
        assert_eq!(remote(all(None), Some("/remote")), found("/profile", Source::Profile));
        assert_eq!(local(all(None), Some(HOME)), Some(found("/profile", Source::Profile)));
    }

    #[test]
    fn a_remotes_cwd_is_the_default_below_the_profile_and_the_active_zone() {
        let active = following("/srv/web");
        assert_eq!(remote(blank(), Some("/srv/app")), found("/srv/app", Source::Remote));
        let profile = Inputs { profile_cwd: Some("/var/log"), ..blank() };
        assert_eq!(remote(profile, Some("/srv/app")), found("/var/log", Source::Profile));
        let followed = Inputs { requested: Some(&active), ..blank() };
        assert_eq!(remote(followed, Some("/srv/app")), found("/srv/web", Source::ActiveZone));
        // Not a pin: a profile that pins stops the active zone, not the remote.
        let pinned = Inputs { requested: Some(&active), profile_cwd: Some("/var/log") };
        assert_eq!(remote(pinned, Some("/srv/app")), found("/var/log", Source::Profile));
    }

    #[test]
    fn nothing_given_is_home_spelt_for_its_host() {
        assert_eq!(remote(blank(), None), found("~", Source::Home));
        assert_eq!(local(blank(), Some(HOME)), Some(found(HOME, Source::Home)));
    }

    /// A machine with no home and nothing named has no directory to give, and
    /// says so as `None`, not as a placeholder path.
    #[test]
    fn this_machine_with_no_home_and_nothing_named_names_no_directory() {
        assert_eq!(local(blank(), None), None);
        assert_eq!(local(blank(), Some("")), None, "a blank home is none");
        let profile = Inputs { profile_cwd: Some("/srv/logs"), ..blank() };
        assert_eq!(local(profile, None), Some(found("/srv/logs", Source::Profile)));
    }

    #[test]
    fn a_blank_value_is_none() {
        let (empty, empty_active) = (asked(""), following(""));
        let blanks = Inputs { requested: Some(&empty), profile_cwd: Some("") };
        assert_eq!(remote(blanks, Some("")), found("~", Source::Home));
        assert_eq!(local(blanks, Some(HOME)), Some(found(HOME, Source::Home)));
        let blank_active = Inputs { requested: Some(&empty_active), profile_cwd: Some("") };
        assert_eq!(remote(blank_active, None), found("~", Source::Home));
        // An empty profile `cwd` doesn't pin, so the active zone is followed.
        let active = following("/active");
        let followed = Inputs { requested: Some(&active), profile_cwd: Some("") };
        assert_eq!(remote(followed, None), found("/active", Source::ActiveZone));
        assert_eq!(local(followed, Some(HOME)), Some(found("/active", Source::ActiveZone)));
    }

    /// A directory chosen in the palette wins over the profile's `cwd`
    /// (`profiles-ask-directory`: the profile's is only the highlighted
    /// row), on both kinds of host, and says it was chosen, so the start
    /// requires it.
    #[test]
    fn a_chosen_directory_wins_over_the_profile_and_says_so() {
        let chosen = Requested::chosen("/srv/app");
        let pinned = Inputs { requested: Some(&chosen), profile_cwd: Some("/profile") };
        assert_eq!(remote(pinned, Some("/remote")), found("/srv/app", Source::Chosen));
        assert_eq!(local(pinned, Some(HOME)), Some(found("/srv/app", Source::Chosen)));
        // A blank choice is none, as a blank request is.
        let blank_choice = Requested::chosen("");
        let blank = Inputs { requested: Some(&blank_choice), profile_cwd: None };
        assert_eq!(remote(blank, Some("/remote")), found("/remote", Source::Remote));
    }

    /// Over every combination of the inputs: a remote always has a
    /// directory, and no directory is ever empty.
    #[test]
    fn a_remote_start_never_lacks_a_directory() {
        let (path, active, chosen) = (asked("/asked"), following("/active"), Requested::chosen("/chosen"));
        let requests = [None, Some(&path), Some(&active), Some(&chosen)];
        let options: [Option<&str>; 3] = [None, Some(""), Some("/x")];
        for requested in requests {
            for profile_cwd in options {
                for remote_cwd in options {
                    let inputs = Inputs { requested, profile_cwd };
                    assert!(!remote_start(&inputs, remote_cwd).dir.is_empty(), "{inputs:?} {remote_cwd:?}");
                    for home in options {
                        if let Some(start) = local_start(&inputs, home) {
                            assert!(!start.dir.is_empty(), "{inputs:?} {home:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_remote_of_the_config_gives_its_cwd_and_this_machine_none() {
        let config = Config::parse(
            "[remotes.A8]\ntype = \"ssh\"\nhost = \"a8\"\ncwd = \"/srv/app\"\n\
             [remotes.plain]\ntype = \"ssh\"\nhost = \"plain\"\n\
             [remotes.bad]\ntype = \"ssh\"\nhost = \"bad\"\ncwd = \"src\"\n",
        )
        .unwrap()
        .config;
        let host = |name: &str| {
            Host::recorded(&config, &RemoteName::new(name).expect("a name")).expect("a remote of the config")
        };
        assert_eq!(remote_default(&config, &host("A8")), Some("/srv/app"));
        assert_eq!(remote_default(&config, &host("plain")), None);
        assert_eq!(remote_default(&config, &host("bad")), None, "a relative cwd reads as absent");
        assert_eq!(remote_default(&config, &Host::Local), None);
    }
}
