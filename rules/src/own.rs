//! Whether a request may reach Brindle's own files (OpenSpec change
//! `agents-permission-rules`, decision 9), by what its texts say.
//!
//! This errs towards yes, which asks a person: a path is folded before it is
//! compared (`.`, `..`, `//`, and either separator), in any case of letters,
//! and a directory around them counts, since what is done to it is done to
//! them. No text is a wall: a link, a variable, or a script reaches them with
//! no word of it.

use crate::command;

/// Brindle's own directories on the session's host.
pub(crate) struct Own {
    /// The names in each, folded.
    directories: Vec<Vec<String>>,
}

/// The characters that divide the words of a command or a text in which a path
/// may stand. What a shell would make of them doesn't matter here.
const DIVIDERS: [char; 19] =
    [' ', '\t', '\r', '\n', '"', '\'', '`', '=', ',', ';', '&', '|', '<', '>', '(', ')', '{', '}', '*'];

/// What starts a path from a place that its text doesn't say: a home, or a
/// variable.
const SOMEWHERE: [char; 3] = ['~', '$', '%'];

impl Own {
    pub(crate) fn of(directories: &[String]) -> Own {
        Own { directories: directories.iter().map(|directory| folded(directory)).filter(|names| !names.is_empty()).collect() }
    }

    /// Whether the directory `path`, seen from `base`, is one of Brindle's or
    /// in one.
    pub(crate) fn holds(&self, path: &str, base: &str) -> bool {
        let names = whole(path, base);
        self.is_shown_by(&names) || self.directories.iter().any(|own| names.starts_with(own))
    }

    /// Whether `path`, seen from `base`, is one of Brindle's directories, in
    /// one, or around one.
    pub(crate) fn is_reached_by(&self, path: &str, base: &str) -> bool {
        if self.directories.is_empty() || path.is_empty() {
            return false;
        }
        let names = whole(path, base);
        let is_around = |own: &Vec<String>| match names.split_first() {
            Some((first, rest)) if first.starts_with(SOMEWHERE) => (0..=own.len()).any(|at| own[at..].starts_with(rest)),
            Some(_) | None => own.starts_with(&names),
        };
        // The root has other names, such as `/proc/self/root` and `/c`, so a path
        // that ends in two names of theirs, side by side, is around them too.
        let ends_around = |own: &Vec<String>| names.len() > 2 && own.windows(2).any(|pair| names.ends_with(pair));
        self.is_shown_by(&names)
            || self.directories.iter().any(|own| names.starts_with(own) || is_around(own) || ends_around(own))
    }

    /// Whether a word of `text` reaches one, seen from `base`: a command's
    /// directory, or the session's.
    pub(crate) fn is_named_in(&self, text: &str, base: &str) -> bool {
        if self.directories.is_empty() {
            return false;
        }
        text.split(DIVIDERS).filter(|word| !word.is_empty()).flat_map(paths_in).any(|path| self.is_reached_by(path, base))
    }

    /// Whether `names` hold the last two names of one, side by side, so that
    /// `~/.config/brindle` shows it as well as `/home/u/.config/brindle` does.
    fn is_shown_by(&self, names: &[String]) -> bool {
        self.directories.iter().any(|own| {
            let tail = &own[own.len().saturating_sub(2)..];
            names.windows(tail.len()).any(|pair| pair == tail)
        })
    }
}

/// The parts of a word that may be a path: all of it; what is after the signs
/// it starts with (`@/etc`, `+/etc`); for an option, what is after its first
/// one to three letters (`-C/etc`, `-C../a`, `-xCa`) and its first path; and
/// what is after a `:` or an `@` (`host:/etc`).
fn paths_in(word: &str) -> Vec<&str> {
    let mut paths = vec![word, word.trim_start_matches(['-', '+', '@', ':'])];
    if word.starts_with('-') {
        paths.extend(word.char_indices().skip(2).take(3).map(|(at, _)| &word[at..]));
        paths.extend(word.find(['/', '\\', '~', '.', '$', '%']).map(|at| &word[at..]));
    }
    paths.extend([':', '@'].into_iter().filter_map(|sign| word.rsplit_once(sign)).map(|(_, after)| after));
    paths.retain(|path| !path.is_empty());
    paths.dedup();
    paths
}

/// The names in `path`, small, without `.` and empty ones, and with each `..`
/// taking away the one before it. Those that have none before them stay.
fn folded(path: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in command::lower(path).split(['/', '\\']) {
        // Windows drops dots and spaces at a name's end. A name of more than
        // two dots, as in `./...`, is one all the same.
        let name = name.trim_end_matches(' ');
        let short = name.trim_end_matches(['.', ' ']);
        match if short.is_empty() { name } else { short } {
            "" | "." | "?" => {}
            ".." if names.last().is_some_and(|before| before != "..") => {
                names.pop();
            }
            name => names.push(name.to_string()),
        }
    }
    names
}

/// `path` from `base`, as a text, unless it says by itself where it starts.
pub(crate) fn joined(base: &str, path: &str) -> String {
    // On Unix, a `\` alone is an escape, and not the root.
    let is_rooted = path.starts_with('/') || (path.starts_with('\\') && !base.starts_with('/'));
    if is_rooted || path.starts_with(SOMEWHERE) || path.chars().nth(1) == Some(':') {
        path.to_string()
    } else {
        format!("{base}/{path}")
    }
}

/// The names of `path` from where it starts, which is `base` when it is
/// relative. Above the root is the root.
fn whole(path: &str, base: &str) -> Vec<String> {
    let mut names = folded(&joined(base, path));
    let above = names.iter().take_while(|name| *name == "..").count();
    names.drain(..above);
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "/home/u/.config/brindle";

    fn own() -> Own {
        Own::of(&[CONFIG.into(), "/run/user/1000/brindle/".into()])
    }

    #[test]
    fn a_path_reaches_them_however_it_is_written() {
        for path in [
            CONFIG,
            "/home/u/.config/brindle/config.toml",
            "/home/u/.config/./brindle/config.toml",
            "/home/u/.config//brindle/config.toml",
            "//home/u/.config/brindle",
            "/home/u/.config/x/../brindle/config.toml",
            "/home/u/.CONFIG/Brindle",
            "/../home/u/.config/brindle",
            "../home/u/.config/brindle",
            "../../../home/u/.config/brindle/a",
            "~/.config/brindle/a",
            "$HOME/.config/brindle",
            "%USERPROFILE%\\.config\\brindle",
            "/proc/self/root/home/u/.config/brindle",
            // Around them.
            "/home/u/.config",
            "/home/u/",
            "/",
            "..",
            "/run/user",
            "~",
            "~/.config",
            "$XDG_CONFIG_HOME/brindle",
            "/proc/self/root/home/u",
            "/proc/self/root/home/u/.config",
        ] {
            assert!(own().is_reached_by(path, "/w"), "{path}");
        }
        for path in [
            "", "/w", "a", ".", "../w2", "/home/u/.config/brindle2", "/home/u/.config/a", "/home/u2", "/home/u/.config/brindle/../a",
            "~/.config/a", "~/src", "brindle",
        ] {
            assert!(!own().is_reached_by(path, "/w"), "{path}");
        }
        assert!(own().is_reached_by("brindle/a", "/home/u/.config"));
        assert!(own().is_reached_by(".", "/home/u"));
        assert!(!Own::of(&[]).is_reached_by("/", "/w") && !Own::of(&[]).is_named_in("/", "/w"));
    }

    #[test]
    fn a_command_names_them_in_any_word() {
        for text in [
            "cp a /home/u/.config/./brindle/config.toml",
            "cp a /home/u/.config/x/../brindle/config.toml",
            "tar -C/home/u/.config//brindle -x",
            "tar -C../home/u/.config/brindle -x",
            "cp -r a /home/u/.config",
            "cp -r a ~/.config",
            "cp a x:/home/u/.config/brindle",
            "cp a --to=/home/u/.config/brindle",
            "ls; cat \"$HOME/.config/brindle/a\"",
            "cat <~/.config/brindle/a",
            "ls /",
            "ls ..",
            // Around them, behind an option, a host, and a sign.
            "make -C/home/u/.config",
            "make -C../home/u/.config",
            "tar -xC/home/u/.config",
            "scp a host:/home/u/.config",
            "scp a u@h:/home/u/.config",
            "cp a @/home/u/.config",
            "cp a +/home/u/.config",
            "curl -d @/home/u/.config/./brindle/config.toml x",
            "cp a x@/home/u/.config/x/../brindle/c",
            "cp a /home/u/.config/brindle./x",
        ] {
            assert!(own().is_named_in(text, "/w"), "{text}");
        }
        for text in [
            "a \\(b) \\\\", "cargo test -p brindle", "ls -la .", "git diff a..b", "cat /home/u/a", "echo 1:2", "make -C src", "cp a ../w2",
            "npm install @a/b", "ssh u@h",
        ] {
            assert!(!own().is_named_in(text, "/w"), "{text}");
        }
    }

    #[test]
    fn a_command_names_them_from_the_directory_it_runs_in() {
        for (text, base) in [
            ("rm brindle/config.toml", "/home/u/.config"),
            ("rm brindle/config.toml", "~/.config"),
            ("rm -r ../.config", "/home/u/x"),
            ("tar -Cbrindle a", "/home/u/.config"),
            ("tar -xCbrindle a", "/home/u/.config"),
            ("ls .", "/home/u"),
        ] {
            assert!(own().is_named_in(text, base), "{text} in {base}");
            assert!(!own().is_named_in(text, "/w/src/app"), "{text}");
        }
    }

    /// `./...` is every package to Go, and not two directories up.
    #[test]
    fn a_name_of_more_than_two_dots_is_a_name() {
        for base in ["/w", "/home/u/app", "/home/u/src/app", "/home/u/.config/a"] {
            for text in ["go test ./...", "go vet ./...", "ls ...", "git diff a...b"] {
                assert!(!own().is_named_in(text, base), "{text} in {base}");
            }
        }
        assert_eq!(folded("a/.../b"), ["a", "...", "b"]);
        // But two of them with a space after are two of them.
        assert!(own().is_reached_by("/home/u/x/.. /.config", "/w"));
    }

    #[test]
    fn a_directory_holds_them_only_when_it_is_theirs() {
        assert!(own().holds(CONFIG, "/w") && own().holds("brindle/a", "/home/u/.config"));
        assert!(own().holds("~/.config/brindle", "/w") && own().holds("../.config/brindle", "/home/u/x"));
        assert!(!own().holds("/home/u", "/w") && !own().holds("/", "/w") && !own().holds("~", "/w"));
    }

    #[test]
    fn windows_paths_reach_them_too() {
        let own = Own::of(&["C:\\Users\\u\\AppData\\Roaming\\brindle".into()]);
        for path in [
            "c:/users/U/appdata/roaming/Brindle/config.toml",
            "C:\\Users\\u\\AppData\\Roaming\\x\\..\\brindle",
            "%APPDATA%\\..\\Roaming\\brindle",
            "%APPDATA%\\brindle",
            "C:\\Users",
            "C:\\",
            "\\\\?\\C:\\Users\\u\\AppData\\Roaming\\brindle",
            // Dots and spaces that Windows drops, and other names of the drive.
            "C:/Users/u/AppData/Roaming/brindle./config.toml",
            "C:/Users/u/AppData/Roaming./brindle/config.toml",
            "C:/Users/u/AppData/Roaming/brindle /config.toml",
            "C:/Users/u/AppData/Roaming.. ./brindle",
            "/c/Users/u/AppData/Roaming/brindle",
            "//localhost/C$/Users/u/AppData/Roaming/brindle",
            "/c/Users/u/AppData/Roaming",
            "//localhost/C$/Users/u/AppData/Roaming",
            "//localhost/C$/Users/u",
        ] {
            assert!(own.is_reached_by(path, "C:\\w"), "{path}");
        }
        assert!(!own.is_reached_by("C:\\w\\a", "C:\\w") && !own.is_reached_by("D:\\", "C:\\w"));
        assert!(own.is_named_in("type C:\\Users\\u\\AppData\\Roaming\\.\\brindle\\a", "C:\\w"));
    }
}
