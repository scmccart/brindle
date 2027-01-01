//! Whether a request may reach Brindle's own files (OpenSpec change
//! `agents-permission-rules`, decision 9), by what its texts say.
//!
//! **This is the second line of defence.** The first is that nothing is allowed
//! without a rule that matches, so a command that writes these files is asked
//! about, unless a person's own rule is wide enough for it. This catches the
//! plain spellings of a path that such a rule would let through. It isn't, and
//! can't be, a list of every way to write one in a command: a link, a script, a
//! variable with the whole path in it, an escape (`.conf\ig`), and a glob
//! (`.conf?g`) all get by. So does a directory changed on the way
//! (`cd ~; rm -r .conf*`) in a command that can't be divided into parts. In
//! one that can, each part is looked at from every directory that it may run
//! in ([`crate::parts`]).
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
/// `${NAME}`, `$env:NAME`, `${env:NAME}`, and `%NAME%`. `$?` is a number.
///
/// `None` when braces hold anything else than a name: `${NAME:-/etc}` may be
/// any path, and whoever asks has to take it for one of Brindle's.
fn one_form(text: &str) -> Option<Cow<'_, str>> {
    if !text.contains(['$', '%']) {
        return Some(Cow::Borrowed(text));
    }
    let mut out = String::with_capacity(text.len());
    let last_brace = text.rfind('}').unwrap_or(0);
    let mut left = text;
    // Whether the word so far is a URL's.
    let mut is_url = false;
    while let Some(at) = left.find(['$', '%']) {
        let before = &left[..at];
        let (starts_here, word) = before.rfind(DIVIDERS).map_or((false, before), |at| (true, &before[at..]));
        is_url = (is_url && !starts_here) || word.contains("://");
        out.push_str(before);
        let (sign, rest) = left[at..].split_at(1);
        left = rest;
        if sign == "%" {
            let end = rest.bytes().take_while(|byte| byte.is_ascii_alphanumeric() || b"_()".contains(byte)).count();
            let name = &rest[..end];
            // There, two digits are a character (`%C3%A9`).
            let is_digits = is_url && name.len() >= 2 && name.bytes().take(2).all(|byte| byte.is_ascii_hexdigit());
            match rest[end..].strip_prefix('%').filter(|_| !name.is_empty() && !is_digits) {
                Some(after) => {
                    out.push('$');
                    out.extend(name.split(['(', ')']));
                    left = after;
                }
                None => out.push('%'),
            }
        } else if let Some(after) = rest.strip_prefix('?') {
            left = after;
        } else if let Some((body, after)) = rest.strip_prefix('{').filter(|body| text.len() - body.len() <= last_brace).and_then(|body| body.split_once('}')) {
            let body = without_env(body);
            if body.is_empty() || name_length(body) < body.len() {
                return None;
            }
            out.extend(["$", body]);
            left = after;
        } else {
            out.push('$');
            left = without_env(rest);
        }
    }
    out.push_str(left);
    Some(Cow::Owned(out))
}

/// `text` with a variable after each end of a substitution that a path goes on
/// from: `$(cmd)/a`, `` `cmd`/a ``, and `{a,b}/a`.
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

/// A path as it is compared: with each variable in one form, and in small
/// letters. Every path goes through here, what it is seen from included, and
/// one that can't be read ([`one_form`]) counts as Brindle's.
struct Read(String);

impl Read {
    fn of(path: &str, on_windows: bool) -> Option<Read> {
        Some(Read::small(&one_form(path)?, on_windows))
    }

    /// A path whose variables are in one form. `on_windows` is for one that
    /// may be Git Bash's, in which `/c/a` is `c:/a`. Which shell reads it
    /// doesn't matter here. `/c` alone stays what it is, or every `cmd /c …`
    /// would reach the drive's root.
    fn small(path: &str, on_windows: bool) -> Read {
        let path = command::lower(path);
        let drive = match path.as_bytes() {
            [b'/', letter, b'/', ..] if on_windows && letter.is_ascii_alphabetic() => path.get(1..2).zip(path.get(2..)),
            _ => None,
        };
        Read(drive.map(|(letter, rest)| format!("{letter}:{rest}")).unwrap_or(path))
    }

    /// Its names from where it starts, which is `base` when it is relative.
    /// Above the root is the root.
    fn from<'t>(&'t self, base: &Base<'t>) -> Vec<&'t str> {
        let path = self.0.as_str();
        // On Unix, a `\` alone is an escape, and not the root.
        let is_rooted = path.starts_with('/') || (path.starts_with('\\') && !base.is_unix);
        let is_whole = is_rooted || path.starts_with(SOMEWHERE) || path.chars().nth(1) == Some(':');
        let mut names = if is_whole { Vec::new() } else { base.names.clone() };
        fold(&mut names, path);
        let above = names.iter().take_while(|name| **name == "..").count();
        names.drain(..above);
        names
    }
}

/// The directory that relative paths are seen from, read once for all of them.
struct Base<'t> {
    names: Vec<&'t str>,
    is_unix: bool,
}

impl<'t> Base<'t> {
    fn of(read: &'t Read) -> Base<'t> {
        let mut names = Vec::new();
        fold(&mut names, &read.0);
        Base { names, is_unix: read.0.starts_with('/') }
    }
}

/// The most names of a command's directory. Each word of the command is seen
/// from it, so a longer one is taken for theirs and not looked at.
const DEEP: usize = 100;

/// Whether `names` start with those of `own`.
fn starts_with(names: &[&str], own: &[String]) -> bool {
    names.len() >= own.len() && names.iter().zip(own).all(|(name, own)| name == own)
}

/// Whether what follows a name that doesn't say where it is may lead to `own`:
/// to any names of it, side by side, or past the last.
fn may_go_on_to(rest: &[&str], own: &[String], and_past_it: bool) -> bool {
    let mut tails = (0..own.len()).filter_map(|at| own.get(at..));
    tails.any(|tail| {
        let is_on_the_way = rest.len() <= tail.len() && rest.iter().zip(tail).all(|(name, own)| name == own);
        is_on_the_way || (and_past_it && starts_with(rest, tail))
    })
}

impl Own {
    pub(crate) fn of(directories: &[String]) -> Own {
        // These are whole paths, and no shell reads them.
        let names = |directory: &String| Base::of(&Read(command::lower(directory))).names.into_iter().map(str::to_string).collect();
        Own { directories: directories.iter().map(names).filter(|names: &Vec<String>| !names.is_empty()).collect() }
    }

    /// Whether the directory `path`, seen from the session's directory `cwd`,
    /// is one of Brindle's or in one.
    pub(crate) fn holds(&self, path: &str, cwd: &str) -> bool {
        self.is_theirs(path, cwd, |path, base| self.is_around(&path.from(base)))
    }

    /// Whether `holds` for `path` and what it is seen from. It isn't asked for
    /// one that can't be read, which counts.
    fn is_theirs(&self, path: &str, cwd: &str, holds: impl FnOnce(&Read, &Base<'_>) -> bool) -> bool {
        if self.directories.is_empty() {
            return false;
        }
        match (Read::of(path, !cwd.starts_with('/')), Read::of(cwd, false)) {
            (Some(path), Some(cwd)) => holds(&path, &Base::of(&cwd)),
            (None, _) | (_, None) => true,
        }
    }

    /// Whether one of them holds the place of `names`.
    fn is_around(&self, names: &[&str]) -> bool {
        let after_a_variable = names.iter().rposition(|name| is_variable(name)).and_then(|at| names.get(at + 1..));
        let may_be_in = |own: &Vec<String>| {
            after_a_variable.is_some_and(|rest| (0..own.len()).filter_map(|at| own.get(at..)).any(|tail| starts_with(rest, tail)))
        };
        self.is_shown_by(names) || self.directories.iter().any(|own| starts_with(names, own) || may_be_in(own))
    }

    /// Whether `path`, seen from the session's directory `cwd`, is one of
    /// Brindle's directories, in one, or around one.
    pub(crate) fn is_reached_by(&self, path: &str, cwd: &str) -> bool {
        self.is_theirs(path, cwd, |path, base| self.is_reached_from(path, base))
    }

    fn is_reached_from<'t>(&self, path: &'t Read, base: &Base<'t>) -> bool {
        if path.0.is_empty() {
            return false;
        }
        let names = path.from(base);
        if self.is_shown_by(&names) {
            return true;
        }
        let from_home = names.first().filter(|name| is_home(name)).map(|_| 0);
        let Some(at) = names.iter().rposition(|name| is_variable(name)).or(from_home) else {
            // The root has other names, such as `/proc/self/root` and `/c`, so
            // a path that ends in two names of theirs, side by side, is around
            // them too.
            let ends_around = |own: &Vec<String>| {
                let end = names.len().checked_sub(2).filter(|before| *before > 0).and_then(|at| names.get(at..));
                end.is_some_and(|end| own.windows(2).any(|pair| starts_with(end, pair)))
            };
            let is_above = |own: &Vec<String>| names.len() <= own.len() && names.iter().zip(own).all(|(name, own)| name == own);
            return self.directories.iter().any(|own| starts_with(&names, own) || is_above(own) || ends_around(own));
        };
        // What is after a name that doesn't say where it is may be any names of
        // theirs, side by side, and go on after the last.
        let (before, rest) = names.split_at(at + 1);
        let is_known_home = before.first().is_some_and(|name| is_home(name)) && before.len() == 1;
        if rest.is_empty() {
            // Any other variable alone says nothing. See [`Own::is_run_on`].
            return is_known_home || before.last().is_some_and(|name| *name == ABOVE);
        }
        self.directories.iter().any(|own| may_go_on_to(rest, own, !is_known_home))
    }

    /// Whether a word of `text` reaches one, seen from the session's directory
    /// `cwd`.
    pub(crate) fn is_named_in(&self, text: &str, cwd: &str) -> bool {
        self.is_theirs("", cwd, |_, base| has_a_path(text, base, |path| self.is_reached_from(path, base)))
    }

    /// Whether the command `text` reaches one, or runs in one. Its words are
    /// paths from its `directory`, which may itself be one from the session's
    /// `cwd`. In a command a variable with nothing after it may be any
    /// directory.
    pub(crate) fn is_run_on(&self, text: &str, directory: Option<&str>, cwd: &str) -> bool {
        self.is_theirs(directory.unwrap_or_default(), cwd, |directory, base| {
            let names = directory.from(base);
            let is_unknown = |names: &[&str]| names.last().is_some_and(|name| is_variable(name));
            // There, any name is one of its files.
            if names.len() > DEEP || is_unknown(&names) || self.is_around(&names) {
                return true;
            }
            let there = Base { names, is_unix: base.is_unix };
            has_a_path(text, base, |path| is_unknown(&Base::of(path).names) || self.is_reached_from(path, &there))
        })
    }

    /// Whether `names` hold the last two names of one, side by side, so that
    /// `~/.config/brindle` shows it as well as `/home/u/.config/brindle` does.
    fn is_shown_by(&self, names: &[&str]) -> bool {
        self.directories.iter().any(|own| {
            let tail = &own[own.len().saturating_sub(2)..];
            names.windows(tail.len()).any(|pair| starts_with(pair, tail))
        })
    }
}

/// Whether a path in `text` `is_theirs`, or `text` can't be read.
fn has_a_path(text: &str, session: &Base<'_>, is_theirs: impl Fn(&Read) -> bool) -> bool {
    let Some(text) = one_form(text) else {
        return true;
    };
    let text = with_substitutions(&text);
    // Its variables are read by now, and a part of a word doesn't show whether
    // it is a URL's.
    text.split(DIVIDERS).filter(|word| !word.is_empty()).flat_map(paths_in).any(|path| is_theirs(&Read::small(path, !session.is_unix)))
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

/// Goes on from `names` with those in `path`, without `.` and empty ones, and
/// with each `..` taking away the one before it. Those that have none before
/// them stay, and one that climbs out of a home or a variable leaves
/// [`ABOVE`].
fn fold<'t>(names: &mut Vec<&'t str>, path: &'t str) {
    for name in path.split(['/', '\\']) {
        // Windows drops dots and spaces at a name's end. A name of more than
        // two dots, as in `./...`, is one all the same.
        let name = name.trim_end_matches(' ');
        let short = name.trim_end_matches(['.', ' ']);
        match if short.is_empty() { name } else { short } {
            "" | "." | "?" => {}
            ".." if names.last().is_some_and(|before| *before != "..") => {
                let is_first = names.len() == 1;
                if names.pop().is_some_and(|before| is_variable(before) || (is_first && is_home(before))) {
                    names.push(ABOVE);
                }
            }
            name => names.push(name),
        }
    }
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
            assert!(own().is_run_on(text, None, "/w"), "{text}");
        }
        for text in [
            "cargo test; echo $?", "echo \"exit=$?\"", "echo 50%", "echo 100% %d", "curl http://h/a%20b%C3%A9", "date +%Y-%m", "cat $X/a", "cat ${X}/a.rs",
            "cat $env:TEMP/a", "ls %TEMP%\\a", "grep '\\(a\\)\\|b' x", "dir \"C:\\Program Files (x86)\\\"", "Set-Content a \"- a`n- b\"",
        ] {
            assert!(!own().is_run_on(text, None, "/w"), "{text}");
        }
        // The directory it runs in is read the same way, whoever gives it, and
        // one that is too deep to look at counts.
        for directory in ["$X", "%CD%", "${X:-b}", "%USERPROFILE%\\.config\\brindle", "$X/brindle", "$X/..", ".config/../../u/.config/brindle"] {
            assert!(own().is_run_on("ls a", Some(directory), "/home/v"), "{directory}");
        }
        for directory in ["%USERPROFILE%\\.config", "${X}/.config", "$XDG_CONFIG_HOME/."] {
            assert!(own().is_run_on("rm brindle/a", Some(directory), "/w"), "{directory}");
        }
        assert!(own().is_named_in("rm brindle/a", "%USERPROFILE%/.config") && own().holds("a", "$X/brindle"));
        assert!(!own().is_run_on("ls a", Some("$X/a"), "/w") && !own().is_run_on("ls a", Some("a/b"), "/w"));
        assert!(!own().is_run_on("ls", Some(&"a/".repeat(DEEP - 1)), "/w") && own().is_run_on("ls", Some(&"a/".repeat(DEEP)), "/w"));
        // Where no shell reads it, a `$` alone is mostly something else.
        for text in ["$id", "select $1", "^fn main$", "costs $5"] {
            assert!(!own().is_named_in(text, "/w"), "{text}");
        }
        for text in ["${HOME}/.config", "$HOME", "${env:USERPROFILE}", "%HOMEDRIVE%%HOMEPATH%", "%APPDATA%/brindle"] {
            assert!(own().is_named_in(text, "/w") && own().is_reached_by(text, "/w"), "{text}");
        }
    }

    /// What stands beside a variable's name in its braces may be any path, so
    /// a text with it isn't read, and counts.
    #[test]
    fn braces_that_hold_more_than_a_name_are_not_read() {
        for path in ["${X:-/home/u/.config/brindle}/config.toml", "${X:-/etc}/a", "a/${X#b}", "${X:0:3}/a", "${#X}", "${}", "${é}", "${A:-${B}}"] {
            assert!(own().is_reached_by(path, "/w") && own().is_reached_by("a", path), "{path}");
            assert!(own().holds(path, "/w") && own().is_named_in(&format!("a {path}"), "/w"), "{path}");
            assert!(own().is_run_on(&format!("cat {path}"), None, "/w"), "{path}");
            assert!(own().is_run_on("cat config.toml", Some(path), "/w") && own().is_run_on("ls", None, path), "{path}");
        }
        for path in ["${X}/a", "${env:X}/a", "a/{b}/c", "${X"] {
            assert!(!own().is_reached_by(path, "/w"), "{path}");
        }
        assert!(!Own::of(&[]).is_reached_by("${X:-a}", "/w") && !Own::of(&[]).is_run_on("cat ${X:-a}", None, "/w"));
    }

    #[test]
    fn a_variable_has_one_form() {
        for (text, form) in [
            ("${HOME}/a", "$HOME/a"), ("$env:HOME", "$HOME"), ("${Env:HOME}", "$HOME"), ("%HOMEDRIVE%%HOMEPATH%\\a", "$HOMEDRIVE$HOMEPATH\\a"),
            ("${X", "${X"), ("a$", "a$"), ("$?", ""), ("%", "%"), ("%a", "%a"), ("%%", "%%"), ("%CD%", "$CD"), ("%cd%\\..", "$cd\\.."), ("%ProgramFiles(x86)%\\a", "$ProgramFilesx86\\a"),
            // Two hexadecimal digits are a character in a URL, and there alone.
            ("https://h/%C3%A9", "https://h/%C3%A9"), ("https://h/%C3%A9 %C3%A9", "https://h/%C3%A9 $C3A9"), ("a://%X%", "a://$X"),
            ("é${e}é", "é$eé"), ("$env", "$env"), ("$envé:", "$envé:"),
        ] {
            assert_eq!(one_form(text).as_deref(), Some(form), "{text}");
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
        assert_eq!(Base::of(&Read("a/.../b".into())).names, ["a", "...", "b"]);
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
            "/c/Users/u",
            "/C/Users",
            "/c/",
        ] {
            assert!(own.is_reached_by(path, "C:\\w"), "{path}");
        }
        // A switch, another drive, and a directory of a Linux session.
        for (path, cwd) in [("/c", "C:\\w"), ("/d/Users", "C:\\w"), ("/d/", "C:\\w"), ("/c/w", "C:\\w"), ("/c/Users", "/w")] {
            assert!(!own.is_reached_by(path, cwd), "{path} in {cwd}");
        }
        assert!(own.is_run_on("rm -r u", Some("/c/Users"), "C:\\w") && own.is_run_on("tar -C/c/Users/u a", None, "C:\\w"));
        assert!(!own.is_run_on("cmd /c dir", None, "C:\\w"));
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
