//! One way to write a directory, and one way to tell whether two are the
//! same (OpenSpec change `directory-normalization`, design decisions 1 and
//! 2): what the helper gives an agent, what its list filter compares, and
//! what the app keeps, shows and compares for an agent zone, the recent
//! directories and the directory palette.
//!
//! Pure text work in a host's [`PathStyle`]: nothing reads a file system,
//! so a remote host's directory is written and compared as its own, and a
//! Windows path is tested on Linux (`fcis R4`, `R7`). Never `Path`, which
//! splits only on `/` on Linux.
//!
//! - **Windows:** an absolute directory (`X:\…` or `X:/…`, OSC 7's and
//!   Antigravity's `/X:/…`, `canonicalize`'s `\\?\X:\…`) is written `X:\…`:
//!   `\` between names, the drive letter upper case, `.` dropped, `..`
//!   removing the name before it but never the drive's root, and no
//!   repeated or trailing separator but the root's. Names keep their case;
//!   two directories are one when their forms are equal without case
//!   (Unicode lower case, `char::to_lowercase`).
//! - **POSIX:** an absolute directory (`/…`) has no repeated or trailing
//!   separator but the root `/`, and no `.`. `..` stays, since `a/link/..`
//!   isn't `a` when `link` is a symbolic link. Case matters.
//! - **Windows, a share written verbatim:** `\\?\UNC\server\share\…`, which
//!   `canonicalize` writes, is `\\server\share\…`, the same place, with no
//!   trailing separator.
//! - **Anything else** (`~`, `~/src`, a relative path, a UNC or device
//!   path, empty text) is kept as written but for a trailing separator:
//!   the core expands `~`, and folding `//host/share` into `\\host\share`
//!   would invent a share.

use crate::shell_integration::PathStyle;

/// `path` written one way for `style` (see the module's table). Infallible:
/// whether a directory may be used is [`crate::shell_integration::is_absolute_path`]'s
/// and the server's question, not this one's.
pub fn normal_dir(path: &str, style: PathStyle) -> String {
    match style {
        PathStyle::Posix => match path.strip_prefix('/') {
            Some(rest) => {
                let names: Vec<&str> = rest.split('/').filter(|name| !name.is_empty() && *name != ".").collect();
                format!("/{}", names.join("/"))
            }
            None => trimmed(path, &['/']).to_owned(),
        },
        PathStyle::Windows => match drive_path(path) {
            Some((drive, rest)) => {
                let mut names: Vec<&str> = Vec::new();
                for name in rest.split(['\\', '/']) {
                    match name {
                        "" | "." => {}
                        // Never past the drive's root, as Win32 resolves it.
                        ".." => {
                            names.pop();
                        }
                        name => names.push(name),
                    }
                }
                format!("{}:\\{}", drive.to_ascii_uppercase(), names.join("\\"))
            }
            None => match verbatim_unc(path) {
                Some(share) => format!(r"\\{}", trimmed(share, &['\\', '/'])),
                None => trimmed(path, &['\\', '/']).to_owned(),
            },
        },
    }
}

/// What follows `\\?\UNC\` in the verbatim form of a share, `\\?\UNC\server\share`,
/// which Win32 reads as `\\server\share`, the same place.
fn verbatim_unc(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(r"\\?\")?;
    let (unc, share) = rest.split_at_checked(4)?;
    (unc.eq_ignore_ascii_case(r"UNC\")).then_some(share)
}

/// Whether `a` and `b` are one directory in `style`: their [`normal_dir`]
/// forms are equal, without case in the Windows style.
pub fn same_dir(a: &str, b: &str, style: PathStyle) -> bool {
    let (a, b) = (normal_dir(a, style), normal_dir(b, style));
    match style {
        PathStyle::Posix => a == b,
        PathStyle::Windows => folded(&a).eq(folded(&b)),
    }
}

/// The rest of `dir` below `base`, in `dir`'s [`normal_dir`] form with no
/// leading separator: `Some("")` when they are one directory, `None` when
/// `dir` isn't within `base`. Compared as [`same_dir`] compares, so on
/// Windows `c:\users\u\src` is `src` within `C:\Users\u`.
pub fn dir_within(dir: &str, base: &str, style: PathStyle) -> Option<String> {
    let (dir, base) = (normal_dir(dir, style), normal_dir(base, style));
    if base.is_empty() {
        return None;
    }
    let separator = match style {
        PathStyle::Posix => '/',
        PathStyle::Windows => '\\',
    };
    let mut rest = dir.char_indices();
    for wanted in base.chars() {
        let (_, got) = rest.next()?;
        let alike = match style {
            PathStyle::Posix => got == wanted,
            PathStyle::Windows => got.to_lowercase().eq(wanted.to_lowercase()),
        };
        if !alike {
            return None;
        }
    }
    let after = rest.next().map_or(dir.len(), |(at, _)| at);
    let below = &dir[after..];
    if below.is_empty() {
        return Some(String::new());
    }
    // A root ends with its separator; any other base must be followed by one.
    if base.ends_with(separator) {
        return Some(below.to_owned());
    }
    below.strip_prefix(separator).map(str::to_owned)
}

/// `text` in Unicode lower case, as Windows directories are compared.
fn folded(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().flat_map(char::to_lowercase)
}

/// `path` without trailing separators, except one that is all of it (the
/// root `/`, or a lone `\`).
fn trimmed<'a>(path: &'a str, separators: &[char]) -> &'a str {
    let kept = path.trim_end_matches(separators);
    if kept.is_empty() {
        // Separators are ASCII, so the first byte is a boundary.
        path.get(..path.len().min(1)).unwrap_or_default()
    } else {
        kept
    }
}

/// A Windows path on a drive, as its drive letter and what follows the
/// drive's root: `X:\…` or `X:/…`, `/X:/…` (a URL's path) or `\\?\X:\…`
/// (the verbatim form). `None` for any other text.
fn drive_path(path: &str) -> Option<(char, &str)> {
    let path = path
        .strip_prefix(r"\\?\")
        .or_else(|| path.strip_prefix('/').filter(|rest| on_drive(rest)))
        .unwrap_or(path);
    on_drive(path).then(|| {
        let drive = char::from(path.as_bytes()[0]);
        // The drive, `:` and the separator are ASCII, so `3` is a boundary.
        (drive, path.get(3..).unwrap_or_default())
    })
}

/// Whether `path` starts `X:\` or `X:/`.
fn on_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: PathStyle = PathStyle::Windows;
    const P: PathStyle = PathStyle::Posix;

    #[test]
    fn a_windows_directory_is_written_one_way() {
        for (written, normal) in [
            (r"C:\src\api", r"C:\src\api"),
            ("c:/tmp/air7/proj/", r"C:\tmp\air7\proj"),
            (r"c:\src\\api\", r"C:\src\api"),
            (r"C:\src\api\..\web\.", r"C:\src\web"),
            (r"C:\a\.\b\..\..\c", r"C:\c"),
            (r"C:\..", r"C:\"),
            (r"C:\..\..\x", r"C:\x"),
            (r"C:\", r"C:\"),
            ("C:/", r"C:\"),
            (r"C:\\", r"C:\"),
            ("/C:/Users/u/", r"C:\Users\u"),
            ("/c:/x", r"C:\x"),
            (r"\\?\C:\x", r"C:\x"),
            (r"\\?\c:\x\", r"C:\x"),
            // Names keep their case.
            (r"C:\Users\Ünï\Src", r"C:\Users\Ünï\Src"),
        ] {
            assert_eq!(normal_dir(written, W), normal, "{written}");
        }
    }

    #[test]
    fn other_windows_text_keeps_all_but_a_trailing_separator() {
        for (written, normal) in [
            (r"\\server\share\x\", r"\\server\share\x"),
            ("//server/share/x/", "//server/share/x"),
            (r"\\.\pipe\x", r"\\.\pipe\x"),
            (r"\\?\GLOBALROOT\x", r"\\?\GLOBALROOT\x"),
            (r"\\?\Volume{1}\x\", r"\\?\Volume{1}\x"),
            (r"\\?\UNCx\y", r"\\?\UNCx\y"),
            ("~", "~"),
            ("~/src/", "~/src"),
            (r"src\api\", r"src\api"),
            ("C:src", "C:src"),
            (r"\src\", r"\src"),
            ("/", "/"),
            (r"\", r"\"),
            ("", ""),
        ] {
            assert_eq!(normal_dir(written, W), normal, "{written}");
        }
    }

    /// `canonicalize` on Windows writes `\\?\C:\x` and `\\?\UNC\server\share`
    /// for what a person writes `C:\x` and `\\server\share`: one directory,
    /// whichever way it comes (an agent's `cwd`, a pasted path).
    #[test]
    fn a_verbatim_windows_path_is_its_plain_one() {
        for (written, normal) in [
            (r"\\?\UNC\server\share", r"\\server\share"),
            (r"\\?\UNC\server\share\x\", r"\\server\share\x"),
            (r"\\?\unc\server\share\x", r"\\server\share\x"),
            (r"\\?\UNC\", r"\\"),
            (r"\\?\C:\Users\u", r"C:\Users\u"),
        ] {
            assert_eq!(normal_dir(written, W), normal, "{written}");
        }
        for (verbatim, plain) in [
            (r"\\?\C:\x", r"C:\x"),
            (r"\\?\c:\X\y\", r"C:\x\y"),
            (r"\\?\UNC\server\share", r"\\server\share"),
            (r"\\?\UNC\Server\Share\x", r"\\server\share\X"),
            (r"\\?\UNC\server\share\x", r"\\server\share\x\"),
        ] {
            assert!(same_dir(verbatim, plain, W), "{verbatim} and {plain}");
            assert!(same_dir(plain, verbatim, W), "{plain} and {verbatim}");
        }
        assert!(!same_dir(r"\\?\UNC\server\share", r"\\server\other", W));
        assert!(!same_dir(r"\\?\UNC\server\share", r"C:\server\share", W));
        assert_eq!(dir_within(r"\\?\UNC\server\share\x\y", r"\\server\share", W).as_deref(), Some(r"x\y"));
        assert_eq!(dir_within(r"\\?\C:\Users\u\src", r"C:\Users\u", W).as_deref(), Some("src"));
        // Not Windows text: a Linux path is its own.
        assert_eq!(normal_dir(r"\\?\UNC\server\share", P), r"\\?\UNC\server\share");
    }

    #[test]
    fn a_posix_directory_is_written_one_way() {
        for (written, normal) in [
            ("/home/u/src", "/home/u/src"),
            ("/home/u//src/./api/", "/home/u/src/api"),
            ("/home/u/link/..", "/home/u/link/.."),
            ("/home/u/link/../", "/home/u/link/.."),
            ("//", "/"),
            ("/", "/"),
            ("/./", "/"),
            // A Linux directory, whatever its shape.
            ("/C:/x/", "/C:/x"),
            (r"/a\b/", r"/a\b"),
            ("~", "~"),
            ("~/src/", "~/src"),
            ("src/", "src"),
            ("", ""),
            ("/Ünï/", "/Ünï"),
        ] {
            assert_eq!(normal_dir(written, P), normal, "{written}");
        }
    }

    #[test]
    fn windows_directories_are_one_without_case_separators_or_their_url_form() {
        let here = r"C:\tmp\proj";
        for other in [r"c:\TMP\proj\", "C:/tmp/proj", "/C:/tmp/proj", r"\\?\C:\tmp\proj", r"C:\tmp\x\..\proj"] {
            assert!(same_dir(here, other, W), "{other}");
        }
        assert!(same_dir(r"C:\Ünï", r"c:\üNÏ\", W), "Unicode lower case");
        assert!(!same_dir(r"Z:\proj", r"\\server\share\proj", W), "a share isn't a drive");
        assert!(!same_dir(r"C:\tmp\proj", r"C:\tmp\proj2", W));
        assert!(!same_dir(r"C:\tmp", r"D:\tmp", W));
    }

    #[test]
    fn posix_directories_keep_their_case_and_dots() {
        assert!(same_dir("/home/u/src", "/home/u//src/./", P));
        assert!(!same_dir("/home/u/src", "/home/u/SRC", P));
        assert!(!same_dir("/C:/x", "/c:/x", P));
        assert!(!same_dir("/home/u", "/home/u/link/..", P));
        assert!(same_dir("~/src/", "~/src", P));
    }

    #[test]
    fn what_lies_within_a_directory() {
        assert_eq!(dir_within(r"c:\users\u\src", r"C:\Users\u", W).as_deref(), Some("src"));
        assert_eq!(dir_within("C:/Users/u/src/api/", r"C:\Users\u\", W).as_deref(), Some(r"src\api"));
        assert_eq!(dir_within(r"C:\Users\u", "c:/users/U", W).as_deref(), Some(""));
        assert_eq!(dir_within(r"C:\Users\u2", r"C:\Users\u", W), None);
        assert_eq!(dir_within(r"C:\tmp\new", r"C:\Users\u", W), None);
        assert_eq!(dir_within(r"C:\tmp", r"C:\", W).as_deref(), Some("tmp"));
        assert_eq!(dir_within(r"C:\Ünï\x", r"c:\üNÏ", W).as_deref(), Some("x"));
        assert_eq!(dir_within("/home/u/src/", "/home/u", P).as_deref(), Some("src"));
        assert_eq!(dir_within("/home/u", "/home/u/", P).as_deref(), Some(""));
        assert_eq!(dir_within("/home/user", "/home/u", P), None);
        assert_eq!(dir_within("/home/U/src", "/home/u", P), None);
        assert_eq!(dir_within("/srv", "/", P).as_deref(), Some("srv"));
        assert_eq!(dir_within("/srv", "", P), None);
    }

    /// No text panics, however it cuts across a character (`railway R5`).
    #[test]
    fn no_text_panics() {
        let texts = ["", "/", r"\", ":", "C:", "C:é", "é:/", r"\\?\", r"\\?\é", "/é:/", "/C:", "ü/", r"\\?\C:", "\u{0}"];
        for a in texts {
            for style in [W, P] {
                let _ = normal_dir(a, style);
                for b in texts {
                    let _ = same_dir(a, b, style);
                    let _ = dir_within(a, b, style);
                }
            }
        }
    }
}
