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

/// Where a word leads, as far as its text says.
enum Leads {
    /// From the root, or from a drive.
    Whole(Vec<String>),
    /// From a place that the text doesn't say, such as `~` or a variable.
    Somewhere(Vec<String>),
}

/// The characters that divide the words of a command or a text in which a path
/// may stand. What a shell would make of them doesn't matter here.
const DIVIDERS: [char; 19] =
    [' ', '\t', '\r', '\n', '"', '\'', '`', '=', ',', ';', '&', '|', '<', '>', '(', ')', '{', '}', '*'];

impl Own {
    pub(crate) fn of(directories: &[String]) -> Own {
        Own { directories: directories.iter().map(|directory| folded(directory)).filter(|names| !names.is_empty()).collect() }
    }

    /// Whether the directory `path`, seen from `base`, is one of Brindle's or
    /// in one.
    pub(crate) fn holds(&self, path: &str, base: &str) -> bool {
        let names = whole(path, base);
        self.directories.iter().any(|own| names.starts_with(own))
    }

    /// Whether `path`, seen from `base`, is one of Brindle's directories, in
    /// one, or around one.
    pub(crate) fn is_reached_by(&self, path: &str, base: &str) -> bool {
        if self.directories.is_empty() || path.is_empty() {
            return false;
        }
        match leads(path, base) {
            Leads::Whole(names) => self.directories.iter().any(|own| names.starts_with(own) || own.starts_with(&names)),
            Leads::Somewhere(names) => self.is_shown_by(&names),
        }
    }

    /// Whether a word of `text` reaches one, by its text or as a path seen
    /// from `base`: a command's directory, or the session's.
    pub(crate) fn is_named_in(&self, text: &str, base: &str) -> bool {
        if self.directories.is_empty() {
            return false;
        }
        text.split(DIVIDERS).filter(|word| !word.is_empty()).any(|word| {
            let paths = paths_in(word);
            paths.into_iter().any(|path| self.is_shown_by(&folded(path)) || self.is_reached_by(path, base))
        })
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

/// The parts of a word that may be a path: all of it, what is after an
/// option's letter (`-C/etc`, `-C../a`), and what is after a `:`
/// (`host:/etc`).
fn paths_in(word: &str) -> Vec<&str> {
    let mut paths = vec![word];
    if word.starts_with('-') {
        paths.extend(word.char_indices().nth(2).map(|(at, _)| &word[at..]));
        paths.extend(word.find(['/', '\\', '~', '.', '$', '%']).map(|at| &word[at..]));
    }
    paths.extend(word.rsplit_once(':').map(|(_, after)| after).filter(|after| !after.is_empty()));
    paths
}

/// The names in `path`, small, without `.` and empty ones, and with each `..`
/// taking away the one before it. Those that have none before them stay.
fn folded(path: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in command::lower(path).split(['/', '\\']) {
        // Windows drops dots and spaces at a name's end.
        let plain = if name.starts_with("..") && name.trim_end_matches(['.', ' ']).is_empty() { ".." } else { name };
        match plain {
            "" | "." | "?" => {}
            ".." if names.last().is_some_and(|before| before != "..") => {
                names.pop();
            }
            name => names.push(name.to_string()),
        }
    }
    names
}

fn leads(path: &str, base: &str) -> Leads {
    let mut chars = path.chars();
    match chars.next() {
        Some('~' | '$' | '%') => Leads::Somewhere(folded(path)),
        _ => Leads::Whole(whole(path, base)),
    }
}

/// The names of `path` from the root, starting in `base` when it is relative.
fn whole(path: &str, base: &str) -> Vec<String> {
    // On Unix, a `\` alone is an escape, and not the root.
    let is_rooted = path.starts_with('/') || (path.starts_with('\\') && !base.starts_with('/'));
    let is_whole = is_rooted || path.chars().nth(1) == Some(':');
    climbed(if is_whole { folded(path) } else { folded(&format!("{base}/{path}")) })
}

/// Above the root is the root.
fn climbed(mut names: Vec<String>) -> Vec<String> {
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
            // Around them.
            "/home/u/.config",
            "/home/u/",
            "/",
            "..",
            "/run/user",
        ] {
            assert!(own().is_reached_by(path, "/w"), "{path}");
        }
        for path in ["", "/w", "a", ".", "../w2", "/home/u/.config/brindle2", "/home/u/.config/a", "/home/u2", "/home/u/.config/brindle/../a", "~/.config", "brindle", "$HOME/brindle"] {
            assert!(!own().is_reached_by(path, "/w"), "{path}");
        }
        assert!(own().is_reached_by("brindle/a", "/home/u/.config"));
        assert!(own().is_reached_by(".", "/home/u"));
        assert!(!Own::of(&[]).is_reached_by("/", "/w"));
    }

    #[test]
    fn a_command_names_them_in_any_word() {
        for text in [
            "cp a /home/u/.config/./brindle/config.toml",
            "cp a /home/u/.config/x/../brindle/config.toml",
            "tar -C/home/u/.config//brindle -x",
            "tar -C../home/u/.config/brindle -x",
            "cp -r a /home/u/.config",
            "cp a x:/home/u/.config/brindle",
            "cp a --to=/home/u/.config/brindle",
            "ls; cat \"$HOME/.config/brindle/a\"",
            "cat <~/.config/brindle/a",
            "ls /",
        ] {
            assert!(own().is_named_in(text, "/w"), "{text}");
        }
        for text in ["a \\(b) \\\\", "cargo test -p brindle", "ls -la .", "git diff a..b", "cat /home/u/a", "echo 1:2", "make -C src", "cp a ../w2"] {
            assert!(!own().is_named_in(text, "/w"), "{text}");
        }
    }

    #[test]
    fn a_directory_holds_them_only_when_it_is_theirs() {
        assert!(own().holds(CONFIG, "/w") && own().holds("brindle/a", "/home/u/.config"));
        assert!(!own().holds("/home/u", "/w") && !own().holds("/", "/w"));
    }

    #[test]
    fn windows_paths_reach_them_too() {
        let own = Own::of(&["C:\\Users\\u\\AppData\\Roaming\\brindle".into()]);
        for path in [
            "c:/users/U/appdata/roaming/Brindle/config.toml", "C:\\Users\\u\\AppData\\Roaming\\x\\..\\brindle", "%APPDATA%\\..\\Roaming\\brindle",
            "C:\\Users", "C:\\", "\\\\?\\C:\\Users\\u\\AppData\\Roaming\\brindle",
        ] {
            assert!(own.is_reached_by(path, "C:\\w"), "{path}");
        }
        assert!(!own.is_reached_by("C:\\w\\a", "C:\\w") && !own.is_reached_by("D:\\", "C:\\w"));
        assert!(own.is_named_in("type C:\\Users\\u\\AppData\\Roaming\\.\\brindle\\a", "C:\\w"));
    }
}
