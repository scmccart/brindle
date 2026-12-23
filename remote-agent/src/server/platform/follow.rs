//! Following a path that an agent gave to the file it leads to (OpenSpec
//! change `agents-mcp-server`, design decision 10), one name at a time.
//!
//! The path is hostile, and so may be whatever changes the file system
//! while it is followed. So:
//!
//! - **Each link's target is judged before it is followed.** [`follow`]
//!   gives its `check` the whole path a link leads to, before anything on
//!   it is looked at. On Windows, looking at `\\host\share` alone would
//!   send the user's credentials to that host.
//! - **What is judged is what is opened.** Every name is opened in the
//!   directory opened before it, never by its path from the root again, and
//!   what it is is asked of that handle. A directory swapped for a link
//!   meanwhile changes nothing.
//! - **Only a regular file is opened for reading**, last, through the
//!   handle that said it is one.
//!
//! This module decides which name is next, what a link leads to and when to
//! stop, over [`Places`], which each platform's `follow` implements with
//! handles and the tests with a tree in memory. It also reads what Windows
//! says of a link and of a drive ([`reparse_target`], [`drive`]). Pure
//! (`fcis R1`–`R3`), and tested on every platform.

use std::collections::VecDeque;
use std::io;

use super::PathStyle;

/// The most links one path is followed through, as Linux counts.
pub const MAX_LINKS: usize = 40;

/// How many directories deep a path is followed. Each is held open, so ten
/// stuck looks (`core/looks.rs`) hold under 700 handles, and a core with the
/// usual limit of 1,024 can still take a connection.
pub const MAX_DEPTH: usize = 64;

/// What a name in a directory is, as the handle opened on it says.
#[derive(Debug)]
pub enum Named<D, F> {
    Dir(D),
    /// A regular file, not open for reading yet.
    File(F),
    /// A link, and what it holds, as the platform writes paths. `None` when
    /// that isn't text.
    Link(Option<String>),
    /// A pipe, a socket, a device, a link no path is in, or a file of the
    /// kernel's own.
    Other,
}

/// What a path starts from.
#[derive(Debug)]
pub enum Root<D> {
    Dir(D),
    /// A Windows drive that stands for this directory (`subst`).
    Elsewhere(String),
    /// A Windows drive that stands for a network share.
    Network,
}

/// What opens the names of a path.
pub trait Places {
    type Dir;
    type File;
    type Open;
    /// The root `root` (`/`, or `C:\`).
    fn root(&self, root: &str) -> io::Result<Root<Self::Dir>>;
    /// `name` in `dir`, opened as itself when it is a link.
    fn named(&self, dir: &Self::Dir, name: &str) -> io::Result<Named<Self::Dir, Self::File>>;
    /// The file `file` opened for reading: that very file, whatever has its
    /// name now.
    fn read(&self, file: Self::File) -> io::Result<Self::Open>;
}

/// Why a path led to no file. `R` is what the check gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped<R> {
    /// The check refused the path, or what a link leads to.
    Refused(R),
    Missing,
    /// It leads to something that isn't a regular file, or through one.
    NotAFile,
    /// The system wouldn't open it, or it leads through more than
    /// [`MAX_LINKS`] links or [`MAX_DEPTH`] directories, or through a link
    /// that isn't text.
    Unreadable,
    /// A drive stands for a network share: the path's own, or, `by_link`,
    /// one that a link in it led to.
    Network { by_link: bool },
    TooSlow,
}

/// The file a path led to, open for reading, and its path with no link in
/// it.
#[derive(Debug)]
pub struct Followed<O> {
    pub file: O,
    pub path: String,
}

/// Follows `path`, absolute and already checked, to its file. `check`
/// judges the whole path that a link leads to before it is followed;
/// `expired` says whether the time is up, before each name.
pub fn follow<P: Places, R>(
    places: &P,
    style: PathStyle,
    path: &str,
    check: impl Fn(&str) -> Result<(), R>,
    expired: impl Fn() -> bool,
) -> Result<Followed<P::Open>, Stopped<R>> {
    let mut links = 0usize;
    let (mut root, rest) = split_root(style, path).ok_or(Stopped::Unreadable)?;
    let mut ahead: VecDeque<String> = names(style, rest);
    // The directories opened so far, each with its name; the root's apart.
    let mut base = None;
    let mut within: Vec<(String, P::Dir)> = Vec::new();
    // One more link followed: what it leads to, with what is still ahead,
    // is judged, and becomes what is ahead.
    let leads = |links: &mut usize, root: &str, within: &str, target: &str, ahead: &mut VecDeque<String>| {
        *links += 1;
        if *links > MAX_LINKS {
            return Err(Stopped::Unreadable);
        }
        let mut whole = joined(style, root, within, target);
        for name in ahead.iter() {
            whole.push(separator(style));
            whole.push_str(name);
        }
        check(&whole).map_err(Stopped::Refused)?;
        let target_root = split_root(style, &whole).ok_or(Stopped::Unreadable)?.0;
        for name in names(style, after_root(style, target)).into_iter().rev() {
            ahead.push_front(name);
        }
        Ok((target_root, is_rooted(style, target)))
    };
    loop {
        if expired() {
            return Err(Stopped::TooSlow);
        }
        if base.is_none() {
            match places.root(&root).map_err(|error| failed(&error))? {
                Root::Dir(dir) => base = Some(dir),
                Root::Elsewhere(folder) => {
                    (root, _) = leads(&mut links, &root, "", &folder, &mut ahead)?;
                    continue;
                }
                Root::Network => return Err(Stopped::Network { by_link: links > 0 }),
            }
        }
        let Some(name) = ahead.pop_front() else {
            // It ends at a directory.
            return Err(Stopped::NotAFile);
        };
        if name == ".." {
            within.pop();
            continue;
        }
        let Some(dir) = within.last().map(|(_, dir)| dir).or(base.as_ref()) else {
            return Err(Stopped::Unreadable);
        };
        match places.named(dir, &name).map_err(|error| failed(&error))? {
            Named::Dir(dir) => {
                if within.len() >= MAX_DEPTH {
                    return Err(Stopped::Unreadable);
                }
                within.push((name, dir));
            }
            Named::Link(None) => return Err(Stopped::Unreadable),
            Named::Link(Some(target)) => {
                let here = written(style, &within);
                let (target_root, rooted) = leads(&mut links, &root, &here, &target, &mut ahead)?;
                if rooted {
                    within.clear();
                }
                if target_root != root {
                    base = None;
                    root = target_root;
                }
            }
            // A file has nothing in it.
            Named::File(_) if !ahead.is_empty() => return Err(Stopped::NotAFile),
            Named::File(file) => {
                let mut path = root + &written(style, &within);
                if !within.is_empty() {
                    path.push(separator(style));
                }
                path.push_str(&name);
                let file = places.read(file).map_err(|error| failed(&error))?;
                return Ok(Followed { file, path });
            }
            Named::Other => return Err(Stopped::NotAFile),
        }
    }
}

/// What the system's error says of the path. Not a name that is too long:
/// no file can have it.
fn failed<R>(error: &io::Error) -> Stopped<R> {
    let kind = error.kind();
    if matches!(kind, io::ErrorKind::NotFound | io::ErrorKind::InvalidFilename) {
        Stopped::Missing
    } else if matches!(kind, io::ErrorKind::NotADirectory | io::ErrorKind::IsADirectory) {
        Stopped::NotAFile
    } else {
        Stopped::Unreadable
    }
}

fn separates(style: PathStyle, c: char) -> bool {
    match style {
        PathStyle::Posix => c == '/',
        PathStyle::Windows => c == '/' || c == '\\',
    }
}

fn separator(style: PathStyle) -> char {
    match style {
        PathStyle::Posix => '/',
        PathStyle::Windows => '\\',
    }
}

/// `path`'s root, as [`Places::root`] is given it, and the rest. `None` for
/// a path with none: a relative one, and on Windows anything but a drive's
/// (`\\host\share`, `\\?\C:\`, `\dir`).
fn split_root(style: PathStyle, path: &str) -> Option<(String, &str)> {
    match style {
        PathStyle::Posix => path.strip_prefix('/').map(|rest| ("/".to_owned(), rest)),
        PathStyle::Windows => {
            let mut chars = path.chars();
            let drive = chars.next().filter(char::is_ascii_alphabetic)?;
            (chars.next() == Some(':')).then_some(())?;
            chars.next().filter(|c| separates(style, *c))?;
            Some((format!("{}:\\", drive.to_ascii_uppercase()), chars.as_str()))
        }
    }
}

/// `target` past its root, or all of it when it has none.
fn after_root(style: PathStyle, target: &str) -> &str {
    split_root(style, target).map_or(target, |(_, rest)| rest)
}

/// Whether a link's target starts over from a root: its own, or on Windows
/// that of the drive the link is on (`\dir`).
fn is_rooted(style: PathStyle, target: &str) -> bool {
    target.starts_with(|c| separates(style, c)) || split_root(style, target).is_some()
}

/// Where `target`, a link's, leads from the directory `within` (as
/// [`written`]) under `root`: itself when it is a whole path or one the
/// check must refuse (`\\host\share`).
fn joined(style: PathStyle, root: &str, within: &str, target: &str) -> String {
    let doubled = {
        let mut chars = target.chars();
        chars.next().is_some_and(|c| separates(style, c)) && chars.next().is_some_and(|c| separates(style, c))
    };
    match style {
        PathStyle::Posix if target.starts_with('/') => target.to_owned(),
        PathStyle::Windows if doubled || split_root(style, target).is_some() => target.to_owned(),
        PathStyle::Windows if is_rooted(style, target) => {
            format!("{root}{}", target.trim_start_matches(|c| separates(style, c)))
        }
        PathStyle::Posix | PathStyle::Windows if within.is_empty() => format!("{root}{target}"),
        PathStyle::Posix | PathStyle::Windows => format!("{root}{within}{}{target}", separator(style)),
    }
}

/// The names of `path`, without those that lead nowhere.
fn names(style: PathStyle, path: &str) -> VecDeque<String> {
    path.split(|c| separates(style, c)).filter(|name| !name.is_empty() && *name != ".").map(str::to_owned).collect()
}

/// The directories `within` as a path from the root, with no separator
/// around it.
fn written<D>(style: PathStyle, within: &[(String, D)]) -> String {
    let mut path = String::new();
    for (name, _) in within {
        if !path.is_empty() {
            path.push(separator(style));
        }
        path.push_str(name);
    }
    path
}

/// `IO_REPARSE_TAG_MOUNT_POINT`: a junction, or a volume mounted in a
/// folder.
pub const MOUNT_POINT: u32 = 0xA000_0003;
/// `IO_REPARSE_TAG_SYMLINK`.
pub const SYMLINK: u32 = 0xA000_000C;

/// What a Windows reparse point's `tag` makes of the name it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reparse {
    /// It stands for another path: read it ([`reparse_target`]).
    Link,
    /// It is the file or directory it looks like, kept some way of its own:
    /// compressed, deduplicated, or a cloud provider's.
    Itself,
    /// Anything else: a socket, a pipe or a device of WSL's, an app's
    /// alias, a tag Brindle doesn't know.
    Other,
}

/// What the reparse point `tag` is.
pub fn reparse(tag: u32) -> Reparse {
    match tag {
        MOUNT_POINT | SYMLINK => Reparse::Link,
        // WOF, dedup, WCI's two, and `IO_REPARSE_TAG_CLOUD` to `CLOUD_F`.
        0x8000_0017 | 0x8000_0013 | 0x8000_0018 | 0x9000_1018 => Reparse::Itself,
        cloud if cloud & 0xFFFF_0FFF == 0x9000_001A => Reparse::Itself,
        _ => Reparse::Other,
    }
}

/// The path in `buffer`, a `REPARSE_DATA_BUFFER` of a symbolic link or a
/// mount point, as a path a program writes ([`plain_target`]); `None` when
/// it doesn't read, or isn't text.
pub fn reparse_target(buffer: &[u8]) -> Option<String> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(buffer.get(at..at + 2)?.try_into().ok()?));
    let tag = u32::from_le_bytes(buffer.get(..4)?.try_into().ok()?);
    // After the 8-byte header: the names' offsets and lengths, and for a
    // symbolic link its flags.
    let names = match tag {
        SYMLINK => 8 + 8 + 4,
        MOUNT_POINT => 8 + 8,
        _ => return None,
    };
    let (offset, length) = (usize::from(u16_at(8)?), usize::from(u16_at(10)?));
    let bytes = buffer.get(names + offset..names + offset + length)?;
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    let target = String::from_utf16(&units).ok()?;
    (!target.is_empty()).then(|| plain_target(&target))
}

/// A link's target as the kernel keeps it (`\??\C:\p`), as a program would
/// write it. A network path becomes `\\host\share`, and what is neither a
/// drive's nor a network's (`\??\Volume{…}\`) stays as it is; the check
/// refuses both.
fn plain_target(kept: &str) -> String {
    let Some(rest) = kept.strip_prefix(r"\??\") else {
        return kept.to_owned();
    };
    if let Some(share) = strip_prefix_ignoring_case(rest, r"UNC\") {
        return format!(r"\\{share}");
    }
    if split_root(PathStyle::Windows, rest).is_some() { rest.to_owned() } else { kept.to_owned() }
}

fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len()..])
}

/// What a Windows drive stands for, from the name of its device
/// (`QueryDosDeviceW`, which asks the system alone and no other computer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drive {
    /// A disk of this computer: its device's own name, to open it by, so
    /// that what was asked about is what is opened.
    Disk(String),
    /// Another directory (`subst`).
    Folder(String),
    Network,
    /// A device Brindle doesn't know. Opening one could do anything: a
    /// drive can be made to stand for the pipes.
    Unknown,
}

/// What the device name `target` says a drive is.
pub fn drive(target: &str) -> Drive {
    if target.starts_with(r"\??\") {
        let folder = plain_target(target);
        return if folder.starts_with(r"\\") {
            Drive::Network
        } else if split_root(PathStyle::Windows, &folder).is_some() {
            Drive::Folder(folder)
        } else {
            Drive::Unknown
        };
    }
    // A redirector writes the drive after a semicolon:
    // `\Device\LanmanRedirector\;Z:0…\host\share`.
    let Some(device) = strip_prefix_ignoring_case(target, r"\Device\") else {
        return Drive::Unknown;
    };
    let network = ["Mup", "LanmanRedirector", "WebDavRedirector", "DfsClient"]
        .iter()
        .any(|name| strip_prefix_ignoring_case(device, name).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\')));
    if network || device.contains(r"\;") {
        return Drive::Network;
    }
    let disk = ["HarddiskVolume", "CdRom", "Floppy"].iter().any(|name| {
        strip_prefix_ignoring_case(device, name)
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
    });
    if disk { Drive::Disk(target.to_owned()) } else { Drive::Unknown }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use super::*;

    /// What a tree holds at a path.
    #[derive(Debug, Clone)]
    enum Node {
        Dir,
        File,
        Link(&'static str),
        Unread,
        Other,
        Denied,
        Elsewhere(&'static str),
        Network,
    }

    /// A file system in memory: whole paths, roots included, to what is
    /// there, and every path it was asked to open.
    struct Tree {
        style: PathStyle,
        nodes: BTreeMap<String, Node>,
        opened: RefCell<Vec<String>>,
    }

    impl Tree {
        fn new(style: PathStyle, nodes: &[(&str, Node)]) -> Self {
            let nodes = nodes.iter().map(|(path, node)| ((*path).to_owned(), node.clone())).collect();
            Self { style, nodes, opened: RefCell::default() }
        }

        fn at(&self, path: &str) -> io::Result<&Node> {
            self.opened.borrow_mut().push(path.to_owned());
            match self.nodes.get(path) {
                Some(Node::Denied) => Err(io::ErrorKind::PermissionDenied.into()),
                Some(node) => Ok(node),
                None => Err(io::ErrorKind::NotFound.into()),
            }
        }

        fn go(&self, path: &str) -> Result<String, Stopped<&'static str>> {
            let check = |path: &str| if path.contains("bad") || path.starts_with(r"\\") { Err("refused") } else { Ok(()) };
            follow(self, self.style, path, check, || false).map(|followed| {
                assert_eq!(followed.file, followed.path, "the file read is the one named");
                followed.path
            })
        }
    }

    impl Places for Tree {
        type Dir = String;
        type File = String;
        type Open = String;

        fn root(&self, root: &str) -> io::Result<Root<String>> {
            Ok(match self.at(root)? {
                Node::Elsewhere(folder) => Root::Elsewhere((*folder).to_owned()),
                Node::Network => Root::Network,
                _ => Root::Dir(root.to_owned()),
            })
        }

        fn named(&self, dir: &String, name: &str) -> io::Result<Named<String, String>> {
            let at_root = split_root(self.style, dir).is_some_and(|(_, rest)| rest.is_empty());
            let path = if at_root { format!("{dir}{name}") } else { format!("{dir}{}{name}", separator(self.style)) };
            Ok(match self.at(&path)? {
                Node::Dir => Named::Dir(path),
                Node::File => Named::File(path),
                Node::Link(target) => Named::Link(Some((*target).to_owned())),
                Node::Unread => Named::Link(None),
                _ => Named::Other,
            })
        }

        fn read(&self, file: String) -> io::Result<String> {
            Ok(file)
        }
    }

    fn posix() -> Tree {
        Tree::new(
            PathStyle::Posix,
            &[
                ("/", Node::Dir),
                ("/p", Node::Dir),
                ("/p/a.png", Node::File),
                ("/p/sub", Node::Dir),
                ("/p/sub/b.png", Node::File),
                ("/p/to-a", Node::Link("a.png")),
                ("/p/to-to-a", Node::Link("./to-a")),
                ("/p/to-sub", Node::Link("/p/sub")),
                ("/p/sub/up", Node::Link("../a.png")),
                ("/p/above", Node::Link("../../../p/a.png")),
                ("/p/loop", Node::Link("loop2")),
                ("/p/loop2", Node::Link("loop")),
                ("/p/gone", Node::Link("nowhere")),
                ("/p/to-bad", Node::Link("/bad/x")),
                ("/p/unread", Node::Unread),
                ("/p/fifo", Node::Other),
                ("/p/closed", Node::Denied),
                ("/bad", Node::Dir),
                ("/bad/x", Node::File),
            ],
        )
    }

    #[test]
    fn a_path_leads_to_its_file_through_its_links() {
        let tree = posix();
        for (path, real) in [
            ("/p/a.png", "/p/a.png"),
            ("//p/./sub//b.png", "/p/sub/b.png"),
            ("/p/to-a", "/p/a.png"),
            ("/p/to-to-a", "/p/a.png"),
            ("/p/to-sub/b.png", "/p/sub/b.png"),
            // `..` leaves where a link led, not where it was written.
            ("/p/to-sub/../a.png", "/p/a.png"),
            ("/p/sub/up", "/p/a.png"),
            ("/p/above", "/p/a.png"),
            ("/../../p/a.png", "/p/a.png"),
        ] {
            assert_eq!(tree.go(path).as_deref(), Ok(real), "{path}");
        }
    }

    #[test]
    fn what_isnt_a_file_stops_the_path_and_says_why() {
        let tree = posix();
        for (path, why) in [
            ("/p/none.png", Stopped::Missing),
            ("/p/gone", Stopped::Missing),
            ("/none/a.png", Stopped::Missing),
            ("/", Stopped::NotAFile),
            ("/p", Stopped::NotAFile),
            ("/p/to-sub", Stopped::NotAFile),
            ("/p/a.png/b", Stopped::NotAFile),
            ("/p/a.png/..", Stopped::NotAFile),
            ("/p/fifo", Stopped::NotAFile),
            ("/p/closed", Stopped::Unreadable),
            ("/p/loop", Stopped::Unreadable),
            ("/p/unread", Stopped::Unreadable),
            ("p/a.png", Stopped::Unreadable),
        ] {
            assert_eq!(tree.go(path), Err(why), "{path}");
        }
        // A loop is given up after `MAX_LINKS`, each opened once.
        let tree = posix();
        assert!(tree.go("/p/loop").is_err());
        assert!(tree.opened.borrow().len() <= MAX_LINKS + 3, "{}", tree.opened.borrow().len());
    }

    /// The point of the walk: what the check refuses is never looked at.
    #[test]
    fn what_a_link_leads_to_is_judged_before_it_is_looked_at() {
        let tree = posix();
        assert_eq!(tree.go("/p/to-bad"), Err(Stopped::Refused("refused")));
        assert!(!tree.opened.borrow().iter().any(|path| path.contains("/bad")), "{:?}", tree.opened.borrow());
        // Judged with what is still ahead of it.
        let tree = Tree::new(
            PathStyle::Posix,
            &[("/", Node::Dir), ("/l", Node::Link("/q")), ("/q", Node::Dir), ("/q/bad", Node::File)],
        );
        assert_eq!(tree.go("/l/bad"), Err(Stopped::Refused("refused")));
        assert_eq!(*tree.opened.borrow(), ["/", "/l"]);
    }

    #[test]
    fn a_path_deeper_than_the_bound_and_one_out_of_time_are_given_up() {
        let deep: Vec<String> = (1..=MAX_DEPTH + 1).map(|depth| "/d".repeat(depth)).collect();
        let mut nodes = vec![("/", Node::Dir)];
        nodes.extend(deep.iter().map(|path| (path.as_str(), Node::Dir)));
        let file = |depth: usize| format!("{}/f", "/d".repeat(depth));
        let (at_bound, past) = (file(MAX_DEPTH), file(MAX_DEPTH + 1));
        nodes.extend([(at_bound.as_str(), Node::File), (past.as_str(), Node::File)]);
        let tree = Tree::new(PathStyle::Posix, &nodes);
        assert!(tree.go(&at_bound).is_ok());
        assert_eq!(tree.go(&past), Err(Stopped::Unreadable));

        let left = RefCell::new(2);
        let expired = || {
            *left.borrow_mut() -= 1;
            *left.borrow() < 0
        };
        let tree = posix();
        let followed = follow(&tree, PathStyle::Posix, "/p/sub/b.png", |_| Ok::<(), ()>(()), expired);
        assert!(matches!(followed, Err(Stopped::TooSlow)));
        assert_eq!(*tree.opened.borrow(), ["/", "/p", "/p/sub"]);
    }

    /// The Windows rules, on every platform.
    #[test]
    fn a_windows_path_follows_links_drives_and_nothing_to_a_network() {
        let tree = Tree::new(
            PathStyle::Windows,
            &[
                ("C:\\", Node::Dir),
                ("C:\\p", Node::Dir),
                ("C:\\p\\a.png", Node::File),
                ("C:\\p\\rel", Node::Link("..\\p\\a.png")),
                ("C:\\p\\rooted", Node::Link("\\p\\a.png")),
                ("C:\\p\\junction", Node::Link("D:\\q")),
                ("C:\\p\\share", Node::Link("\\\\host\\share\\a.png")),
                ("C:\\p\\mapped", Node::Link("Z:\\a.png")),
                ("C:\\p\\volume", Node::Link("\\??\\Volume{1}\\")),
                ("D:\\", Node::Dir),
                ("D:\\q", Node::Dir),
                ("D:\\q\\b.png", Node::File),
                ("D:\\q\\back", Node::Link("..\\q\\b.png")),
                ("S:\\", Node::Elsewhere("C:\\p")),
                ("T:\\", Node::Elsewhere("T:\\again")),
                ("Z:\\", Node::Network),
            ],
        );
        for (path, real) in [
            ("C:\\p\\a.png", "C:\\p\\a.png"),
            ("c:/p/a.png", "C:\\p\\a.png"),
            ("C:\\p\\rel", "C:\\p\\a.png"),
            ("C:\\p\\rooted", "C:\\p\\a.png"),
            ("C:\\p\\junction\\b.png", "D:\\q\\b.png"),
            ("C:\\p\\junction\\back", "D:\\q\\b.png"),
            ("S:\\a.png", "C:\\p\\a.png"),
        ] {
            assert_eq!(tree.go(path).as_deref(), Ok(real), "{path}");
        }
        tree.opened.borrow_mut().clear();
        assert_eq!(tree.go("C:\\p\\share"), Err(Stopped::Refused("refused")));
        assert_eq!(tree.go("Z:\\a.png"), Err(Stopped::Network { by_link: false }));
        assert_eq!(tree.go("C:\\p\\mapped"), Err(Stopped::Network { by_link: true }));
        assert_eq!(tree.go("T:\\a.png"), Err(Stopped::Unreadable), "a drive that stands for itself");
        assert!(!tree.opened.borrow().iter().any(|path| path.contains("host") || path.starts_with("Z:\\a")));
        // Never a root this walk starts from.
        for path in ["\\\\host\\share\\a", "\\\\?\\C:\\p", "\\p\\a.png", "C:p", "1:\\p", ""] {
            assert_eq!(tree.go(path), Err(Stopped::Unreadable), "{path}");
        }
    }

    /// A `REPARSE_DATA_BUFFER` of `tag` whose substitute name is `name`.
    fn buffer(tag: u32, name: &str) -> Vec<u8> {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut data = Vec::new();
        for part in [0, units.len() as u16, units.len() as u16, 0] {
            data.extend(part.to_le_bytes());
        }
        if tag == SYMLINK {
            data.extend(1u32.to_le_bytes());
        }
        data.extend(units);
        let mut buffer = tag.to_le_bytes().to_vec();
        buffer.extend((data.len() as u16).to_le_bytes());
        buffer.extend([0, 0]);
        buffer.extend(data);
        buffer
    }

    #[test]
    fn a_reparse_points_path_reads_as_a_program_writes_it() {
        for (kept, plain) in [
            (r"\??\C:\p\a.png", r"C:\p\a.png"),
            (r"\??\UNC\host\share\a.png", r"\\host\share\a.png"),
            (r"\??\unc\host\share", r"\\host\share"),
            (r"..\a.png", r"..\a.png"),
            (r"\p\a.png", r"\p\a.png"),
            (r"\??\Volume{12}\", r"\??\Volume{12}\"),
            (r"\??\GLOBALROOT\Device\Mup\host", r"\??\GLOBALROOT\Device\Mup\host"),
        ] {
            for tag in [SYMLINK, MOUNT_POINT] {
                assert_eq!(reparse_target(&buffer(tag, kept)).as_deref(), Some(plain));
            }
        }
        // Cut anywhere, with lengths that lie, or with half a character.
        let whole = buffer(SYMLINK, r"\??\C:\p");
        for len in 0..whole.len() {
            assert_eq!(reparse_target(&whole[..len]), None, "{len}");
        }
        let mut lying = whole.clone();
        lying[8..12].copy_from_slice(&[0xff, 0xff, 0xff, 0xff]);
        assert_eq!(reparse_target(&lying), None);
        let mut half = buffer(SYMLINK, "ab");
        let at = half.len() - 2;
        half[at..].copy_from_slice(&0xD800u16.to_le_bytes());
        assert_eq!(reparse_target(&half), None);
        assert_eq!(reparse_target(&buffer(SYMLINK, "")), None);
        assert_eq!(reparse_target(&buffer(0x8000_0013, "a")), None);
    }

    #[test]
    fn a_reparse_point_is_a_link_itself_or_nothing_to_open() {
        assert_eq!((reparse(MOUNT_POINT), reparse(SYMLINK)), (Reparse::Link, Reparse::Link));
        // OneDrive's, dedup and compression.
        for tag in [0x9000_001A, 0x9000_601A, 0x9000_F01A, 0x8000_0013, 0x8000_0017] {
            assert_eq!(reparse(tag), Reparse::Itself, "{tag:x}");
        }
        // WSL's link, socket, pipe and devices, an app's alias, unknown ones.
        for tag in [0xA000_001D, 0x8000_0023, 0x8000_0024, 0x8000_0025, 0x8000_0026, 0x8000_001B, 0xA000_0010, 0, 1] {
            assert_eq!(reparse(tag), Reparse::Other, "{tag:x}");
        }
    }

    #[test]
    fn a_drive_is_a_disk_a_folder_a_share_or_unknown() {
        let disk = r"\Device\HarddiskVolume3";
        assert_eq!(drive(disk), Drive::Disk(disk.into()));
        assert_eq!(drive(r"\Device\CdRom0"), Drive::Disk(r"\Device\CdRom0".into()));
        assert_eq!(drive(r"\??\C:\projects"), Drive::Folder(r"C:\projects".into()));
        for share in [
            r"\Device\LanmanRedirector\;Z:0000000000012345\host\share",
            r"\Device\Mup\;WebDavRedirector\;Y:\host\dav",
            r"\Device\Mup",
            r"\Device\mup\host\share",
            r"\Device\VBoxMiniRdr\;E:\VBoxSvr\share",
            r"\??\UNC\host\share",
        ] {
            assert_eq!(drive(share), Drive::Network, "{share}");
        }
        for unknown in [
            r"\Device\NamedPipe",
            r"\Device\HarddiskVolume",
            r"\Device\HarddiskVolume3\..\Mup",
            r"\Device\HarddiskVolume3x",
            r"\??\Volume{12}",
            r"\GLOBAL??\C:",
            "",
        ] {
            assert_eq!(drive(unknown), Drive::Unknown, "{unknown}");
        }
    }
}
