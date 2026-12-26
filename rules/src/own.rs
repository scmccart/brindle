//! Whether a request may reach Brindle's own files (OpenSpec change
//! `agents-permission-rules`, decision 9), by what its texts say.
//!
//! **This is the second line of defence.** The first is that nothing is allowed
//! without a rule that matches, so a command that writes these files is asked
//! about, unless a person's own rule is wide enough for it. This catches the
//! plain spellings of a path that such a rule would let through. It isn't, and
//! can't be, a list of every way to write one in a command: a link, a script, a
//! variable with the whole path in it, an escape (`.conf\ig`), a glob
//! (`.conf?g`), and a directory changed on the way (`cd ~ && rm -r .config`)
//! all get by.
//!
//! What it does look at, it reads towards yes: a path is folded before it is
//! compared (`.`, `..`, `//`, and either separator), in any case of letters,
//! and a directory around them counts, since what is done to it is done to
//! them.
//!
//! **A variable is a place that isn't known**, whichever it is: no list of
//! those that hold a home is ever whole. For a command, one with nothing after
//! it may be any directory, so it counts. What comes after one is held against
//! the names of Brindle's own.

use std::borrow::Cow;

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
const SOMEWHERE: [char; 2] = ['~', '$'];

/// A folded name for a place above one that isn't said, as in `~/..`.
const ABOVE: &str = "$..";

/// Whether a name of [`one_form`]'s stands for others that aren't said.
fn is_variable(name: &str) -> bool {
    name.contains('$')
}

/// Whether a path's first name is somebody's home, as far as is known. It is
/// for a text that no shell reads, where a `$` is mostly something else.
fn is_home(name: &str) -> bool {
    let variable = name.rsplit_once('$').map(|(_, variable)| variable);
    name.starts_with('~') || variable.is_some_and(|variable| matches!(variable, "home" | "userprofile" | "homepath"))
}

/// The length of the variable's name that `text` starts with.
fn name_length(text: &str) -> usize {
    text.bytes().take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_').count()
}

/// `text` without the `env:` that PowerShell has before a variable of the
/// environment.
fn without_env(text: &str) -> &str {
    text.get(..4).filter(|start| start.eq_ignore_ascii_case("env:")).and_then(|_| text.get(4..)).unwrap_or(text)
}

/// `text` with each variable written `$NAME`, whichever shell's way it was in:
/// `${NAME}`, `$env:NAME`, `${env:NAME}`, and `%NAME%`. What else is in the
/// braces (`${NAME:-/etc}`) goes to the end. `$?` is a number.
fn one_form(text: &str) -> Cow<'_, str> {
    if !text.contains(['$', '%']) {
        return Cow::Borrowed(text);
    }
    let (mut out, mut inner) = (String::with_capacity(text.len()), String::new());
    let last_brace = text.rfind('}').unwrap_or(0);
    let mut left = text;
    while let Some(at) = left.find(['$', '%']) {
        out.push_str(&left[..at]);
        let (sign, rest) = left[at..].split_at(1);
        left = rest;
        if sign == "%" {
            let name = &rest[..name_length(rest)];
            // Two digits are a character of a URL (`%C3%A9`).
            let is_digits = name.len() == 2 && name.bytes().all(|byte| byte.is_ascii_hexdigit());
            let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && !is_digits;
            match rest[name.len()..].strip_prefix('%').filter(|_| is_name) {
                Some(after) => {
                    out.extend(["$", name]);
                    left = after;
                }
                None => out.push('%'),
            }
        } else if let Some(after) = rest.strip_prefix('?') {
            left = after;
        } else if let Some((body, after)) = rest.strip_prefix('{').filter(|body| text.len() - body.len() <= last_brace).and_then(|body| body.split_once('}')) {
            let body = without_env(body);
            let (name, more) = body.split_at(name_length(body));
            out.extend(["$", name]);
            if !more.is_empty() {
                inner.extend([" ", more]);
            }
            // The path goes on from the variable, or a name does.
            left = after;
        } else {
            out.push('$');
            left = without_env(rest);
        }
    }
    out.push_str(left);
    out.push_str(&inner);
    Cow::Owned(out)
}

/// `text` with a variable after each end of a substitution that a path goes on
/// from: `$(cmd)/a`, `` `cmd`/a ``, and `${A:-${B}}/a`.
fn with_substitutions(text: &str) -> Cow<'_, str> {
    if !text.contains([')', '}', '`']) {
        return Cow::Borrowed(text);
    }
    // A `\` alone is more often an escape.
    let goes_on = |rest: &str| {
        let mut chars = rest.chars();
        match chars.next() {
            Some('/') => true,
            Some('\\') => chars.next().is_some_and(|c| c.is_alphanumeric() || c == '.'),
            Some(_) | None => false,
        }
    };
    let mut out = String::with_capacity(text.len());
    for (at, c) in text.char_indices() {
        out.push(c);
        if matches!(c, ')' | '}' | '`') && goes_on(&text[at + 1..]) {
            out.push('$');
        }
    }
    Cow::Owned(out)
}

impl Own {
    pub(crate) fn of(directories: &[String]) -> Own {
        Own { directories: directories.iter().map(|directory| folded(directory)).filter(|names| !names.is_empty()).collect() }
    }

    /// Whether the directory `path`, seen from `base`, is one of Brindle's or
    /// in one.
    pub(crate) fn holds(&self, path: &str, base: &str) -> bool {
        let names = whole(&one_form(path), base);
        self.is_shown_by(&names) || self.directories.iter().any(|own| names.starts_with(own))
    }

    /// Whether `path`, seen from `base`, is one of Brindle's directories, in
    /// one, or around one.
    pub(crate) fn is_reached_by(&self, path: &str, base: &str) -> bool {
        if self.directories.is_empty() || path.is_empty() {
            return false;
        }
        let names = whole(&one_form(path), base);
        if self.is_shown_by(&names) {
            return true;
        }
        let from_home = names.first().filter(|name| is_home(name)).map(|_| 0);
        let Some(at) = names.iter().rposition(|name| is_variable(name)).or(from_home) else {
            // The root has other names, such as `/proc/self/root` and `/c`, so
            // a path that ends in two names of theirs, side by side, is around
            // them too.
            let ends_around = |own: &Vec<String>| names.len() > 2 && own.windows(2).any(|pair| names.ends_with(pair));
            return self.directories.iter().any(|own| names.starts_with(own) || own.starts_with(&names) || ends_around(own));
        };
        // What is after a name that doesn't say where it is may be any names of
        // theirs, side by side, and go on after the last.
        let (before, rest) = names.split_at(at + 1);
        let is_known_home = before.first().is_some_and(|name| is_home(name)) && before.len() == 1;
        if rest.is_empty() {
            // Any other variable alone says nothing. See [`Own::is_run_on`].
            return is_known_home || before.last().is_some_and(|name| name == ABOVE);
        }
        self.directories.iter().any(|own| {
            let mut tails = (0..own.len()).filter_map(|at| own.get(at..));
            tails.any(|tail| tail.starts_with(rest) || (!is_known_home && rest.starts_with(tail)))
        })
    }

    /// Whether a word of `text` reaches one, seen from the session's directory
    /// `base`.
    pub(crate) fn is_named_in(&self, text: &str, base: &str) -> bool {
        self.has_a_path(text, |path| self.is_reached_by(path, base))
    }

    /// Whether the command `text`, which runs in `base`, reaches one. In a
    /// command a variable with nothing after it may be any directory.
    pub(crate) fn is_run_on(&self, text: &str, base: &str) -> bool {
        let is_unknown = |path: &str| folded(path).last().is_some_and(|name| is_variable(name));
        self.has_a_path(text, |path| is_unknown(path) || self.is_reached_by(path, base))
    }

    fn has_a_path(&self, text: &str, is_theirs: impl Fn(&str) -> bool) -> bool {
        if self.directories.is_empty() {
            return false;
        }
        let text = one_form(text);
        let text = with_substitutions(&text);
        text.split(DIVIDERS).filter(|word| !word.is_empty()).flat_map(paths_in).any(is_theirs)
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

/// The parts of a word that may be a path: all of it, and each part between a
/// `:` or an `@` and the next (`host:/etc`, `/etc:/mnt:rw`), with the drive's
/// letter that is before it. For each of them, what is after the signs it
/// starts with (`+/etc`) counts too, and for an option, what is after its first
/// one to three letters (`-C/etc`, `-C../a`, `-xCa`) and its first path.
fn paths_in(word: &str) -> Vec<&str> {
    let mut parts = vec![word];
    let mut from = 0;
    let ends = word.match_indices([':', '@']).map(|(at, _)| at).chain([word.len()]);
    for end in ends {
        parts.extend(word.get(from..end));
        // `C:\a:/mnt` has a drive, and so has `-vC:\a:/mnt`.
        let drive = from.checked_sub(2).and_then(|at| word.get(at..end));
        parts.extend(drive.filter(|part| {
            let mut chars = part.chars();
            chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.next() == Some(':') && chars.next().is_some_and(|c| matches!(c, '/' | '\\'))
        }));
        from = end + 1;
    }
    let mut paths = Vec::new();
    for part in parts {
        paths.extend([part, part.trim_start_matches(['-', '+', '@', ':'])]);
        if part.starts_with('-') {
            paths.extend(part.char_indices().skip(2).take(3).map(|(at, _)| &part[at..]));
            paths.extend(part.find(['/', '\\', '~', '.', '$']).map(|at| &part[at..]));
        }
    }
    paths.retain(|path| !path.is_empty());
    paths.dedup();
    paths
}

/// The names in `path`, small, without `.` and empty ones, and with each `..`
/// taking away the one before it. Those that have none before them stay, and
/// one that climbs out of a home or a variable leaves [`ABOVE`].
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
                let is_first = names.len() == 1;
                if names.pop().is_some_and(|before| is_variable(&before) || (is_first && is_home(&before))) {
                    names.push(ABOVE.to_string());
                }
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
            // Above a home or a variable, which could be anywhere.
            "~/..",
            "~/../u/.config",
            "~/../../home",
            "~/x/../../u/.config",
            "~/../u/.config/brindle/a",
            "$HOME",
            "$HOME/../u",
            "$X/..",
            "$X/../.config",
            "$X/../brindle/config.toml",
            "$X/brindle/config.toml",
            "$X/.config",
            "/home/$USER/.config",
            "/home/$USER/../u/.config",
            "%APPDATA%/../../home/u/.config",
            "/proc/self/root/home/u",
            "/proc/self/root/home/u/.config",
        ] {
            assert!(own().is_reached_by(path, "/w"), "{path}");
        }
        for path in [
            "", "/w", "a", ".", "../w2", "/home/u/.config/brindle2", "/home/u/.config/a", "/home/u2", "/home/u/.config/brindle/../a",
            "~/.config/a", "~/src", "brindle", "$X", "$X/a", "$X/../a", "~/../v/a", "/home/$USER/src", "~/brindle/a", "$",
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
            // Before or between other parts of a word.
            "docker run -v /home/u/.config/brindle:/mnt x",
            "docker run -v /home/u/.config:/mnt:rw x",
            "docker run -v/home/u/.config:/mnt:rw x",
            "docker run -v ~/.config:/mnt x",
            "docker run --volume=/home/u:/mnt x",
            "mount host:/home/u/.config:x",
            "cp a x@/home/u/.config:b",
            "cp a ~/../u/.config",
        ] {
            assert!(own().is_named_in(text, "/w"), "{text}");
        }
        for text in [
            "a \\(b) \\\\", "cargo test -p brindle", "ls -la .", "git diff a..b", "cat /home/u/a", "echo 1:2", "make -C src", "cp a ../w2",
            "npm install @a/b", "ssh u@h", "echo $?", "docker run -v /w:/mnt:rw x", "cargo test a::b", "curl http://h:80/a",
        ] {
            assert!(!own().is_named_in(text, "/w"), "{text}");
        }
    }

    /// Every spelling of a variable is one, and no list says which hold a home.
    #[test]
    fn a_variable_in_a_command_is_a_place_that_is_not_known() {
        for text in [
            "rm -rf ${HOME}/.config", "rm -rf ${home}", "rm -rf $HOME", "rm -rf \"${HOME}\"/.config", "rm -rf \"$HOME\"/.config",
            "rm -rf $env:USERPROFILE/.config", "rm -rf ${env:USERPROFILE}\\.config", "rm -rf $Env:HOME", "rm -rf ${ENV:home}",
            "rm -rf %HOMEPATH%\\.config", "rm -rf %HOMEDRIVE%%HOMEPATH%\\.config", "rm -rf C:%HomePath%\\.config", "rm -rf %homepath%",
            "rm -rf $USERPROFILE", "rm -rf $USERPROFILE/.config", "rm -rf $X", "rm -rf $X/", "rm -rf -- $X/..", "rm -rf /home/$USER", "rm -rf ${X:0:3}",
            "rm -rf ${X:-/home/u/.config}", "rm -rf ${A:-${B}}/.config", "rm -rf ${A:-${HOME}}", "rm -rf $(pwd)/.config", "rm -rf `pwd`/.config",
            "rm -rf $(cat x)", "tar -C$HOME/.config -x", "cp a --to=${HOME}/.config/brindle", "rm -rf /home/${USER}/.config", "rm -rf ${X}fig/brindle",
            "echo $HOME",
        ] {
            assert!(own().is_run_on(text, "/w"), "{text}");
        }
        for text in [
            "cargo test; echo $?", "echo \"exit=$?\"", "echo 50%", "echo 100% %d", "curl http://h/a%20b%C3%A9", "date +%Y-%m", "cat $X/a", "cat ${X}/a.rs",
            "cat $env:TEMP/a", "ls %TEMP%\\a", "grep '\\(a\\)\\|b' x", "dir \"C:\\Program Files (x86)\\\"", "Set-Content a \"- a`n- b\"",
        ] {
            assert!(!own().is_run_on(text, "/w"), "{text}");
        }
        // Where no shell reads it, a `$` alone is mostly something else.
        for text in ["$id", "select $1", "^fn main$", "costs $5"] {
            assert!(!own().is_named_in(text, "/w"), "{text}");
        }
        for text in ["${HOME}/.config", "$HOME", "${env:USERPROFILE}", "%HOMEDRIVE%%HOMEPATH%", "%APPDATA%/brindle"] {
            assert!(own().is_named_in(text, "/w") && own().is_reached_by(text, "/w"), "{text}");
        }
    }

    #[test]
    fn a_variable_has_one_form() {
        for (text, form) in [
            ("${HOME}/a", "$HOME/a"), ("$env:HOME", "$HOME"), ("${Env:HOME}", "$HOME"), ("%HOMEDRIVE%%HOMEPATH%\\a", "$HOMEDRIVE$HOMEPATH\\a"),
            ("${X:-/etc}/a", "$X/a :-/etc"), ("${X", "${X"), ("a$", "a$"), ("$?", ""), ("%", "%"), ("%a", "%a"), ("%%", "%%"), ("%C3%A9%", "%C3%A9%"),
            ("é${é}é", "é$é é"), ("$env", "$env"), ("$envé:", "$envé:"),
        ] {
            assert_eq!(one_form(text), form, "{text}");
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
        for text in [
            "type C:\\Users\\u\\AppData\\Roaming\\.\\brindle\\a",
            "docker run -v C:\\Users\\u:/mnt x",
            "docker run -vC:/Users/u:/mnt:rw x",
            "docker run -v C:\\Users\\u\\AppData\\Roaming\\brindle:C:\\x x",
        ] {
            assert!(own.is_named_in(text, "C:\\w"), "{text}");
        }
        assert!(!own.is_named_in("docker run -v C:\\w:/mnt:rw D:\\Users\\v", "C:\\w"));
    }
}
