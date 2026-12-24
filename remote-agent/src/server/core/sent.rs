//! What the core decides of the files an agent sends (OpenSpec change
//! `agents-mcp-server`, design decision 10): where a path the agent gave
//! is, which paths are refused by their text alone, what a file that was
//! looked at becomes in the entry, and what the agent is told of it. A file
//! that is there is copied, and what became of that is said too, with
//! whether it is a picture (`agents-sent-files`, decisions 1, 3 and 6).
//!
//! The paths are hostile. [`refusal`] judges one before anything looks at
//! it, and is given to `follow_links` as the check of what each link leads
//! to, so a link is a way to nothing that its target's own path isn't.
//!
//! **The person and the agent are told different things.** The entry says
//! why a file can't be shown. The agent gets [`FileAnswer::NotFound`] for
//! every reason but its own path's text (it names another computer, or
//! holds a hidden character), since any other would tell it something of a
//! file that its sandbox may hide.
//!
//! Pure (`fcis` R1–R3): the style, the home directory and the
//! conversation's directory come as values, either platform's paths on any
//! platform. The worker that looks is `sent_files.rs`'s.

use std::time::{SystemTime, UNIX_EPOCH};

use brindle_remote_protocol::tools::FileAnswer;
use brindle_transcript::{
    MAX_PATH, NotKept, NotShown, Original, Picture, SentCopy, SentFile, SentId, SentPath, SentState, StoreName,
    image_size, image_type, path_refusal, plain_path,
};

use crate::server::platform::PathStyle;
use crate::server::platform::follow::Stopped;

/// Where an agent's paths are read: how its host writes them, its home
/// directory, and the directory its conversation works in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place<'a> {
    pub style: PathStyle,
    pub home: Option<&'a str>,
    pub cwd: &'a str,
}

/// One file of a send, to be looked at: `Ok` the whole path to follow, or
/// why its text alone refuses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub file: SentPath,
    pub at: Result<String, NotShown>,
}

/// What there is to look at for the paths `given`, in their order.
pub fn plan<T: AsRef<str>>(given: &[T], place: Place<'_>) -> Vec<Look> {
    given
        .iter()
        .map(|path| Look { file: SentPath::new(path.as_ref()), at: resolve(path.as_ref(), place) })
        .collect()
}

/// [`plan`] for the paths an entry kept of a replayed call. The entry holds
/// U+FFFD in the place of a character that misleads, so a path with one
/// isn't the path the agent gave, and is refused as that one was.
pub fn plan_again<T: AsRef<str>>(kept: &[T], place: Place<'_>) -> Vec<Look> {
    let mut looks = plan(kept, place);
    for look in looks.iter_mut().filter(|look| look.file.path.contains('\u{fffd}')) {
        look.at = Err(NotShown::Hidden);
    }
    looks
}

/// A file as the handle opened on it says it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    /// Its path with no link in it.
    pub path: String,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
}

/// What a file's first bytes say it is. A name or an extension never does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contents {
    Picture(Picture),
    /// An image that isn't drawn, and why.
    Image(Undrawn),
    /// Anything else, an SVG among it, or a file nothing was read of.
    File,
}

/// Why an image isn't drawn, whatever becomes of its copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Undrawn {
    TooManyPixels,
    /// Its header doesn't say its dimensions, or says that it has none.
    NoSize,
}

/// What a file that starts with `head` is: at most
/// [`PICTURE_HEAD`](brindle_transcript::PICTURE_HEAD) bytes of it, which are
/// anyone's.
pub fn contents(head: &[u8]) -> Contents {
    let Some(kind) = image_type(head) else {
        return Contents::File;
    };
    match image_size(head) {
        None => Contents::Image(Undrawn::NoSize),
        Some((width, height)) => match Picture::new(kind, width, height) {
            Some(picture) => Contents::Picture(picture),
            None => Contents::Image(Undrawn::TooManyPixels),
        },
    }
}

/// `file`, which is there, with what became of its copy: kept under a name
/// in a store, or why not. The agent is told that an image isn't a picture,
/// and why, so that it can send another; any other file is a link anyway.
pub fn copied(file: SentFile, contents: Contents, copy: Result<(StoreName, SentId), NotKept>) -> (SentFile, FileAnswer) {
    let told = match (contents, &copy) {
        (Contents::File, _) | (Contents::Picture(_), Ok(_)) => FileAnswer::Shown,
        (Contents::Picture(_) | Contents::Image(_), Err(NotKept::TooLarge)) => FileAnswer::LinkTooLarge,
        (Contents::Image(Undrawn::TooManyPixels), _) => FileAnswer::LinkPixels,
        (Contents::Image(Undrawn::NoSize), _) => FileAnswer::LinkNoSize,
        (Contents::Picture(_), Err(NotKept::NoRoom)) => FileAnswer::LinkNoRoom,
        (Contents::Picture(_), Err(NotKept::TooSlow)) => FileAnswer::LinkTooSlow,
        (Contents::Picture(_), Err(NotKept::Failed | NotKept::Gone)) => FileAnswer::LinkFailed,
    };
    let picture = match contents {
        Contents::Picture(picture) => Some(picture),
        Contents::Image(_) | Contents::File => None,
    };
    let copy = match copy {
        Ok((store, id)) => SentCopy::Kept { store, id, picture },
        Err(why) => SentCopy::NotKept { why },
    };
    let SentFile { name, path, state } = file;
    let state = match state {
        SentState::There { original, .. } => SentState::There { original, copy },
        SentState::NotShown { why } => SentState::NotShown { why },
    };
    (SentFile { name, path, state }, told)
}

/// What `look` became, `seen` being what following its path came to: the
/// entry's file, not copied yet, and what the agent is told of it. `seen`
/// isn't asked for a path refused by its text.
pub fn looked(look: Look, seen: impl FnOnce(&str) -> Result<Seen, Stopped<NotShown>>) -> (SentFile, FileAnswer) {
    let Look { file, at } = look;
    let path = match at {
        Ok(path) => path,
        Err(why) => return not_shown(file, why, told_of_text(why)),
    };
    match seen(&path) {
        Ok(Seen { path, bytes, modified }) => {
            let original = Original {
                path: plain_path(&path).then_some(path),
                bytes,
                modified: modified.and_then(nanoseconds),
            };
            let copy = SentCopy::NotKept { why: NotKept::TooSlow };
            (SentFile::new(file, SentState::There { original, copy }), FileAnswer::Shown)
        }
        Err(stopped) => {
            let (why, told) = match stopped {
                // What a link led to: only the person learns of it.
                Stopped::Refused(why) => (why, FileAnswer::NotFound),
                Stopped::Missing => (NotShown::Missing, FileAnswer::NotFound),
                Stopped::NotAFile => (NotShown::NotAFile, FileAnswer::NotFound),
                Stopped::Unreadable => (NotShown::Unreadable, FileAnswer::NotFound),
                Stopped::Network { by_link: true } => (NotShown::Network, FileAnswer::NotFound),
                Stopped::Network { by_link: false } => (NotShown::Network, FileAnswer::Network),
                Stopped::TooSlow => (NotShown::TooSlow, FileAnswer::TooSlow),
            };
            not_shown(file, why, told)
        }
    }
}

fn not_shown(file: SentPath, why: NotShown, told: FileAnswer) -> (SentFile, FileAnswer) {
    (SentFile::new(file, SentState::NotShown { why }), told)
}

/// What the agent is told of a path whose text alone was refused for `why`.
fn told_of_text(why: NotShown) -> FileAnswer {
    match why {
        NotShown::Network => FileAnswer::Network,
        NotShown::Hidden => FileAnswer::Hidden,
        NotShown::Missing | NotShown::NotAFile | NotShown::Unreadable | NotShown::TooSlow => FileAnswer::NotFound,
    }
}

/// `time` in nanoseconds since 1970, before it included; none past what
/// 64 bits hold (the year 2262).
fn nanoseconds(time: SystemTime) -> Option<i64> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_nanos()).ok(),
        Err(before) => i64::try_from(before.duration().as_nanos()).ok().map(|before| -before),
    }
}

/// The whole path `given` names in `place`: a leading `~` is the agent's
/// home, `~name` only a name, and anything relative is in the
/// conversation's directory. Refused as [`refusal`] says, and when it has
/// no meaning there: `~` with no home known, or a drive with no directory
/// (`C:a.png`), whose own the core can't know.
fn resolve(given: &str, place: Place<'_>) -> Result<String, NotShown> {
    let Place { style, home, cwd } = place;
    if let Some(why) = path_refusal(given) {
        return Err(why);
    }
    // Before anything is joined to it: `\\host` starts no relative path.
    foreign(style, given)?;
    let whole = if let Some(rest) = given.strip_prefix('~').filter(|rest| rest.is_empty() || starts_apart(style, rest)) {
        format!("{}{rest}", home.ok_or(NotShown::Missing)?)
    } else if is_whole(style, given) {
        given.to_owned()
    } else {
        match style {
            PathStyle::Windows if starts_apart(style, given) => {
                // On the drive the conversation's directory is on.
                foreign(style, cwd)?;
                format!("{}{given}", cwd.get(..2).ok_or(NotShown::Missing)?)
            }
            PathStyle::Windows if drive(given).is_some() => return Err(NotShown::Missing),
            PathStyle::Posix | PathStyle::Windows => format!("{cwd}{}{given}", separator(style)),
        }
    };
    let whole = match style {
        // A link's `..` leaves where the link led, which only following it
        // tells.
        PathStyle::Posix => whole,
        // Windows takes `..` off a path's text before it looks at it.
        PathStyle::Windows => flattened(&whole)?,
    };
    refusal(style, &whole)?;
    Ok(whole)
}

/// Whether the whole path `path`, an agent's or what a link leads to, is
/// refused by its text alone, and why.
///
/// - Text that an entry would replace, or over [`MAX_PATH`].
/// - On Linux, `/proc`, whose `self` would be the server and not the agent,
///   and `/sys`. (`follow_links` refuses them however they are reached.)
/// - On Windows, all but a drive's path; an alternate data stream; a device
///   name; and a name that ends in a dot or a space, or holds a character no
///   file's can.
pub fn refusal(style: PathStyle, path: &str) -> Result<(), NotShown> {
    if let Some(why) = path_refusal(path) {
        return Err(why);
    }
    foreign(style, path)?;
    if !is_whole(style, path) {
        return Err(NotShown::Missing);
    }
    match style {
        PathStyle::Posix => match path.split('/').find(|name| !name.is_empty() && *name != ".") {
            Some("proc" | "sys") => Err(NotShown::NotAFile),
            Some(_) | None => Ok(()),
        },
        PathStyle::Windows => path[2..].split(['/', '\\']).try_for_each(windows_name),
    }
}

/// Refuses what isn't on a drive of this computer by how it starts: a
/// network path, or on Windows a device's (`\\?\`, `\\.\`, `\??\`).
fn foreign(style: PathStyle, path: &str) -> Result<(), NotShown> {
    match style {
        PathStyle::Posix => Ok(()),
        PathStyle::Windows => {
            if path.starts_with(r"\??\") {
                return Err(NotShown::NotAFile);
            }
            let Some(host) = path.strip_prefix(['/', '\\']).and_then(|rest| rest.strip_prefix(['/', '\\'])) else {
                return Ok(());
            };
            match host.split(['/', '\\']).next() {
                Some("?" | ".") => Err(NotShown::NotAFile),
                Some(_) | None => Err(NotShown::Network),
            }
        }
    }
}

/// Refuses the name `name` of a Windows path when it would open something
/// other than the file it reads as.
fn windows_name(name: &str) -> Result<(), NotShown> {
    if name == "." || name == ".." {
        return Ok(());
    }
    // `a.txt:hidden`, a stream beside the file's own contents.
    if name.contains(':') {
        return Err(NotShown::NotAFile);
    }
    if name.ends_with(['.', ' ']) || name.contains(['<', '>', '"', '|', '?', '*']) {
        return Err(NotShown::Missing);
    }
    // A device whatever its extension, and with spaces before it.
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(' ').to_ascii_uppercase();
    let numbered = ["COM", "LPT"].iter().any(|device| {
        stem.strip_prefix(device).is_some_and(|number| {
            let mut digits = number.chars();
            let digit = digits.next().is_some_and(|c| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'));
            digit && digits.next().is_none()
        })
    });
    if numbered || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$") {
        return Err(NotShown::NotAFile);
    }
    Ok(())
}

/// The Windows path `path` with its `.` and `..` taken off its text, as
/// Windows does.
fn flattened(path: &str) -> Result<String, NotShown> {
    foreign(PathStyle::Windows, path)?;
    let drive = drive(path).ok_or(NotShown::Missing)?;
    let mut names: Vec<&str> = Vec::new();
    for name in path[2..].split(['/', '\\']) {
        match name {
            "" | "." => {}
            ".." => {
                names.pop();
            }
            name => names.push(name),
        }
    }
    Ok(format!("{}:\\{}", drive.to_ascii_uppercase(), names.join("\\")))
}

/// The letter of the drive `path` starts with (`C:`).
fn drive(path: &str) -> Option<char> {
    let mut chars = path.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?;
    (chars.next() == Some(':')).then_some(letter)
}

fn starts_apart(style: PathStyle, path: &str) -> bool {
    path.starts_with(|c| match style {
        PathStyle::Posix => c == '/',
        PathStyle::Windows => c == '/' || c == '\\',
    })
}

/// Whether `path` names a place on its own: from `/`, or from a drive's
/// root.
fn is_whole(style: PathStyle, path: &str) -> bool {
    match style {
        PathStyle::Posix => path.starts_with('/'),
        PathStyle::Windows => drive(path).is_some() && starts_apart(style, &path[2..]),
    }
}

fn separator(style: PathStyle) -> char {
    match style {
        PathStyle::Posix => '/',
        PathStyle::Windows => '\\',
    }
}

const _: () = assert!(MAX_PATH <= u16::MAX as usize, "a path fits a Windows string");

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Duration;

    use super::*;

    const LINUX: Place<'_> = Place { style: PathStyle::Posix, home: Some("/home/u"), cwd: "/home/u/src" };
    const WINDOWS: Place<'_> = Place { style: PathStyle::Windows, home: Some(r"C:\Users\u"), cwd: r"D:\src\api" };

    fn at(place: Place<'_>, given: &str) -> Result<String, NotShown> {
        plan(&[given], place).remove(0).at
    }

    #[test]
    fn a_linux_path_is_read_from_the_home_and_the_conversations_directory() {
        for (given, whole) in [
            ("/tmp/shot.png", "/tmp/shot.png"),
            ("a.png", "/home/u/src/a.png"),
            ("./out/a.png", "/home/u/src/./out/a.png"),
            ("../a.png", "/home/u/src/../a.png"),
            ("~/a.png", "/home/u/a.png"),
            ("~", "/home/u"),
            // Only a file's name, not another user's home.
            ("~root/a.png", "/home/u/src/~root/a.png"),
            ("~~/a", "/home/u/src/~~/a"),
            // Names that are odd and allowed.
            ("a\\b:c?.png", "/home/u/src/a\\b:c?.png"),
            ("/dev/shm/a.png", "/dev/shm/a.png"),
            ("/procedure/a.png", "/procedure/a.png"),
            ("C:\\a.png", "/home/u/src/C:\\a.png"),
        ] {
            assert_eq!(at(LINUX, given).as_deref(), Ok(whole), "{given}");
        }
        assert_eq!(at(Place { home: None, ..LINUX }, "~/a.png"), Err(NotShown::Missing));
    }

    #[test]
    fn a_windows_path_is_read_as_windows_reads_it() {
        for (given, whole) in [
            (r"C:\p\a.png", r"C:\p\a.png"),
            ("c:/p/./sub/../a.png", r"C:\p\a.png"),
            (r"C:\..\..\a.png", r"C:\a.png"),
            ("a.png", r"D:\src\api\a.png"),
            (r"..\a.png", r"D:\src\a.png"),
            (r"~\a.png", r"C:\Users\u\a.png"),
            ("~/a.png", r"C:\Users\u\a.png"),
            (r"\p\a.png", r"D:\p\a.png"),
            ("/p/a.png", r"D:\p\a.png"),
            ("~name", r"D:\src\api\~name"),
            // Names that only start as a device's.
            (r"C:\p\CONFIG.txt", r"C:\p\CONFIG.txt"),
            (r"C:\p\COM10.txt", r"C:\p\COM10.txt"),
            (r"C:\p\null", r"C:\p\null"),
        ] {
            assert_eq!(at(WINDOWS, given).as_deref(), Ok(whole), "{given}");
        }
    }

    /// Task 3.2's list, on every platform.
    #[test]
    fn a_windows_path_that_isnt_a_files_on_a_drive_is_refused_unopened() {
        for (given, why) in [
            (r"\\host\share\a.png", NotShown::Network),
            ("//host/share/a.png", NotShown::Network),
            (r"\/host\share\a.png", NotShown::Network),
            (r"\\", NotShown::Network),
            (r"\\?\C:\p\a.png", NotShown::NotAFile),
            (r"\\?\UNC\host\share\a.png", NotShown::NotAFile),
            ("//?/C:/p/a.png", NotShown::NotAFile),
            (r"\\.\pipe\brindle", NotShown::NotAFile),
            (r"\\.\PhysicalDrive0", NotShown::NotAFile),
            (r"\??\C:\p\a.png", NotShown::NotAFile),
            (r"\??\UNC\host\share", NotShown::NotAFile),
            ("C:a.png", NotShown::Missing),
            ("D:", NotShown::Missing),
            (r"C:\p\a.txt:hidden", NotShown::NotAFile),
            (r"C:\p\a.txt::$DATA", NotShown::NotAFile),
            ("a.txt:hidden", NotShown::NotAFile),
            (r"C:\p\CON", NotShown::NotAFile),
            (r"C:\p\nul.txt", NotShown::NotAFile),
            (r"C:\NUL\a.png", NotShown::NotAFile),
            ("aux .tar.gz", NotShown::NotAFile),
            ("com1", NotShown::NotAFile),
            ("LPT9.png", NotShown::NotAFile),
            ("COM¹", NotShown::NotAFile),
            ("conin$", NotShown::NotAFile),
            (r"C:\p\a.png.", NotShown::Missing),
            (r"C:\p\a.png ", NotShown::Missing),
            (r"C:\p .\a.png", NotShown::Missing),
            (r"C:\p\*.png", NotShown::Missing),
            (r"C:\p\a?.png", NotShown::Missing),
        ] {
            assert_eq!(at(WINDOWS, given), Err(why), "{given}");
            // The same as what a link leads to, relative ones apart, which
            // the walk makes whole first.
            if given.starts_with(['\\', '/']) || is_whole(PathStyle::Windows, given) {
                assert_eq!(refusal(PathStyle::Windows, given), Err(why), "a link to {given}");
            }
        }
        // A conversation in a share: its files are another computer's.
        let shared = Place { cwd: r"\\host\share\src", ..WINDOWS };
        for given in ["a.png", r"\a.png", r"..\a.png"] {
            assert_eq!(at(shared, given), Err(NotShown::Network), "{given}");
        }
        assert_eq!(at(shared, r"C:\p\a.png").as_deref(), Ok(r"C:\p\a.png"));
    }

    #[test]
    fn a_linux_path_of_the_kernels_and_text_that_misleads_are_refused() {
        for given in ["/proc/self/environ", "/proc", "//proc/1/cwd", "/./proc/self/fd/3", "/sys/kernel/x"] {
            assert_eq!(at(LINUX, given), Err(NotShown::NotAFile), "{given}");
            assert_eq!(refusal(PathStyle::Posix, given), Err(NotShown::NotAFile));
        }
        let long = format!("/{}", "a".repeat(MAX_PATH));
        let joined = "a".repeat(MAX_PATH - 4);
        for (given, why) in [
            ("", NotShown::Missing),
            ("/p/a\u{202e}gnp.sh", NotShown::Hidden),
            ("/p\u{200b}/a.png", NotShown::Hidden),
            ("/p/a\nb", NotShown::Hidden),
            ("/p/a\0b", NotShown::Hidden),
            (&long, NotShown::Missing),
            (&joined, NotShown::Missing),
        ] {
            for place in [LINUX, WINDOWS] {
                assert_eq!(at(place, given), Err(why), "{given:?}");
            }
        }
        // Nothing relative is a place a link leads to.
        assert_eq!(refusal(PathStyle::Posix, "a.png"), Err(NotShown::Missing));
    }

    /// Decision 9: what an entry kept of a path that misleads isn't that
    /// path, so it is refused as it was, and never looked for.
    #[test]
    fn a_path_an_entry_kept_is_looked_at_again_unless_it_was_changed_there() {
        let given = ["~/a.png", "b.png", "/p/a\u{202e}gnp.sh"];
        let kept: Vec<String> = given.iter().map(|path| SentPath::new(path).path).collect();
        let looks = plan_again(&kept, LINUX);
        assert_eq!(looks[..2], plan(&given[..2], LINUX));
        assert_eq!(looks[2], Look { file: SentPath::new(given[2]), at: Err(NotShown::Hidden) });
    }

    #[test]
    fn a_file_that_is_there_keeps_what_the_handle_said_of_it() {
        let look = plan(&["~/link.png"], LINUX).remove(0);
        // Windows keeps a time in steps of 100 ns, and only up to the year 30828.
        let modified = UNIX_EPOCH + Duration::new(1_766_448_000, 123_456_700);
        let (file, told) = looked(look, |path| {
            assert_eq!(path, "/home/u/link.png");
            Ok(Seen { path: "/real/a.png".into(), bytes: 2048, modified: Some(modified) })
        });
        assert_eq!(told, FileAnswer::Shown);
        assert_eq!((file.name.as_str(), file.path.as_str()), ("link.png", "~/link.png"));
        let original = Original { path: Some("/real/a.png".into()), bytes: 2048, modified: Some(1_766_448_000_123_456_700) };
        // Until it is copied it has no copy, as when time runs out then.
        let copy = SentCopy::NotKept { why: NotKept::TooSlow };
        assert_eq!(file.state, SentState::There { original, copy: copy.clone() });

        // A real path that can't be shown as it is, and no time.
        let look = plan(&["/p/a"], LINUX).remove(0);
        let (file, _) = looked(look, |_| Ok(Seen { path: "/p/\u{202e}a".into(), bytes: 0, modified: None }));
        let original = Original { path: None, bytes: 0, modified: None };
        assert_eq!(file.state, SentState::There { original, copy });
        assert_eq!(nanoseconds(UNIX_EPOCH - Duration::from_nanos(500)), Some(-500));
        assert_eq!(nanoseconds(UNIX_EPOCH + Duration::from_secs(1 << 35)), None);
    }

    /// A PNG's first bytes, of `width` by `height` pixels.
    fn png(width: u32, height: u32) -> Vec<u8> {
        [&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], &width.to_be_bytes(), &height.to_be_bytes()].concat()
    }

    /// The spec's "Which sent files are images": by the bytes alone, and
    /// never decoded.
    #[test]
    fn a_files_bytes_say_whether_it_is_a_picture() {
        let picture = |width, height| Picture::new(brindle_transcript::ImageType::Png, width, height).unwrap();
        assert_eq!(contents(&png(640, 480)), Contents::Picture(picture(640, 480)));
        assert_eq!(contents(&png(10_000, 5_000)), Contents::Picture(picture(10_000, 5_000)));
        assert_eq!(contents(&png(10_000, 5_001)), Contents::Image(Undrawn::TooManyPixels));
        assert_eq!(contents(&png(60_000, 60_000)), Contents::Image(Undrawn::TooManyPixels));
        assert_eq!(contents(&png(0, 480)), Contents::Image(Undrawn::NoSize));
        assert_eq!(contents(&png(640, 480)[..20]), Contents::Image(Undrawn::NoSize));
        for file in [&b""[..], b"#!/bin/sh\n", b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>", b"%PDF-1.7", b"BM\0\0", b"\x89PN"] {
            assert_eq!(contents(file), Contents::File);
        }
    }

    /// Decision 6, and the spec's "What send_files says of pictures".
    #[test]
    fn the_agent_is_told_when_an_image_isnt_a_picture() {
        let store = StoreName::new("20261223-00ab34cd56ef7890").unwrap();
        let there = || looked(plan(&["/p/a.png"], LINUX).remove(0), |_| {
            Ok(Seen { path: "/p/a.png".into(), bytes: 9, modified: None })
        }).0;
        let kept = || Ok((store.clone(), SentId(7)));
        let drawn = contents(&png(640, 480));
        for (what, copy, told) in [
            (drawn, kept(), FileAnswer::Shown),
            (drawn, Err(NotKept::TooLarge), FileAnswer::LinkTooLarge),
            (drawn, Err(NotKept::NoRoom), FileAnswer::LinkNoRoom),
            (drawn, Err(NotKept::TooSlow), FileAnswer::LinkTooSlow),
            (drawn, Err(NotKept::Failed), FileAnswer::LinkFailed),
            (contents(&png(60_000, 60_000)), kept(), FileAnswer::LinkPixels),
            (contents(&png(60_000, 60_000)), Err(NotKept::TooLarge), FileAnswer::LinkTooLarge),
            (contents(&png(0, 0)), kept(), FileAnswer::LinkNoSize),
            // Any other file is a link, whatever became of its copy.
            (Contents::File, kept(), FileAnswer::Shown),
            (Contents::File, Err(NotKept::TooLarge), FileAnswer::Shown),
            (Contents::File, Err(NotKept::Failed), FileAnswer::Shown),
        ] {
            let (file, answer) = copied(there(), what, copy.clone());
            assert_eq!(answer, told, "{what:?}");
            let SentState::There { original, copy: held } = &file.state else {
                panic!("{file:?}");
            };
            assert_eq!((original.bytes, file.name.as_str()), (9, "a.png"));
            match copy {
                Ok((store, id)) => {
                    assert_eq!(file.kept(), Some((&store, id)));
                    let drawn = matches!(held, SentCopy::Kept { picture: Some(_), .. });
                    assert_eq!(drawn, matches!(what, Contents::Picture(_)));
                }
                Err(why) => assert_eq!(*held, SentCopy::NotKept { why }),
            }
        }
    }

    /// The agent's one answer: whatever stops a path after its text was
    /// allowed, it is told the same, but for time running out.
    #[test]
    fn the_agent_is_told_one_thing_of_what_it_might_not_see() {
        for (stopped, why) in [
            (Stopped::Missing, NotShown::Missing),
            (Stopped::NotAFile, NotShown::NotAFile),
            (Stopped::Unreadable, NotShown::Unreadable),
            (Stopped::Refused(NotShown::Network), NotShown::Network),
            (Stopped::Refused(NotShown::NotAFile), NotShown::NotAFile),
            // What a link holds isn't the agent's own text.
            (Stopped::Refused(NotShown::Hidden), NotShown::Hidden),
            (Stopped::Network { by_link: true }, NotShown::Network),
        ] {
            let (file, told) = looked(plan(&["/p/a.png"], LINUX).remove(0), |_| Err(stopped));
            assert_eq!(file.state, SentState::NotShown { why });
            assert_eq!(told, FileAnswer::NotFound, "{stopped:?}");
        }
        // What its own words say it may be told.
        let (_, told) = looked(plan(&["/p/a.png"], LINUX).remove(0), |_| Err(Stopped::TooSlow));
        assert_eq!(told, FileAnswer::TooSlow);
        let (_, told) = looked(plan(&[r"Z:\a.png"], WINDOWS).remove(0), |_| Err(Stopped::Network { by_link: false }));
        assert_eq!(told, FileAnswer::Network);
        // A path refused by its text is never looked at.
        let asked = Cell::new(false);
        for (given, answer) in [
            (r"\\host\share\a.png", FileAnswer::Network),
            ("C:\\p\\a\u{200b}.png", FileAnswer::Hidden),
            (r"C:\p\NUL", FileAnswer::NotFound),
            (r"C:\p\a.txt:hidden", FileAnswer::NotFound),
            (r"\\?\C:\p\a.png", FileAnswer::NotFound),
        ] {
            let (file, told) = looked(plan(&[given], WINDOWS).remove(0), |_| {
                asked.set(true);
                Err(Stopped::Missing)
            });
            assert_eq!(told, answer, "{given}");
            assert!(!file.is_there());
        }
        assert!(!asked.get());
    }
}
