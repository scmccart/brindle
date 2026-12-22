//! The directories agent zones were started in, per host (OpenSpec change
//! `agents-directory-picker`, design decisions 9 and 10): the list the
//! directory palette offers after the active zone's own, kept in
//! `recent-dirs.toml` beside `session.toml`.
//!
//! Pure (`fcis R1`–`R3`): [`RecentDirs`] records, forgets and answers, and
//! [`RecentDirs::parse`] and [`RecentDirs::to_text`] are the file's text in
//! and out. The shell (`main.rs`, the workspace) reads and writes the file,
//! holds the list as a global and decides when to record.
//!
//! One list per host, by [`Host`]'s identity, a remote's name (none: this
//! machine), so two profiles that name one remote share one, and the same
//! host under two names has two; hosts are kept most
//! recently used first, each with its directories most recent first. A
//! directory is the host's own text of it, so a Windows path is kept as a
//! Windows path wherever Brindle runs. Each is kept in its host's normal
//! form, and two are the same when `brindle_term_core::directory::same_dir`
//! says so (OpenSpec change `directory-normalization`).

use serde::{Deserialize, Serialize};

use crate::config::RemoteName;
use crate::directory_palette::expand;
use crate::server::Host;
use crate::session::RecordedRemote;
use brindle_term_core::directory::{normal_dir, same_dir};
use brindle_term_core::shell_integration::PathStyle;

/// The file's format version; a later one is left alone ([`RecentLoad::Newer`]).
pub const VERSION: u32 = 1;
/// How many directories a host keeps.
pub const MAX_DIRS: usize = 20;
/// How many hosts are kept.
pub const MAX_HOSTS: usize = 16;
/// The file's name, beside `session.toml`.
pub const FILE_NAME: &str = "recent-dirs.toml";

/// One host's directories, most recent first.
#[derive(Debug, Clone, PartialEq)]
struct HostDirs {
    /// The remote's name; none for this machine.
    remote: Option<RemoteName>,
    dirs: Vec<String>,
}

impl HostDirs {
    fn is(&self, host: &Host) -> bool {
        self.remote.as_ref() == host.remote_name()
    }

    /// Leaves out every directory that is `dir`, `~` standing for `home`.
    fn leave_out(&mut self, dir: &str, home: Option<&str>, style: PathStyle) {
        let dir = expand(dir, home, style);
        self.dirs.retain(|known| !same_dir(&expand(known, home, style), &dir, style));
    }
}

/// The recent directories of every host.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RecentDirs {
    /// Most recently used host first.
    hosts: Vec<HostDirs>,
}

/// What reading the file found; its text is what the log says.
#[derive(Debug, Clone, PartialEq)]
pub enum RecentLoad {
    /// The list, with an entry that didn't read left out.
    Read(RecentDirs),
    /// Text that isn't a recent-directories file.
    Bad(String),
    /// A file of a later version: left unread and never written over.
    Newer(u32),
}

impl RecentDirs {
    /// `dir` was an agent zone's directory on `host`, whose paths are in
    /// `style`: it goes first in the host's normal form ([`normal_dir`],
    /// OpenSpec change `directory-normalization`), one that is the same
    /// directory ([`same_dir`]) removed, the list kept to [`MAX_DIRS`] and
    /// the hosts to [`MAX_HOSTS`]. One written with `~` is compared by
    /// `home`, the host's home directory as far as it is known, and kept
    /// with its `~` (OpenSpec change `agents-remote-home-paths`, decision
    /// 4). True when the list changed, so it is worth saving.
    pub fn record(&mut self, host: &Host, dir: &str, home: Option<&str>, style: PathStyle) -> bool {
        if dir.is_empty() {
            return false;
        }
        let before = self.clone();
        let mut entry = match self.hosts.iter().position(|entry| entry.is(host)) {
            Some(at) => self.hosts.remove(at),
            None => HostDirs { remote: host.remote_name().cloned(), dirs: Vec::new() },
        };
        entry.leave_out(dir, home, style);
        entry.dirs.insert(0, normal_dir(dir, style));
        entry.dirs.truncate(MAX_DIRS);
        self.hosts.insert(0, entry);
        self.hosts.truncate(MAX_HOSTS);
        *self != before
    }

    /// `dir` is gone on `host`: it is left out of its list, compared as
    /// [`RecentDirs::record`] does. True when it was there.
    pub fn forget(&mut self, host: &Host, dir: &str, home: Option<&str>, style: PathStyle) -> bool {
        let Some(at) = self.hosts.iter().position(|entry| entry.is(host)) else {
            return false;
        };
        let entry = &mut self.hosts[at];
        let before = entry.dirs.len();
        entry.leave_out(dir, home, style);
        let removed = entry.dirs.len() != before;
        if entry.dirs.is_empty() {
            self.hosts.remove(at);
        }
        removed
    }

    /// `host`'s directories, most recent first.
    pub fn for_host(&self, host: &Host) -> &[String] {
        self.hosts.iter().find(|entry| entry.is(host)).map_or(&[], |entry| entry.dirs.as_slice())
    }

    /// Reads the file's text, written by this machine, whose paths are in
    /// `local` (the shell's `LOCAL_PATH_STYLE`). Each directory is read in
    /// its host's normal form (a remote's is POSIX), the first of two that
    /// are one kept, so a file an earlier build wrote converges with no
    /// change to its format.
    pub fn parse(text: &str, local: PathStyle) -> RecentLoad {
        #[derive(Deserialize)]
        struct Version {
            version: Option<u32>,
        }
        let version: Version = match toml::from_str(text) {
            Ok(version) => version,
            Err(error) => return RecentLoad::Bad(format!("not a valid recent-directories file: {}", error.message())),
        };
        match version.version {
            Some(VERSION) => {}
            Some(later) if later > VERSION => return RecentLoad::Newer(later),
            Some(other) => return RecentLoad::Bad(format!("unknown format version {other} (this Brindle reads {VERSION})")),
            None => return RecentLoad::Bad("no format version".into()),
        }
        let file: File = match toml::from_str(text) {
            Ok(file) => file,
            Err(error) => return RecentLoad::Bad(format!("not a valid recent-directories file: {}", error.message())),
        };
        let mut read = RecentDirs::default();
        for entry in file.hosts {
            let remote = match entry.remote {
                None => None,
                Some(RecordedRemote::Named(name)) => Some(name),
                // A remote this build can't read (an earlier build's target
                // table, say): left out, as a zone's is.
                Some(RecordedRemote::Unread) => continue,
            };
            if read.hosts.iter().any(|known| known.remote == remote) {
                continue;
            }
            // The style is the host's own: this machine's, or a remote's,
            // which is POSIX.
            let style = if remote.is_some() { PathStyle::Posix } else { local };
            let mut dirs: Vec<String> = Vec::new();
            for dir in entry.dirs {
                if !dir.is_empty() && !dirs.iter().any(|known| same_dir(known, &dir, style)) {
                    dirs.push(normal_dir(&dir, style));
                }
            }
            dirs.truncate(MAX_DIRS);
            if !dirs.is_empty() {
                read.hosts.push(HostDirs { remote, dirs });
            }
        }
        read.hosts.truncate(MAX_HOSTS);
        RecentLoad::Read(read)
    }

    /// The file's text.
    pub fn to_text(&self) -> Result<String, toml::ser::Error> {
        let file = File {
            version: VERSION,
            hosts: self
                .hosts
                .iter()
                .map(|entry| HostEntry {
                    dirs: entry.dirs.clone(),
                    remote: entry.remote.clone().map(RecordedRemote::Named),
                })
                .collect(),
        };
        toml::to_string(&file)
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    #[serde(default)]
    hosts: Vec<HostEntry>,
}

#[derive(Serialize, Deserialize)]
struct HostEntry {
    #[serde(default)]
    dirs: Vec<String>,
    /// Left out for this machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    remote: Option<RecordedRemote>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RemoteTarget;

    const POSIX: PathStyle = PathStyle::Posix;
    const WINDOWS: PathStyle = PathStyle::Windows;

    /// The remote called `host`, an SSH host of that name.
    fn ssh(host: &str) -> Host {
        Host::named(
            host,
            RemoteTarget::Ssh { host: host.into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
        )
    }

    /// The remote called `name`, a container of that name.
    fn container(name: &str) -> Host {
        Host::named(name, RemoteTarget::Container { engine: "docker".into(), container: name.into(), user: None })
    }

    #[test]
    fn a_recorded_directory_goes_first_and_a_repeat_moves_it_up() {
        let mut recent = RecentDirs::default();
        assert!(recent.record(&Host::Local, "/a", None, POSIX));
        assert!(recent.record(&Host::Local, "/b", None, POSIX));
        assert!(recent.record(&Host::Local, "/a", None, POSIX));
        assert_eq!(recent.for_host(&Host::Local), ["/a", "/b"]);
        // Already first: nothing to save.
        assert!(!recent.record(&Host::Local, "/a", None, POSIX));
        assert!(!recent.record(&Host::Local, "", None, POSIX));
    }

    #[test]
    fn a_trailing_separator_is_the_same_directory() {
        let mut recent = RecentDirs::default();
        recent.record(&Host::Local, "/a/b", None, POSIX);
        recent.record(&Host::Local, "/a/b/", None, POSIX);
        assert_eq!(recent.for_host(&Host::Local), ["/a/b"]);
        recent.record(&Host::Local, "/", None, POSIX);
        recent.record(&Host::Local, "//", None, POSIX);
        assert_eq!(recent.for_host(&Host::Local), ["/", "/a/b"]);
    }

    /// `agents-remote-home-paths` decision 4: a directory recorded with `~`
    /// and the same one in full are one directory once the home is known,
    /// kept as it was last chosen; every other stays as it was written.
    #[test]
    fn a_tilde_directory_is_the_one_in_full_once_the_home_is_known() {
        let (mut recent, home) = (RecentDirs::default(), Some("/home/u"));
        for dir in ["/home/u/src/api", "/srv/app", "~/src/api", "~/notes/"] {
            recent.record(&ssh("A8"), dir, None, POSIX);
        }
        assert_eq!(recent.for_host(&ssh("A8")), ["~/notes", "~/src/api", "/srv/app", "/home/u/src/api"], "not known");
        assert!(recent.record(&ssh("A8"), "~/src/api", home, POSIX));
        assert_eq!(recent.for_host(&ssh("A8")), ["~/src/api", "~/notes", "/srv/app"]);
        assert!(recent.record(&ssh("A8"), "/home/u/notes", home, POSIX));
        assert_eq!(recent.for_host(&ssh("A8")), ["/home/u/notes", "~/src/api", "/srv/app"]);
        assert!(!recent.forget(&ssh("A8"), "/home/u/src/api", None, POSIX), "not known to be one");
        assert!(recent.forget(&ssh("A8"), "/home/u/src/api", home, POSIX));
        assert_eq!(recent.for_host(&ssh("A8")), ["/home/u/notes", "/srv/app"]);
    }

    #[test]
    fn the_windows_style_ignores_case_and_keeps_a_drive_root() {
        let mut recent = RecentDirs::default();
        recent.record(&Host::Local, "C:\\Src\\App", None, WINDOWS);
        recent.record(&Host::Local, "c:\\src\\app\\", None, WINDOWS);
        assert_eq!(recent.for_host(&Host::Local), ["C:\\src\\app"]);
        recent.record(&Host::Local, "C:\\", None, WINDOWS);
        recent.record(&Host::Local, "c:/", None, WINDOWS);
        assert_eq!(recent.for_host(&Host::Local), ["C:\\", "C:\\src\\app"]);
        // On POSIX case is part of the name.
        let mut posix = RecentDirs::default();
        posix.record(&Host::Local, "/Src", None, POSIX);
        posix.record(&Host::Local, "/src", None, POSIX);
        assert_eq!(posix.for_host(&Host::Local).len(), 2);
    }

    #[test]
    fn each_host_keeps_its_own_list_and_the_latest_host_comes_first() {
        let mut recent = RecentDirs::default();
        recent.record(&Host::Local, "/home/u", None, POSIX);
        recent.record(&ssh("A8"), "/srv/app", None, POSIX);
        recent.record(&container("dev"), "/work", None, POSIX);
        assert_eq!(recent.for_host(&Host::Local), ["/home/u"]);
        assert_eq!(recent.for_host(&ssh("A8")), ["/srv/app"]);
        assert_eq!(recent.for_host(&container("dev")), ["/work"]);
        assert!(recent.for_host(&ssh("other")).is_empty());
        recent.record(&Host::Local, "/home/u/x", None, POSIX);
        assert!(recent.hosts[0].is(&Host::Local));
    }

    /// The identity is the remote's name: its keys changing keeps its list,
    /// and the same host under another name has a list of its own.
    #[test]
    fn a_list_belongs_to_a_remotes_name_not_its_keys() {
        let at = |name: &str, host: &str| {
            Host::named(
                name,
                RemoteTarget::Ssh { host: host.into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
            )
        };
        let mut recent = RecentDirs::default();
        recent.record(&at("lab", "A8"), "/a", None, POSIX);
        recent.record(&at("lab", "B9"), "/b", None, POSIX);
        assert_eq!(recent.for_host(&at("lab", "C7")), ["/b", "/a"]);
        assert_eq!(recent.hosts.len(), 1);
        assert!(recent.for_host(&at("lab2", "B9")).is_empty(), "a rename starts fresh");
    }

    #[test]
    fn both_lists_are_bounded() {
        let mut recent = RecentDirs::default();
        for n in 0..(MAX_DIRS + 5) {
            recent.record(&Host::Local, &format!("/d{n}"), None, POSIX);
        }
        let dirs = recent.for_host(&Host::Local);
        assert_eq!(dirs.len(), MAX_DIRS);
        assert_eq!(dirs[0], format!("/d{}", MAX_DIRS + 4));
        for n in 0..(MAX_HOSTS + 3) {
            recent.record(&ssh(&format!("h{n}")), "/x", None, POSIX);
        }
        assert_eq!(recent.hosts.len(), MAX_HOSTS);
        assert!(recent.for_host(&Host::Local).is_empty(), "the oldest host went");
        assert_eq!(recent.for_host(&ssh(&format!("h{}", MAX_HOSTS + 2))), ["/x"]);
    }

    #[test]
    fn a_forgotten_directory_is_gone_and_an_empty_host_with_it() {
        let mut recent = RecentDirs::default();
        recent.record(&Host::Local, "/a", None, POSIX);
        recent.record(&Host::Local, "/b", None, POSIX);
        assert!(recent.forget(&Host::Local, "/a/", None, POSIX));
        assert!(!recent.forget(&Host::Local, "/a", None, POSIX));
        assert!(!recent.forget(&ssh("A8"), "/b", None, POSIX));
        assert_eq!(recent.for_host(&Host::Local), ["/b"]);
        assert!(recent.forget(&Host::Local, "/b", None, POSIX));
        assert!(recent.hosts.is_empty());
    }

    #[test]
    fn the_text_round_trips_with_every_kind_of_host() {
        let mut recent = RecentDirs::default();
        recent.record(&Host::Local, "/home/u/src", None, POSIX);
        recent.record(&Host::Local, "/home/u", None, POSIX);
        recent.record(&ssh("A8"), "/srv/app", None, POSIX);
        recent.record(&container("dev"), "/work", None, POSIX);
        let text = recent.to_text().unwrap();
        assert!(text.starts_with("version = 1\n"), "{text}");
        assert_eq!(RecentDirs::parse(&text, POSIX), RecentLoad::Read(recent));
        assert_eq!(RecentDirs::parse(&RecentDirs::default().to_text().unwrap(), POSIX), RecentLoad::Read(RecentDirs::default()));
    }

    #[test]
    fn a_windows_local_list_round_trips_as_written() {
        let mut recent = RecentDirs::default();
        recent.record(&Host::Local, "C:\\Src\\App", None, WINDOWS);
        let text = recent.to_text().unwrap();
        assert_eq!(RecentDirs::parse(&text, WINDOWS), RecentLoad::Read(recent));
    }

    /// OpenSpec change `directory-normalization`: two spellings recorded
    /// are one, in the normal form.
    #[test]
    fn two_spellings_of_a_windows_directory_are_recorded_once_in_its_normal_form() {
        let mut recent = RecentDirs::default();
        recent.record(&Host::Local, "C:/src/api", None, WINDOWS);
        recent.record(&Host::Local, "c:\\src\\api\\", None, WINDOWS);
        assert_eq!(recent.for_host(&Host::Local), ["C:\\src\\api"]);
        assert!(recent.forget(&Host::Local, "/C:/SRC/api", None, WINDOWS));
    }

    /// A file an earlier build wrote reads in the normal form, the first of
    /// two spellings kept and nothing else lost; a remote's stays POSIX,
    /// and what is read writes back and reads the same.
    #[test]
    fn a_file_from_before_reads_each_directory_once_in_its_normal_form() {
        let text = "version = 1\n\
            [[hosts]]\ndirs = [\"C:/src/web\", \"D:\\\\x\", \"c:\\\\SRC\\\\web\", \"~\", \"C:/src/api/\"]\n\
            [[hosts]]\ndirs = [\"/srv/app/\", \"/srv/App\", \"/srv/app\"]\nremote = \"A8\"\n";
        let RecentLoad::Read(read) = RecentDirs::parse(text, WINDOWS) else { panic!("not read") };
        assert_eq!(read.for_host(&Host::Local), ["C:\\src\\web", "D:\\x", "~", "C:\\src\\api"]);
        assert_eq!(read.for_host(&ssh("A8")), ["/srv/app", "/srv/App"]);
        let again = read.to_text().unwrap();
        assert_eq!(RecentDirs::parse(&again, WINDOWS), RecentLoad::Read(read.clone()));
        // On Linux the same local entries are POSIX directories.
        let RecentLoad::Read(posix) = RecentDirs::parse(text, POSIX) else { panic!("not read") };
        assert_eq!(posix.for_host(&Host::Local).len(), 5);
    }

    #[test]
    fn a_file_that_isnt_ours_is_bad_and_a_later_one_is_left_alone() {
        for text in ["not toml [", "hosts = []", "version = 0\n", "version = \"1\"\n", "version = 1\n[[hosts]]\ndirs = 3\n"] {
            assert!(matches!(RecentDirs::parse(text, POSIX), RecentLoad::Bad(_)), "{text:?}");
        }
        assert_eq!(RecentDirs::parse("version = 2\nanything = true\n", POSIX), RecentLoad::Newer(2));
        assert_eq!(RecentDirs::parse("version = 99\n[[hosts]]\ndirs = 3\n", POSIX), RecentLoad::Newer(99));
    }

    #[test]
    fn an_entry_that_cant_be_read_is_left_out_and_the_rest_kept() {
        let text = "version = 1\n\
            [[hosts]]\ndirs = [\"/a\", \"\", \"/a/\", \"/b\"]\n\
            [[hosts]]\ndirs = [\"/lost\"]\n[hosts.remote]\ntype = \"ssh\"\nhost = \"x\"\n\
            [[hosts]]\ndirs = [\"/again\"]\n";
        let RecentLoad::Read(read) = RecentDirs::parse(text, POSIX) else { panic!("not read") };
        // The unreadable remote (an earlier build's target table) is gone, the
        // repeat of the local host is dropped, empties and repeats go.
        assert_eq!(read.hosts.len(), 1);
        assert_eq!(read.for_host(&Host::Local), ["/a", "/b"]);
        // The next write drops the target table for good.
        let again = read.to_text().unwrap();
        assert!(!again.contains("host = \"x\"") && !again.contains("/lost"), "{again}");
    }

    #[test]
    fn a_remote_is_recorded_by_its_name() {
        let mut recent = RecentDirs::default();
        recent.record(&ssh("A8"), "/srv/app", None, POSIX);
        let text = recent.to_text().unwrap();
        assert!(text.contains("remote = \"A8\""), "{text}");
        assert_eq!(RecentDirs::parse(&text, POSIX), RecentLoad::Read(recent));
    }

    #[test]
    fn a_read_list_is_bounded_whatever_the_file_holds() {
        let many: Vec<String> = (0..50).map(|n| format!("\"/d{n}\"")).collect();
        let hosts: String = (0..30)
            .map(|n| format!("[[hosts]]\ndirs = [{}]\nremote = \"h{n}\"\n", many.join(", ")))
            .collect();
        let RecentLoad::Read(read) = RecentDirs::parse(&format!("version = 1\n{hosts}"), POSIX) else { panic!("not read") };
        assert_eq!(read.hosts.len(), MAX_HOSTS);
        assert!(read.hosts.iter().all(|entry| entry.dirs.len() == MAX_DIRS));
    }
}
