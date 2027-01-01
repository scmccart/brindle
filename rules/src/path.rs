//! Where a path is, by the names in it (OpenSpec change
//! `agents-permission-rules`, decision 4).
//!
//! **A symbolic link isn't seen.** Nothing here reads a disk: with `docs` a
//! link to `/etc`, `docs/passwd` counts as below the directory that `docs` is
//! in. The same goes for a mount, a Windows junction, and a drive that stands
//! for a folder. A person who allows by [`place`] allows what is behind the
//! links in the directory too.
//!
//! A path that a program might take for another place than its names say is
//! [`Place::Doubtful`], and so is one that isn't written plainly.

/// How paths are written on the session's host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    Unix,
    Windows,
    /// A command of a Windows host's Git Bash, where `/c/a` is `C:\a` too.
    GitBash,
}

impl Style {
    /// By the session's directory.
    pub(crate) fn of(cwd: &str) -> Style {
        if cwd.starts_with('/') { Style::Unix } else { Style::Windows }
    }
}

/// Whether a session in `cwd` is on a Windows host. Everything that is read
/// more widely there rests on this, so a directory that isn't plainly a
/// Windows one is none.
pub(crate) fn is_on_windows(cwd: &str) -> bool {
    Style::of(cwd) == Style::Windows && whole(cwd, Style::Windows).is_some()
}

/// Where a path is, seen from a directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// The directory itself.
    Same,
    /// Below it, with no hidden name on the way.
    Below,
    /// Below it, by a name that starts with a dot. `.git/hooks`, `.github`,
    /// `.claude`, `.envrc`, and `.vscode` decide what runs later.
    Hidden,
    /// Somewhere else, and not around it.
    Elsewhere,
    /// Its names don't settle it, or the directory is below it.
    Doubtful,
}

/// What a whole path starts with.
#[derive(Clone, Copy, Debug)]
enum Root<'p> {
    Unix,
    Drive(char),
    Share { server: &'p str, share: &'p str },
}

/// A whole path of plain names.
#[derive(Clone, Debug)]
struct Whole<'p> {
    root: Root<'p>,
    names: Vec<&'p str>,
}

/// Where `path` is, seen from `directory`, in a session that runs in `cwd`.
/// A relative path is in `cwd`; the directory is a whole one. Links aren't
/// followed (see the module).
pub(crate) fn place(path: &str, directory: &str, cwd: &str) -> Place {
    let style = Style::of(cwd);
    let (Some(cwd), Some(directory)) = (whole(cwd, style), whole(directory, style)) else {
        return Place::Doubtful;
    };
    match whole(path, style).or_else(|| below(path, cwd, style)) {
        Some(path) => seen_from(&path, &directory, style),
        None => Place::Doubtful,
    }
}

/// Whether `path` says by itself where it is, in a session that runs in `cwd`.
pub(crate) fn is_whole(path: &str, cwd: &str) -> bool {
    whole(path, Style::of(cwd)).is_some()
}

/// Whether two paths are plainly one, each from `cwd` when it is relative.
pub(crate) fn is_same(left: &str, right: &str, cwd: &str) -> bool {
    let style = Style::of(cwd);
    let found = |path| whole(path, style).or_else(|| below(path, whole(cwd, style)?, style));
    match (found(left), found(right)) {
        (Some(left), Some(right)) => seen_from(&left, &right, style) == Place::Same,
        (None, _) | (_, None) => false,
    }
}

/// Where the whole path `path` is, seen from `directory`.
fn whole_from(path: &str, directory: &str, style: Style) -> Place {
    match (whole(path, style), whole(directory, style)) {
        (Some(path), Some(directory)) => seen_from(&path, &directory, style),
        (None, _) | (_, None) => Place::Doubtful,
    }
}

/// Whether the whole paths `left` and `right` are plainly one place on a
/// drive. Neither is so for a path with no drive.
pub(crate) fn is_one_on_a_drive(left: &str, right: &str, style: Style) -> bool {
    match (whole(left, style), whole(right, style)) {
        (Some(left @ Whole { root: Root::Drive(_), .. }), Some(right)) => seen_from(&left, &right, style) == Place::Same,
        (Some(_), _) | (None, _) => false,
    }
}

/// Whether a command that runs in `directory` runs in the session's directory
/// `cwd` or below it. A relative one is in doubt: it may start from another.
pub(crate) fn is_at_or_below(directory: &str, cwd: &str, style: Style) -> bool {
    matches!(whole_from(directory, cwd, style), Place::Same | Place::Below | Place::Hidden)
}

/// Whether the whole path `directory` is the directory `of`, or below it with
/// no hidden name on the way.
pub(crate) fn is_openly_in(directory: &str, of: &str, style: Style) -> bool {
    matches!(whole_from(directory, of, style), Place::Same | Place::Below)
}

/// Whether the whole path `directory` is plainly the directory `of`.
pub(crate) fn is_at(directory: &str, of: &str, style: Style) -> bool {
    whole_from(directory, of, style) == Place::Same
}

fn divides(c: char, style: Style) -> bool {
    match style {
        // On Linux a `\` is a part of a name.
        Style::Unix => c == '/',
        Style::Windows | Style::GitBash => c == '/' || c == '\\',
    }
}

/// The directory `path` as rules see it: with one divider where several stand
/// side by side, and with none at its end, so that a rule that compares it
/// finds it however it was written. A root keeps its own, and a share's name
/// its first two. Nothing else is changed: `.` and `..`, the letters, and which
/// divider it is stay as they are.
pub(crate) fn plain(path: &str, style: Style) -> String {
    let divider = |c: char| divides(c, style);
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        let is_shares = style != Style::Unix && out.len() == 1;
        if !divider(c) || !out.ends_with(divider) || is_shares {
            out.push(c);
        }
    }
    let is_root = |path: &str| {
        let before = path.trim_end_matches(divider);
        before.is_empty() || style != Style::Unix && before.len() == 2 && before.ends_with(':')
    };
    if out.ends_with(divider) && !is_root(&out) {
        out.pop();
    }
    out
}

/// The drive and the names of Git Bash's `/x/NAME`. `/c` alone is a switch of
/// many programs, and with a `\` anywhere in it, MSYS2 takes the path for one
/// on the current drive.
fn of_git_bash(path: &str) -> Option<(char, &str)> {
    let mut chars = path.strip_prefix('/')?.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?;
    let names = chars.as_str().strip_prefix('/')?;
    (!path.contains('\\') && names.contains(|c| c != '/')).then_some((letter, names))
}

/// `path` with its root, or `None` when it has none, or isn't plain.
fn whole(path: &str, style: Style) -> Option<Whole<'_>> {
    if path.trim() != path {
        return None;
    }
    let divider = |c: char| divides(c, style);
    match style {
        Style::Unix => {
            let rest = path.strip_prefix('/')?;
            // What `//` at the start means is each system's own.
            (!rest.starts_with('/')).then_some(())?;
            Some(Whole { root: Root::Unix, names: names(rest, style)? })
        }
        Style::Windows | Style::GitBash => {
            if let (Style::GitBash, Some((letter, rest))) = (style, of_git_bash(path)) {
                return Some(Whole { root: Root::Drive(letter.to_ascii_uppercase()), names: names(rest, style)? });
            }
            if let Some(rest) = path.strip_prefix(divider).and_then(|rest| rest.strip_prefix(divider)) {
                // `\\?\` and `\\.\` have names that aren't plain here.
                let mut parts = rest.splitn(3, divider);
                let (server, share) = (parts.next()?, parts.next()?);
                if !is_plain(server, style) || !is_plain(share, style) {
                    return None;
                }
                return Some(Whole { root: Root::Share { server, share }, names: names(parts.next().unwrap_or(""), style)? });
            }
            let mut chars = path.chars();
            let letter = chars.next().filter(char::is_ascii_alphabetic)?;
            // `C:name` starts from wherever that drive is.
            (chars.next() == Some(':') && chars.next().is_some_and(divider)).then_some(())?;
            Some(Whole { root: Root::Drive(letter.to_ascii_uppercase()), names: names(chars.as_str(), style)? })
        }
    }
}

/// The relative `path` in `cwd`, or `None` when it isn't plainly one.
fn below<'p>(path: &'p str, mut cwd: Whole<'p>, style: Style) -> Option<Whole<'p>> {
    // A program may take these for a home, a variable, a URL, or a path of the
    // other style, which would each be somewhere else.
    let other = path.starts_with(['~', '$', '%']) || path.contains(':') || (style == Style::Unix && path.contains('\\'));
    if path.is_empty() || path.trim() != path || other || path.starts_with(|c| divides(c, style)) {
        return None;
    }
    cwd.names.extend(names(path, style)?);
    Some(cwd)
}

/// The names in `path`, when all of them are plain.
fn names(path: &str, style: Style) -> Option<Vec<&str>> {
    path.split(|c| divides(c, style)).filter(|name| !name.is_empty()).map(|name| is_plain(name, style).then_some(name)).collect()
}

/// Whether `name` stands for itself: `a/..` isn't where it was when `a` is a
/// link, and Windows reads some names as others.
fn is_plain(name: &str, style: Style) -> bool {
    let anywhere = !matches!(name, "" | "." | "..") && !name.contains(char::is_control);
    anywhere
        && match style {
            Style::Unix => true,
            Style::Windows | Style::GitBash => {
                // `:` starts a stream, and the others are wildcards or in no
                // name. A dot or a space at the end is dropped.
                let read_as_written = !name.contains([':', '<', '>', '"', '|', '?', '*']) && !name.ends_with(['.', ' ']);
                read_as_written && !is_short(name) && !is_device(name)
            }
        }
}

/// Whether `name` may be Windows' short form of another, as `PROGRA~1` is.
fn is_short(name: &str) -> bool {
    name.split('~').skip(1).any(|after| after.starts_with(|c: char| c.is_ascii_digit()))
}

/// Whether Windows takes `name` for a device, whatever comes after a dot.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_ascii_lowercase();
    let numbered = stem.strip_prefix("com").or_else(|| stem.strip_prefix("lpt"));
    matches!(stem.as_str(), "con" | "prn" | "aux" | "nul" | "conin$" | "conout$")
        || numbered.is_some_and(|number| {
            let mut chars = number.chars();
            matches!((chars.next(), chars.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
        })
}

/// Whether two names are one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alike {
    Yes,
    No,
    /// They differ by the case of letters outside ASCII, which Windows and
    /// Unicode pair in ways of their own.
    Perhaps,
}

fn alike(left: &str, right: &str, style: Style) -> Alike {
    let small = |name: &str| name.chars().flat_map(char::to_lowercase).collect::<String>();
    match style {
        Style::Unix if left == right => Alike::Yes,
        Style::Unix => Alike::No,
        Style::Windows | Style::GitBash if left.eq_ignore_ascii_case(right) => Alike::Yes,
        Style::Windows | Style::GitBash if small(left) == small(right) => Alike::Perhaps,
        Style::Windows | Style::GitBash => Alike::No,
    }
}

fn seen_from(path: &Whole<'_>, directory: &Whole<'_>, style: Style) -> Place {
    match (path.root, directory.root) {
        (Root::Unix, Root::Unix) => {}
        (Root::Drive(left), Root::Drive(right)) if left == right => {}
        (Root::Drive(_), Root::Drive(_)) => return Place::Elsewhere,
        (Root::Share { server: a, share: b }, Root::Share { server: c, share: d })
            if alike(a, c, style) == Alike::Yes && alike(b, d, style) == Alike::Yes => {}
        // One machine has many names, and a share may be a drive of this one.
        (Root::Unix | Root::Drive(_) | Root::Share { .. }, _) => return Place::Doubtful,
    }
    for (name, wanted) in path.names.iter().zip(&directory.names) {
        match alike(name, wanted, style) {
            Alike::Yes => {}
            Alike::No => return Place::Elsewhere,
            Alike::Perhaps => return Place::Doubtful,
        }
    }
    match path.names.get(directory.names.len()..) {
        // The directory is below it, so what is done to it may be done to all.
        None => Place::Doubtful,
        Some([]) => Place::Same,
        Some(below) if below.iter().any(|name| name.starts_with('.')) => Place::Hidden,
        Some(_) => Place::Below,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_is_plain_with_one_divider_and_none_at_its_end() {
        for (style, path, wanted) in [
            (Style::Unix, "/w/secret", "/w/secret"),
            (Style::Unix, "/w/secret/", "/w/secret"),
            (Style::Unix, "/w//secret///", "/w/secret"),
            (Style::Unix, "//w/secret", "/w/secret"),
            (Style::Unix, "/", "/"),
            (Style::Unix, "//", "/"),
            (Style::Unix, "a/", "a"),
            (Style::Unix, "", ""),
            // What isn't about dividers stays, and a `\` is a part of a name.
            (Style::Unix, "/w/./a/../b/", "/w/./a/../b"),
            (Style::Unix, "/w/a\\\\b\\", "/w/a\\\\b\\"),
            (Style::Windows, "C:\\w\\secret\\", "C:\\w\\secret"),
            (Style::Windows, "C:\\w\\\\/secret/\\", "C:\\w\\secret"),
            (Style::Windows, "C:/w//secret/", "C:/w/secret"),
            (Style::Windows, "C:\\", "C:\\"),
            (Style::Windows, "C://", "C:/"),
            (Style::Windows, "\\\\server\\\\share\\", "\\\\server\\share"),
            (Style::Windows, "\\\\\\server", "\\\\server"),
            (Style::GitBash, "/c/w//secret/", "/c/w/secret"),
            (Style::GitBash, "//server/share/", "//server/share"),
        ] {
            assert_eq!(plain(path, style), wanted, "{path:?} for {style:?}");
        }
    }

    #[track_caller]
    fn all_are(wanted: Place, directory: &str, cwd: &str, paths: &[&str]) {
        for path in paths {
            assert_eq!(place(path, directory, cwd), wanted, "{path:?} seen from {directory:?} in {cwd:?}");
        }
    }

    #[test]
    fn unix_paths_are_placed_by_their_names() {
        let (w, src) = ("/w", "/w/src");
        all_are(Place::Below, w, w, &["/w/a", "/w/a/b.rs", "/w//a", "/w/a/", "a", "a/b", "/w/a b", "/w/a~", "/w/~", "/w/a\\b", "/w/é", "/w/a:b"]);
        all_are(Place::Same, w, w, &["/w", "/w/"]);
        all_are(Place::Hidden, w, w, &["/w/.git/hooks/pre-commit", "/w/a/.envrc", ".github/a.yml", "/w/...", "/w/.a"]);
        all_are(Place::Elsewhere, w, w, &["/w2", "/w2/a", "/W/a", "/etc/hosts", "/wa", "/v/w/a"]);
        all_are(Place::Doubtful, w, w, &[
            "", " ", "/", "..", ".", "./a", "../w/a", "/w/../etc/hosts", "/w/a/..", "/w/./a", "a/../../etc", "//w/a", "~", "~/a", "~user/a",
            "$HOME/a", "%TEMP%/a", "file:///etc/passwd", "C:/a", "C:\\a", "a\\b", " /etc/passwd", "/w/a ", "/w/a\n", "/w/a\0b", "\u{a0}/etc",
        ]);
        // A relative path is in the session's directory, whichever is asked
        // about.
        all_are(Place::Below, src, w, &["src/a", "/w/src/a"]);
        all_are(Place::Same, src, w, &["src", "/w/src"]);
        all_are(Place::Elsewhere, src, w, &["a", "/w/a", "/w/src2/a"]);
        all_are(Place::Doubtful, src, w, &["/w", "/", "/w/a/../src/a"]);
        all_are(Place::Below, "/", w, &["/etc", "a"]);
        // Only what is below the directory is looked at for a dot.
        all_are(Place::Below, "/home/u/.config/x", "/home/u/.config/x", &["/home/u/.config/x/a", "a"]);
        all_are(Place::Below, "/w/.github", w, &["/w/.github/a.yml", ".github/a.yml"]);
    }

    #[test]
    fn windows_paths_are_placed_by_their_names() {
        let w = "C:\\w";
        all_are(Place::Below, w, w, &["C:\\w\\a", "c:/W/src/a.rs", "C:\\W/A", "C:\\w\\\\a", "a", "a\\b", "a/b", "C:\\w\\a~", "C:\\w\\a~b", "C:\\w\\é", "C:\\w\\common\\console.rs"]);
        all_are(Place::Same, w, w, &["C:\\w", "c:/w/"]);
        all_are(Place::Hidden, w, w, &["C:\\w\\.git\\config", ".vscode/tasks.json"]);
        all_are(Place::Elsewhere, w, w, &["C:\\w2\\a", "D:\\w\\a", "C:\\Windows"]);
        all_are(Place::Doubtful, w, w, &[
            // Streams, devices, and long paths.
            "C:\\w\\a.txt:hidden", "C:\\w\\a::$DATA", "\\\\?\\C:\\w\\a", "\\\\.\\C:\\w\\a", "//?/C:/w/a", "\\??\\C:\\w\\a", "C:\\w\\NUL", "C:\\w\\con.txt", "C:\\w\\Com1",
            "C:\\w\\LPT\u{b9}",
            // Another start than it seems.
            "C:a", "C:", "\\w\\a", "/w/a", "/c/w/a", "~\\a", "%TEMP%\\a", "$env:TEMP\\a", "", "C:\\", "..\\a", "C:\\w\\..\\a", "C:\\w\\.\\a",
            // Names that Windows reads as others.
            "C:\\w\\PROGRA~1\\a", "C:\\w\\a.", "C:\\w\\a \\b", "C:\\w\\...\\a", "C:\\w\\.. \\a", "C:\\w\\*", "C:\\w\\a?",
            // Shares, one of which may be this drive.
            "\\\\server\\share\\a", "\\\\localhost\\C$\\w\\a", "\\\\server",
        ]);
        all_are(Place::Below, "\\\\server\\share\\w", "\\\\server\\share\\w", &["\\\\SERVER\\share\\w\\a", "//server/share/w/a", "a"]);
        all_are(Place::Elsewhere, "\\\\server\\share\\w", "\\\\server\\share\\w", &["\\\\server\\share\\v"]);
        all_are(Place::Doubtful, "\\\\server\\share\\w", "\\\\server\\share\\w", &["\\\\server\\other\\w\\a", "\\\\10.0.0.1\\share\\w\\a", "C:\\w\\a"]);
        // Letters outside ASCII are one only when they are written the same.
        all_are(Place::Below, "C:\\Ärger", w, &["C:\\Ärger\\a", "c:\\ÄrGER\\a"]);
        all_are(Place::Doubtful, "C:\\Ärger", w, &["C:\\ärger\\a", "C:\\ÄRGER\\..\\a"]);
    }

    /// Where a program ends up that takes a path's names one by one, `.` and
    /// `..` among them, starting in `/w`.
    fn resolved(path: &str) -> Vec<&str> {
        let mut names = if path.starts_with('/') { Vec::new() } else { vec!["w"] };
        for name in path.split('/') {
            match name {
                "" | "." => {}
                ".." => drop(names.pop()),
                name => names.push(name),
            }
        }
        names
    }

    /// A path that is found to be below the directory, or elsewhere, is there
    /// for a program that reads it in the plainest way too.
    #[test]
    fn a_random_path_is_where_its_names_lead() {
        const PIECES: [&str; 12] = ["/", "/", "/w", "w", "/src", "src", "..", "/..", ".", "a", " ", "/.a"];
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut below = 0;
        for _ in 0..50_000 {
            let mut path = String::new();
            for _ in 0..6 {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                path.push_str(PIECES[(state >> 16) as usize % PIECES.len()]);
            }
            let names = resolved(&path);
            match place(&path, "/w/src", "/w") {
                Place::Below => {
                    below += 1;
                    assert!(names.len() > 2 && names[..2] == ["w", "src"], "{path:?}");
                    assert!(!names[2..].iter().any(|name| name.starts_with('.')), "{path:?}");
                }
                Place::Elsewhere => {
                    let around = names.iter().zip(["w", "src"]).all(|(name, wanted)| *name == wanted);
                    assert!(!around, "{path:?}");
                }
                Place::Same => assert_eq!(names, ["w", "src"], "{path:?}"),
                Place::Hidden | Place::Doubtful => {}
            }
        }
        assert!(below > 100, "{below} below");
    }

    /// A directory that isn't whole and plain settles nothing.
    #[test]
    fn a_directory_in_doubt_leaves_every_path_in_doubt() {
        for directory in ["", "src", "~", "/w/..", "/w/.", " /w", "C:\\w"] {
            all_are(Place::Doubtful, directory, "/w", &["/w/a", "a", "/etc/hosts"]);
        }
        for cwd in ["", "w", "w/a", "C:w", "\\w"] {
            all_are(Place::Doubtful, "C:\\w", cwd, &["C:\\w\\a", "a"]);
        }
        all_are(Place::Doubtful, "/w", "C:\\w", &["/w/a", "C:\\w\\a", "a"]);
    }

    #[test]
    fn a_directory_is_at_or_below_the_sessions_by_its_names() {
        for (directory, cwd) in [
            ("/w", "/w"),
            ("/w/", "/w"),
            ("/w", "/w/"),
            ("/w/a/b", "/w"),
            ("/w//a", "/w"),
            ("/w/.git", "/w"),
            ("/a", "/"),
            ("/", "/"),
            ("C:\\w", "C:\\w"),
            ("C:\\w\\a", "C:\\w"),
            ("C:\\w/a", "C:\\w\\"),
            ("c:/W/a", "C:\\w"),
            ("C:\\a", "C:\\"),
        ] {
            assert!(is_at_or_below(directory, cwd, Style::of(cwd)), "{directory} in {cwd}");
        }
        for (directory, cwd) in [
            ("", "/w"),
            ("/", "/w"),
            ("/w", ""),
            ("/w2", "/w"),
            ("/w\\a", "/w"),
            ("/w/..", "/w"),
            ("/w/a/../../etc", "/w"),
            ("/w/./a", "/w"),
            ("/W", "/w"),
            ("a", "/w"),
            ("~", "/w"),
            ("..", "/"),
            ("/tmp/x", "/w"),
            ("C:\\w2", "C:\\w"),
            ("C:\\w\\..", "C:\\w"),
            ("C:\\w\\.. ", "C:\\w"),
            ("C:\\w\\a:b", "C:\\w"),
            ("C:\\w\\PROGRA~1", "C:\\w"),
            ("D:\\w", "C:\\w"),
        ] {
            assert!(!is_at_or_below(directory, cwd, Style::of(cwd)), "{directory} in {cwd}");
        }
    }

    #[test]
    fn a_directory_is_openly_in_another_without_a_hidden_name() {
        for (directory, of, style) in [
            ("/w", "/w", Style::Unix),
            ("/w/a", "/w", Style::Unix),
            ("/w/.claude/trees/a/src", "/w/.claude/trees/a", Style::Unix),
            ("c:/W/a", "C:\\w", Style::Windows),
            ("/c/w/a", "C:\\w", Style::GitBash),
            ("/C/W", "C:\\w", Style::GitBash),
            ("C:/w/a", "C:\\w", Style::GitBash),
        ] {
            assert!(is_openly_in(directory, of, style), "{directory} in {of}");
        }
        for (directory, of, style) in [
            ("/w/.git", "/w", Style::Unix),
            ("/w/.claude/trees/a", "/w", Style::Unix),
            ("/", "/w", Style::Unix),
            ("a", "/w", Style::Unix),
            ("/c/w", "C:\\w", Style::Unix),
            ("/c/w", "C:\\w", Style::Windows),
            ("C:\\w\\.git", "C:\\w", Style::Windows),
            ("/c/w/.git", "C:\\w", Style::GitBash),
            ("/d/w", "C:\\w", Style::GitBash),
        ] {
            assert!(!is_openly_in(directory, of, style), "{directory} in {of}");
        }
        assert!(is_at("/w/", "/w", Style::Unix) && !is_at("/w/a", "/w", Style::Unix) && !is_at("w", "w", Style::Unix));
    }

    /// Decision 4's table of `agents-rules-joined-commands`.
    #[test]
    fn a_path_of_git_bash_is_on_its_drive_only_there() {
        let one = |path, style| is_one_on_a_drive(path, "C:\\a\\b", style);
        for path in ["C:\\a\\b", "C:/a/b", "c:\\A\\b", "C:/a//b/"] {
            assert!(one(path, Style::Windows) && one(path, Style::GitBash) && !one(path, Style::Unix), "{path}");
        }
        for path in ["/c/a/b", "/C/a/b", "/c//a/b/"] {
            assert!(one(path, Style::GitBash) && !one(path, Style::Windows) && !one(path, Style::Unix), "{path}");
        }
        for path in [
            "/mnt/c/a/b", "/tmp/a/b", "/usr/a/b", "/c", "/c/", "/c//", "/c\\a\\b", "/c/a\\b", "\\c\\a\\b", "/d/a/b", "/cc/a/b", "//c/a/b",
            "/c/a/../a/b", "/c/a/b.", "/c/a/b:x", "/c/PROGRA~1", "/1/a/b", "c/a/b", "C:a/b", "\\a\\b", "\\\\?\\C:\\a\\b", " /c/a/b",
        ] {
            for style in [Style::Unix, Style::Windows, Style::GitBash] {
                assert!(!one(path, style), "{path} {style:?}");
            }
        }
        // What has no drive is no one's double here.
        assert!(!is_one_on_a_drive("/a/b", "/a/b", Style::Unix) && !is_one_on_a_drive("\\\\s\\t\\a", "\\\\s\\t\\a", Style::Windows));
        // A request for files names no shell.
        all_are(Place::Doubtful, "C:\\w", "C:\\w", &["/c/w/a", "/c/w"]);
    }
}
