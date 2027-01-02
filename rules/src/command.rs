//! What a command's text says (OpenSpec change `agents-permission-rules`,
//! decision 4): a strict reading to allow with, [`simple_words`], and a loose
//! one to deny with, [`mentions`].
//!
//! A request mostly doesn't say which shell its command is for, so one reading
//! serves bash, PowerShell, and `cmd`: a command is simple only when all three
//! run one program from it, with the words that are written. A shell that is
//! known adds one thing, on Windows only: a `\` that it leaves alone
//! ([`takes_backslashes`]). Whatever is in doubt isn't simple, and a person is
//! asked.

use std::ops::Range;

use crate::path::{self, Style};
use crate::shell::{Shell, Written};

/// The one thing that isn't a word and that a simple command may end with:
/// errors go where the output goes.
pub(crate) const ERRORS_TOO: &str = "2>&1";

/// The words of `command`, without their quotes, when it is one simple
/// command.
///
/// They are divided by spaces and made of ASCII letters, digits, and
/// `_-./:=,@+`. A word after the first may stand in quotes, with spaces in it
/// too. No shell starts something else for any of these (zsh reads `=ls` as
/// the path of `ls`, which is the same program). The
/// first word takes no quotes: PowerShell reads a quoted one as a text, and
/// `cmd` takes `'` as a part of the name.
pub(crate) fn simple_words(command: &str, written: Written) -> Option<Vec<&str>> {
    let spoken = command.trim_end_matches(' ');
    let spoken = match spoken.strip_suffix(ERRORS_TOO) {
        Some(before) => before.strip_suffix(' ')?,
        None => spoken,
    };
    let mut words = Vec::new();
    let mut rest = spoken.trim_matches(' ');
    while let Some(first) = rest.chars().next() {
        let (word, after) = if matches!(first, '"' | '\'') {
            let (word, after) = rest[1..].split_once(first)?;
            let quoted = word.chars().all(|c| matches!(c, ' ' | '\\') || is_plain(c)) && word.chars().any(is_plain);
            if words.is_empty() || !quoted || !takes_backslashes(word, Some(first), written) {
                return None;
            }
            (word, after)
        } else {
            let (word, after) = rest.split_at(rest.find(' ').unwrap_or(rest.len()));
            // PowerShell takes `sub\x` for a command of the module `sub`.
            let plain = word.chars().all(|c| (c == '\\' && !words.is_empty()) || is_plain(c));
            if !plain || !takes_backslashes(word, None, written) {
                return None;
            }
            (word, after)
        };
        // A quote that ends inside a word makes it longer: `"a"b` is `ab`.
        if !after.is_empty() && !after.starts_with(' ') {
            return None;
        }
        if written.on_windows && may_name_another_computer(word) {
            return None;
        }
        words.push(word);
        rest = after.trim_start_matches(' ');
    }
    (!words.is_empty()).then_some(words)
}

fn is_plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_-./:=,@+".contains(c)
}

/// Whether `word` has two dividers side by side, in any mix. On Windows that
/// may name another computer, which Windows signs in to with the user's
/// credentials as soon as a program looks at the path, and it may stand after
/// any sign (`-Path://host/share`).
///
/// The two after a URL's scheme don't count. The scheme has two letters or
/// more, since one is a drive, and starts the word or follows a `=`, or
/// `-Path:` would be one. `file:` is none: its host is another computer too.
fn may_name_another_computer(word: &str) -> bool {
    let is_divider = |byte: &u8| matches!(byte, b'/' | b'\\');
    let bytes = word.as_bytes();
    let pairs = bytes.windows(2).enumerate().filter(|(_, pair)| pair.iter().all(is_divider));
    let follows_a_scheme = |at: usize| {
        let before = word.get(..at).and_then(|before| before.strip_suffix(':')).unwrap_or_default();
        let scheme = before.rsplit('=').next().unwrap_or_default();
        scheme.len() >= 2 && scheme.bytes().all(|byte| byte.is_ascii_alphabetic()) && !scheme.eq_ignore_ascii_case("file")
    };
    pairs.into_iter().any(|(at, pair)| pair != b"//" || !follows_a_scheme(at))
}

/// Whether a program gets each `\` in `word` as it is written, where the word
/// stands in `quotes` or in none (the change's decision 3).
fn takes_backslashes(word: &str, quotes: Option<char>, written: Written) -> bool {
    if !word.contains('\\') {
        return true;
    }
    match written {
        // On another host it is a part of a name, or an escape, and a shell
        // that isn't known may read it as one.
        Written { on_windows: false, .. } | Written { shell: Shell::Unknown, .. } => false,
        // PowerShell has no escape by it. 5.1 doesn't double one at the end of
        // a quoted word, where the program reads `\"`.
        Written { shell: Shell::PowerShell, on_windows: true } => !(quotes.is_some() && word.ends_with('\\')),
        // In double quotes, bash escapes by it only what is no letter and no
        // digit. Anything else isn't taken, whether it would be safe or not.
        Written { shell: Shell::Bash, on_windows: true } => {
            quotes == Some('"') && word.split('\\').skip(1).all(|after| after.starts_with(|c: char| c.is_ascii_alphanumeric()))
        }
    }
}

/// The words that a rule gives [`runs`], when a simple command can start with
/// them. The errors' [`ERRORS_TOO`] isn't one: it is never in the first words.
/// A `\` may stand where any command's may, and so may two `/`.
pub(crate) fn first_words(text: &str) -> Option<Vec<String>> {
    let on_windows = Written { shell: Shell::PowerShell, on_windows: true };
    let elsewhere = Written { shell: Shell::Unknown, on_windows: false };
    let words = if text.contains('>') { None } else { simple_words(text, on_windows).or_else(|| simple_words(text, elsewhere)) }?;
    Some(words.into_iter().map(str::to_owned).collect())
}

/// Whether a command is one simple command that starts with a rule's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Runs {
    Yes,
    /// It is another command, as far as a text can say.
    No,
    /// It isn't simple, or it may be the same by another text: the program
    /// stands in it in another way ([`names_program`]), or the words after it
    /// do, in another order or by another name of an option.
    InDoubt,
}

/// Whether `command` starts with `words`, of which there is one at least.
pub(crate) fn runs(command: &str, words: &[String], written: Written) -> Runs {
    let (Some(given), Some((program, _))) = (simple_words(command, written), words.split_first()) else {
        return Runs::InDoubt;
    };
    let same = given.iter().zip(words).take_while(|(given, wanted)| is_one(given, wanted, written)).count();
    let doubt = match (given.get(same..).unwrap_or_default(), words.get(same..).unwrap_or_default()) {
        (_, []) => return Runs::Yes,
        // The program alone, or with fewer words.
        ([], _) => false,
        (given, _) if same == 0 => given.iter().any(|word| names_program(word, program_name(program))),
        (given, words) => stand_later(given, words, written),
    };
    if doubt { Runs::InDoubt } else { Runs::No }
}

/// Whether a command's word is a rule's. On Windows, so are two ways to write
/// one path: on a drive, or with the other divider, which is in no file's name
/// there. That isn't said of what starts with a divider (a switch), of what
/// has a `:` (a URL), or of what has a space: that may be a text of another
/// shell, where a `\` is an escape.
fn is_one(given: &str, wanted: &str, written: Written) -> bool {
    given == wanted
        || written.on_windows
            && (path::is_one_on_a_drive(given, wanted, written.paths())
                || !given.starts_with(['/', '\\']) && !given.contains([':', ' ']) && is_one_but_for_dividers(given, wanted, |a, b| a == b))
}

/// Whether two texts are one when `\` is `/`, by `same` for any other byte.
fn is_one_but_for_dividers(left: &str, right: &str, same: fn(&u8, &u8) -> bool) -> bool {
    let divides = |byte: &u8| matches!(byte, b'/' | b'\\');
    left.len() == right.len() && left.bytes().zip(right.bytes()).all(|(a, b)| same(&a, &b) || divides(&a) && divides(&b))
}

/// Whether what a rule still wants after the same first words may be in the
/// rest of a command: an option before the next word (`git -C . push`), one of
/// the words further on (`git push origin --force`), or an option that the rule
/// wants next, which may have another name (`-f`). `git status` has none of
/// `push`, so it isn't `git push --force`. On Windows, a path that may be a
/// wanted one written in another way is looked at in the widest way.
fn stand_later(given: &[&str], words: &[String], written: Written) -> bool {
    let is_option = |word: &str| !word.starts_with(|c: char| c.is_ascii_alphanumeric());
    let may_be = |word: &str, part: &str| {
        word.eq_ignore_ascii_case(part)
            || written.on_windows
                && (is_one_but_for_dividers(word, part, u8::eq_ignore_ascii_case) || path::is_one_on_a_drive(word, part, Style::GitBash))
    };
    // One by one: the caller pays for each word over the whole command.
    let is_wanted = |part: &str| words.iter().any(|word| may_be(word, part));
    given.first().is_some_and(|word| is_option(word))
        || words.first().is_some_and(|word| is_option(word))
        || given.iter().any(|word| is_wanted(word) || parts(word).any(is_wanted))
}

/// Whether a program called `name` stands in `word`, for a program or a shell
/// that may start it: by its path (`/bin/rm`), in other letters, in a quoted
/// text, before a switch with no space (`del/q`), after `cmd`'s `@`, or at the
/// end of a switch (`cmd /cdel`, `env -Srm`).
fn names_program(word: &str, name: &str) -> bool {
    let is_name = |part: &str| program_name(part).eq_ignore_ascii_case(name);
    let ends_with_name = |switch: &str| {
        let switch = program_name(switch).as_bytes();
        switch.len().checked_sub(name.len()).is_some_and(|at| switch[at..].eq_ignore_ascii_case(name.as_bytes()))
    };
    // `--form` is a name of its own, and not `-f` with `orm` after it.
    let is_switch = |part: &str| part.starts_with(['-', '/']) && !part.starts_with("--");
    parts(word).any(is_name)
        || word.split(BESIDE_A_WORD).filter(|part| is_switch(part)).any(|part| {
            part.split(DIVIDERS).find(|piece| !piece.is_empty()).is_some_and(ends_with_name)
        })
}

/// What divides a path. A `\` is in a simple command's word only where it does
/// ([`takes_backslashes`]), so this needs no host.
const DIVIDERS: [char; 2] = ['/', '\\'];

/// What stands beside a word in another one, which may be a list, a value, or
/// a text of its own.
pub(crate) const BESIDE_A_WORD: [char; 5] = [' ', '=', ':', ',', '@'];

/// The words that may stand in one.
fn parts(word: &str) -> impl Iterator<Item = &str> {
    word.split(BESIDE_A_WORD).flat_map(|part| part.split(DIVIDERS))
}

/// The name of a program, without its directories and the end that Windows lets
/// a command leave out.
pub(crate) fn program_name(program: &str) -> &str {
    const ENDS: [&str; 5] = ["exe", "cmd", "bat", "com", "ps1"];
    let name = program.rsplit(DIVIDERS).next().unwrap_or(program);
    match name.rsplit_once('.') {
        Some((short, end)) if !short.is_empty() && ENDS.iter().any(|known| end.eq_ignore_ascii_case(known)) => short,
        Some(_) | None => name,
    }
}

/// `word` as [`mentions`] looks for it, when it is one: no spaces, and
/// nothing that a line can't show.
pub(crate) fn one_word(word: &str) -> Option<String> {
    let one = !word.is_empty() && !word.contains(|c: char| c.is_whitespace() || c.is_control());
    one.then(|| lower(word))
}

/// `text` with `/` for `\`, when it has one: the second look of `mentions`. It
/// finds all that the first one does.
pub(crate) fn with_one_divider(text: &str) -> Option<String> {
    text.contains('\\').then(|| text.replace('\\', "/"))
}

/// `text` with every letter small, each by itself. One that isn't ASCII takes
/// about ten times as long.
pub(crate) fn lower(text: &str) -> String {
    if text.is_ascii() { text.to_ascii_lowercase() } else { text.chars().flat_map(char::to_lowercase).collect() }
}

/// Whether `word` stands in `command` as a word of its own: with no letter,
/// digit, `_`, or `-` beside it. An end of it that is another sign needs
/// nothing beside it: `/etc` stands in `-C/etc`. Both are [`lower`]ed.
/// `pay` is called before each search from a place in the text, and ends them
/// by its error.
pub(crate) fn mentions<E>(command: &str, word: &str, pay: impl FnMut() -> Result<(), E>) -> Result<bool, E> {
    mentions_within(command, word, 0..command.len(), pay)
}

/// Whether a letter beside a word makes it another one.
pub(crate) fn joins(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
}

/// The same for a `word` that starts at one of the places `starts` of
/// `command`. What is before them still counts as what stands beside it.
pub(crate) fn mentions_within<E>(command: &str, word: &str, starts: Range<usize>, mut pay: impl FnMut() -> Result<(), E>) -> Result<bool, E> {
    let (first, last) = (joins(word.chars().next()), joins(word.chars().next_back()));
    let mut from = starts.start;
    loop {
        pay()?;
        let found = command.get(from..).and_then(|rest| rest.find(word)).map(|found| from + found);
        let Some(at) = found.filter(|at| *at < starts.end) else {
            return Ok(false);
        };
        let longer_before = first && joins(command[..at].chars().next_back());
        let longer_after = last && joins(command[at + word.len()..].chars().next());
        if !longer_before && !longer_after {
            return Ok(true);
        }
        // Two places can overlap: `a.a` stands in `xa.a.a`.
        from = at + command[at..].chars().next().map_or(1, char::len_utf8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn on(shell: Shell, on_windows: bool) -> Written {
        Written { shell, on_windows }
    }

    const POWERSHELL: Written = on(Shell::PowerShell, true);
    const GIT_BASH: Written = on(Shell::Bash, true);

    /// Every other shell and host, where no command may hold a `\`.
    const OTHERS: [Written; 4] =
        [on(Shell::Unknown, false), on(Shell::Unknown, true), on(Shell::PowerShell, false), on(Shell::Bash, false)];

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_string()).collect()
    }

    /// Each shell and host that reads `command` as the others do: all of them,
    /// but where it has a `\`, or what may name another computer to Windows.
    fn alike(command: &str) -> impl Iterator<Item = Written> {
        let on_linux_only = command.split(' ').any(may_name_another_computer);
        let all = OTHERS.into_iter().chain([POWERSHELL, GIT_BASH]);
        let has_backslash = command.contains('\\');
        all.filter(move |written| !has_backslash && !(written.on_windows && on_linux_only))
    }

    /// For what every shell on every host has to read in one way.
    #[track_caller]
    fn simple_words(command: &str) -> Option<Vec<&str>> {
        let read = super::simple_words(command, OTHERS[0]);
        for written in alike(command) {
            assert_eq!(super::simple_words(command, written), read, "{command:?} for {written:?}");
        }
        read
    }

    #[track_caller]
    fn runs(command: &str, words: &[String]) -> Runs {
        let answer = super::runs(command, words, OTHERS[0]);
        for written in alike(command) {
            assert_eq!(super::runs(command, words, written), answer, "{command:?} for {written:?}");
        }
        answer
    }

    fn mentioned(command: &str, word: &str) -> bool {
        let word = one_word(word).expect("a word");
        mentions(&lower(command), &word, || Ok::<(), ()>(())).expect("no end")
    }

    #[test]
    fn a_simple_command_is_its_words() {
        for (command, wanted) in [
            ("cargo", &["cargo"][..]),
            ("cargo test", &["cargo", "test"]),
            ("  cargo   test ", &["cargo", "test"]),
            ("cargo test 2>&1", &["cargo", "test"]),
            ("cargo test   2>&1  ", &["cargo", "test"]),
            ("cargo test -p app --test=a,b +nightly", &["cargo", "test", "-p", "app", "--test=a,b", "+nightly"]),
            ("git show origin/main:src/a_b.rs user@host", &["git", "show", "origin/main:src/a_b.rs", "user@host"]),
            ("ls \"C:/a b\" 'c d' \"e\"", &["ls", "C:/a b", "c d", "e"]),
            ("FOO=1 cargo test", &["FOO=1", "cargo", "test"]),
        ] {
            assert_eq!(simple_words(command).as_deref(), Some(wanted), "{command}");
        }
    }

    /// What starts something else, or may, in each shell. `cargo test` comes
    /// first in all of them, so that only the rest can make them not simple.
    #[test]
    fn a_command_with_anything_else_in_it_is_not_simple() {
        const SEPARATORS: [&str; 9] = ["; ls", ";ls", " && ls", " || ls", " | ls", " & ls", "&ls", " &", " |& ls"];
        const REDIRECTS: [&str; 11] = [
            " > a", ">a", " >> a", " 2> a", " 2>/dev/null", " &> a", " < a", " << a", " <<< a", " 2>&1 > a", " > a 2>&1",
        ];
        const BASH: [&str; 20] = [
            " $(id)", " `id`", " $HOME", " ${HOME}", " $((1))", " $'a'", " \"$(id)\"", " \"$a\"", " \"`id`\"", " <(id)",
            " >(id)", " {a,b}", " *", " a?", " [ab]", " ~", " ~/a", " !!", " # a", " \\; ls",
        ];
        const POWERSHELL: [&str; 11] = [
            " $env:PATH", " (id)", " @(id)", " @{a=1}", " {id}", " `n", " --% a", " \"$(id)\"", " \"a`\"\"", " @'\nid\n'@",
            " -Path .\\a",
        ];
        const CMD: [&str; 7] = [" %PATH%", " %1", " !PATH!", " ^& ls", " ^", " (ls)", " \"%PATH%\""];
        const QUOTES: [&str; 12] = [
            " \"", " '", " \"a", " 'a", " \"a'", " \"\"", " ''", " \" \"", " \"a\"b", " a\"b\"", " \"a\"'b'", " 'it's'",
        ];
        const BREAKS: [&str; 9] = ["\n", "\nls", "\r", "\r\nls", " \\\nls", "\t", "\ta", "\0", "\u{b}ls"];
        const NOT_ASCII: [&str; 10] = [
            " é", " \"é\"", "\u{a0}ls", " \u{202e}", "\u{2028}ls", "\u{85}ls", " \u{2013}p", " \u{201c}a\u{201d}", "\u{ff1b}ls",
            "\u{200b}",
        ];
        let errors: [&str; 5] = ["2>&1", " 2>&1 2>&1", " 2>&1 ls", " 2>& 1", " \"2>&1\""];
        let all = [
            &SEPARATORS[..], &REDIRECTS, &BASH, &POWERSHELL, &CMD, &QUOTES, &BREAKS, &NOT_ASCII, &errors,
        ];
        for rest in all.concat() {
            let command = format!("cargo test{rest}");
            assert_eq!(simple_words(&command), None, "{command:?}");
            assert_eq!(runs(&command, &words(&["cargo", "test"])), Runs::InDoubt, "{command:?}");
        }
        for command in ["", " ", "2>&1", " 2>&1", "\"cargo\" test", "'cargo' test", "\"cargo test\"", "\\cargo test", "& cargo test", "\u{feff}cargo test"] {
            assert_eq!(simple_words(command), None, "{command:?}");
        }
    }

    /// Every other ASCII character makes a command not simple, in quotes too.
    #[test]
    fn only_the_listed_characters_are_plain() {
        for c in (0..128u8).map(char::from) {
            let plain = c.is_ascii_alphanumeric() || "_-./:=,@+".contains(c);
            assert_eq!(simple_words(&format!("ls a{c}b")).is_some(), plain || c == ' ', "{c:?}");
            assert_eq!(simple_words(&format!("ls \"a{c}b\"")).is_some(), plain || c == ' ', "{c:?} in quotes");
            assert_eq!(simple_words(&format!("ls 'a{c}b'")).is_some(), plain || c == ' ', "{c:?} in quotes");
        }
    }

    #[test]
    fn runs_takes_whole_first_words() {
        let test = words(&["cargo", "test"]);
        for command in ["cargo test", "cargo test -p app", "cargo test 2>&1", "cargo  test 'a b'", "cargo \"test\""] {
            assert_eq!(runs(command, &test), Runs::Yes, "{command}");
        }
        for command in ["cargo", "cargo testify", "cargo tes", "cargo build", "make", "ls cargotest", "cargo2 test", "cargo build --tests"] {
            assert_eq!(runs(command, &test), Runs::No, "{command}");
        }
        assert_eq!(runs("git commit -m 'a b' c", &words(&["git", "commit", "-m", "a b"])), Runs::Yes);
        assert_eq!(runs("git commit -m a b", &words(&["git", "commit", "-m", "a b"])), Runs::No);
    }

    /// The words of a rule may stand in another order, or an option have
    /// another name.
    #[test]
    fn the_words_in_another_order_leave_runs_in_doubt() {
        let force = words(&["git", "push", "--force"]);
        for command in [
            "git push origin --force", "git push -f origin", "git push origin", "git -C . push --force", "git --no-pager push --force",
            "git stash push", "git status --force", "git submodule 'push --force'", "git x a=push", "git Push --force",
        ] {
            assert_eq!(runs(command, &force), Runs::InDoubt, "{command}");
        }
        // Without `push`, no option makes it one.
        for command in ["git status", "git", "git push", "git log -p", "git commit -m 'a b'"] {
            assert_eq!(runs(command, &force), Runs::No, "{command}");
        }
        assert_eq!(runs("docker rm x", &words(&["docker", "container", "rm"])), Runs::InDoubt);
        assert_eq!(runs("kubectl get -nprod", &words(&["kubectl", "-n", "prod"])), Runs::InDoubt);
        assert_eq!(runs("del a /q", &words(&["del", "/f", "/q"])), Runs::InDoubt);
        for command in ["cargo Test", "cargo 'test a'", "cargo build test"] {
            assert_eq!(runs(command, &words(&["cargo", "test"])), Runs::InDoubt, "{command}");
        }
    }

    /// The same program by another name, or in another place, isn't another
    /// command, so `runs(…) | not` can't allow it.
    #[test]
    fn another_name_of_the_program_leaves_runs_in_doubt() {
        for command in [
            "/bin/rm x", "RM x", "rm.exe x", "C:/bin/Rm.EXE x", "env rm x", "sudo -u a rm x", "FOO=1 rm x", "FOO=rm x", "xargs rm",
            "bash -c 'rm x'", "./rm", "rm x; ls", "ls | rm", "", "rm/q x", "@rm x", "@RM.exe x", "cmd /crm x", "cmd /c/rm x", "cmd /c @rm",
            "env -Srm x", "env \"-Srm x\"", "sudo -urm x", "env -SRm.exe", "rm.ps1 x", "/usr/rm/x",
        ] {
            assert_eq!(runs(command, &words(&["rm"])), Runs::InDoubt, "{command}");
        }
        assert_eq!(runs("rm x", &words(&["/bin/rm"])), Runs::InDoubt);
        for command in ["curl --form a", "ls farm", "/w/farm/x", "cat a/form.txt", "cargo test", "ls -l"] {
            assert_eq!(runs(command, &words(&["rm"])), Runs::No, "{command}");
        }
        let push = words(&["git", "push"]);
        for command in ["git -C . push", "git --no-pager push", "git -c a=b status", "/usr/bin/git push", "GIT push", "env git push"] {
            assert_eq!(runs(command, &push), Runs::InDoubt, "{command}");
        }
        for command in ["git status", "git", "ls push"] {
            assert_eq!(runs(command, &push), Runs::No, "{command}");
        }
        assert_eq!(runs("cargo +nightly test", &words(&["cargo", "test"])), Runs::InDoubt);
        assert_eq!(runs("npm test", &words(&["rm"])), Runs::No);
    }

    /// Decision 3's table for PowerShell, of `agents-rules-joined-commands`.
    #[test]
    fn powershell_on_windows_leaves_a_backslash_alone() {
        for (command, wanted) in [
            (r"cat a\b", &["cat", r"a\b"][..]),
            (r"cat C:\a\b.txt", &["cat", r"C:\a\b.txt"]),
            (r"cat C:\a\ x", &["cat", r"C:\a\", "x"]),
            (r"cat .\a ..\.git\x", &["cat", r".\a", r"..\.git\x"]),
            (r#"cat "C:\a b\c" 'C:\d e\f'"#, &["cat", r"C:\a b\c", r"C:\d e\f"]),
            (r"cat --to=C:\a 2>&1", &["cat", r"--to=C:\a"]),
            (r"cat \a", &["cat", r"\a"]),
        ] {
            assert_eq!(super::simple_words(command, POWERSHELL).as_deref(), Some(wanted), "{command}");
            for written in OTHERS {
                assert_eq!(super::simple_words(command, written), None, "{command} for {written:?}");
            }
        }
        for command in [
            // The sign and the quote are read as if the `\` were a letter.
            r"cat a\;b", r#"cat a\"b"#, r#"cat a\"b""#, r"cat a\&b", r"cat a\|b", r"cat a\ > b", r"cat a\$b", r"cat a\`b", r"cat a\(b)",
            // 5.1 hands this to a program as `C:\a b" x`.
            r#"cat "C:\a b\" x"#, r#"cat "C:\a b\""#, r#"cat "C:\a\""#, r"cat 'C:\a\' x", r#"cat "\""#,
            // Right in 5.1 and not in 7, and right in both.
            r#"cat "C:\a b\\" x"#, r#"cat "C:\ab\" x"#,
            // A share, by either divider and after another sign.
            r"cat \\server\share", r"cat \\?\C:\a", r"cat \\.\pipe\a", r"cat --to=\\server\a", r"cat \/server/a", r"cat /\server\a",
            r#"cat "\\server\a""#, r"cat a\\b", r"cat a\/b", r"cat a/\b", r"cat a\\",
            // A module's command.
            r"sub\x", r".\x.ps1", r"C:\bin\rm.exe x", r"\x", r"& .\x",
            // Another character after it is still not plain.
            r"cat a\é", "cat a\\\nb", "cat a\\\tb",
        ] {
            for written in OTHERS.into_iter().chain([POWERSHELL]) {
                assert_eq!(super::simple_words(command, written), None, "{command} for {written:?}");
            }
        }
    }

    /// The same decision: what Windows may take for another computer.
    #[test]
    fn two_dividers_side_by_side_are_not_simple_on_windows() {
        let on_windows = [POWERSHELL, GIT_BASH, on(Shell::Unknown, true)];
        for word in [
            "//evil/share/x", "//evil", "//evil@80/share/x", "-Path://evil/share/x", "--to=//evil/a", "'//evil/share/x y'", "a//b", "a,//evil/x", "x@//evil/x",
            "c://evil/x", "-c=c://evil/x", "x:://evil/x", "://evil/x", "h2://evil/x", "a-b://evil/x", "-https://evil/x", "'a https://evil/x'",
            "https:///evil/x", "https://a//evil/x", "https:////evil/x", "file://evil/x", "FILE://evil/x", "--url=file://evil/x",
        ] {
            for written in on_windows {
                assert_eq!(super::simple_words(&format!("cat {word}"), written), None, "{word} for {written:?}");
            }
            assert!(super::simple_words(&format!("cat {word}"), OTHERS[0]).is_some(), "{word}");
        }
        for word in ["https://example.com/a/b", "ssh://u@host:22/a", "--url=http://a", "-a=b=https://a", "'https://a/b c'", "a/b/c", "HTTP://a"] {
            for written in on_windows {
                assert!(super::simple_words(&format!("cat {word}"), written).is_some(), "{word} for {written:?}");
            }
        }
        for word in [r"//evil\share", r"/\evil/x", r"\/evil/x", r"\\evil\x", r"https:\/a", r"https:/\a", r"https:\\a"] {
            assert_eq!(super::simple_words(&format!("cat {word}"), POWERSHELL), None, "{word}");
        }
        assert_eq!(super::simple_words(r#"cat "//evil/share\x""#, GIT_BASH), None);
        // A rule is read before it is known which host it is for.
        assert_eq!(first_words("ls a//b"), Some(words(&["ls", "a//b"])));
    }

    /// The same decision's table for known bash.
    #[test]
    fn bash_on_windows_takes_a_backslash_in_double_quotes_before_a_letter_or_a_digit() {
        for (command, wanted) in [
            (r#"ls "C:\a\1""#, &["ls", r"C:\a\1"][..]),
            (r#"ls -la "C:\bcap\tmp""#, &["ls", "-la", r"C:\bcap\tmp"]),
            (r#"ls "C:\a b\c" 2>&1"#, &["ls", r"C:\a b\c"]),
            (r#"grep "\bx" a"#, &["grep", r"\bx", "a"]),
        ] {
            assert_eq!(super::simple_words(command, GIT_BASH).as_deref(), Some(wanted), "{command}");
            for written in OTHERS {
                assert_eq!(super::simple_words(command, written), None, "{command} for {written:?}");
            }
        }
        for command in [
            r"ls C:\a", r"ls a\b", r"ls C:\a\", r"ls 'C:\a'", r"ls 'C:\a b'",
            r#"ls "C:\a\""#, r#"ls "a\" b""#, r#"ls "a\" b"#, r#"ls "\\server\a""#, r#"ls "a\\b""#, r#"ls "a\$b""#, r#"ls "a\`b""#, r#"ls "a\!b""#,
            r#"ls "C:\.git""#, r#"ls "a\_b""#, r#"ls "a\-b""#, r#"ls "a\/b""#, r#"ls "a\ b""#, r#"ls "a\é""#, "ls \"a\\\nb\"", r#"ls "\""#,
            r#""C:\bin\rm.exe" x"#, r#"ls "C:\a"b"#, r#"ls b"C:\a""#, r#"ls "C:\a"\ b"#,
            // Git Bash makes `//HOST/share/x` of these, which is a share. The
            // letter after the `\` would be fine in double quotes.
            r"ls '/\HOST/share/x'", r#"ls "/\HOST/share/x""#, r"ls /\HOST/share/x", r#"ls "--to=/\HOST/share/x""#,
        ] {
            for written in OTHERS.into_iter().chain([GIT_BASH]) {
                assert_eq!(super::simple_words(command, written), None, "{command} for {written:?}");
            }
        }
        // Every ASCII character after it, in each kind of quotes and in none.
        for c in (0..128u8).map(char::from) {
            let taken = |command: String| super::simple_words(&command, GIT_BASH).is_some();
            assert_eq!(taken(format!("ls \"a\\{c}b\"")), c.is_ascii_alphanumeric(), "{c:?}");
            assert!(!taken(format!("ls 'a\\{c}b'")) && !taken(format!("ls a\\{c}b")), "{c:?}");
        }
    }

    /// What looks inside words divides them at a `\` too.
    #[test]
    fn a_program_behind_a_backslash_leaves_runs_in_doubt() {
        let rm = words(&["rm"]);
        for (command, written) in [
            (r"env C:\bin\rm.exe x", POWERSHELL),
            (r"env C:\bin\RM x", POWERSHELL),
            (r"env .\rm", POWERSHELL),
            (r"env \rm", POWERSHELL),
            (r"cmd /c\rm x", POWERSHELL),
            (r"cmd /cC:\bin\rm x", POWERSHELL),
            (r"env -SC:\bin\rm x", POWERSHELL),
            (r"bash -c 'C:\bin\rm x'", POWERSHELL),
            (r#"env "C:\bin\rm.exe" x"#, GIT_BASH),
            (r#"bash -c "C:\bin\rm x""#, GIT_BASH),
        ] {
            assert_eq!(super::runs(command, &rm, written), Runs::InDoubt, "{command}");
        }
        assert_eq!(super::runs(r"env C:\bin\arm.exe x", &rm, POWERSHELL), Runs::No);
        assert_eq!(super::runs(r"git -C a\b push", &words(&["git", "push"]), POWERSHELL), Runs::InDoubt);
        assert_eq!(super::runs(r"git x\push", &words(&["git", "push"]), POWERSHELL), Runs::InDoubt);
    }

    /// Decision 4: `runs` compares paths in one form on a Windows host.
    #[test]
    fn a_path_in_another_form_is_the_rules_word_on_windows() {
        let runs = |command: &str, rule: &str, written| super::runs(command, &first_words(rule).expect("words"), written);
        for (command, rule) in [
            (r"python scripts\a.py", "python scripts/a.py"),
            (r"python scripts\a.py", r"python scripts\a.py"),
            ("python scripts/a.py", r"python scripts\a.py"),
            (r"ls C:\a\b", "ls C:/a/b"),
            (r"ls c:\A\b\", "ls C:/a/b"),
            (r"ls 'C:\a b'", "ls 'C:/a b'"),
            (r"x --to=a\b", "x --to=a/b"),
        ] {
            assert_eq!(runs(command, rule, POWERSHELL), Runs::Yes, "{command} for {rule}");
        }
        for command in ["ls /c/a/b", "ls C:/a/b", r#"ls "C:\a\b""#, "ls /C/A/b/"] {
            assert_eq!(runs(command, "ls C:/a/b", GIT_BASH), Runs::Yes, "{command}");
        }
        assert_eq!(runs("/c/bin/ls x", "C:/bin/ls", GIT_BASH), Runs::Yes);
        // What may be the same isn't a plain no, and isn't a yes.
        for (command, rule, written) in [
            ("ls /c/a/b", "ls C:/a/b", POWERSHELL),
            ("ls /c/a/b", "ls C:/a/b", on(Shell::Unknown, true)),
            (r"python Scripts\a.py", "python scripts/a.py", POWERSHELL),
            (r"bash -c 'cat a\b'", "bash -c 'cat a/b'", POWERSHELL),
            (r"cmd \c x", "cmd /c x", POWERSHELL),
            (r"ls x:a\b", "ls x:a/b", POWERSHELL),
        ] {
            assert_eq!(runs(command, rule, written), Runs::InDoubt, "{command} for {rule}");
        }
        for (command, rule) in [(r"python scripts\b.py", "python scripts/a.py"), ("ls D:/a/b", "ls C:/a/b"), (r"ls a\b", "ls ab")] {
            assert_eq!(runs(command, rule, POWERSHELL), Runs::No, "{command} for {rule}");
        }
        // Elsewhere a word is one only as it is written.
        for (command, rule) in [("ls /c/a/b", "ls C:/a/b"), ("python scripts/a.py", r"python scripts\a.py"), ("ls c:/a", "ls C:/a/")] {
            assert_ne!(runs(command, rule, on(Shell::Bash, false)), Runs::Yes, "{command} for {rule}");
        }
    }

    /// Every command that the captures of `remote-agent/tests/fixtures/acp/`
    /// hold, in a request or a call, each once.
    const CAPTURED: &str = include_str!("../tests/fixtures/captured-commands.json");

    #[test]
    fn the_captured_commands_are_simple_or_not_as_they_look() {
        let captured: Vec<String> = serde_json::from_str(CAPTURED).expect("a list of texts");
        assert_eq!(captured.len(), 94);
        let simple: Vec<&str> =
            captured.iter().map(String::as_str).filter(|command| simple_words(command).is_some()).collect();
        assert_eq!(
            simple,
            [
                "/home/user/.bun/install/global/node_modules/@github/copilot-linux-x64/copilot",
                "Get-Location",
                "bash",
                "bash -lc 'python --version'",
                "cd",
                "cmd",
                "cmd //c echo 1 2 3 4",
                "cmd /c cd",
                "cmd /c echo 1 2 3 4",
                "echo child",
                "echo done",
                "ls -la \"C:/Users/user/AppData/Local/Temp/brindle-capture-air-9l4_r93s\"",
                "ping",
                "ping -n 120 127.0.0.1",
                "ping -n 15 127.0.0.1",
                "ping -n 20 127.0.0.1",
                "ping -n 30 127.0.0.1",
                "ping -n 40 127.0.0.1",
                "ping -n 60 127.0.0.1",
                "pwd",
                "python",
                "python --version",
                "python -m unittest",
                "python -m unittest 2>&1",
                "rtk ls -la \"C:/Users/user/AppData/Local/Temp/brindle-capture-air-9l4_r93s\"",
                "sed -i '3s/apple/banana/' notes.txt",
                "seq",
                "seq 1 4",
            ]
        );
        // Git Bash's way to write a switch for `cmd` reads as another computer.
        let on_windows = |command: &&&str| super::simple_words(command, on(Shell::Unknown, true)).is_none();
        assert_eq!(simple.iter().filter(on_windows).collect::<Vec<_>>(), [&"cmd //c echo 1 2 3 4"]);
        // One simple command to our shell, which runs another one's text.
        assert_eq!(simple_words("bash -lc 'python --version'"), Some(vec!["bash", "-lc", "python --version"]));
        assert_eq!(runs("bash -lc 'python --version'", &words(&["python"])), Runs::InDoubt);
    }

    #[test]
    fn a_word_is_mentioned_wherever_it_stands() {
        for command in [
            "rm", "rm -rf x", "cd /tmp && rm -rf x", "ls;rm x", "ls|rm", "$(rm x)", "`rm x`", "(rm x)", "/bin/rm x", "RM x", "Rm.exe x",
            "\"rm\" x", "bash -c 'rm x'", "a\nrm x", "xargs rm", "form rm", "a=rm", "é rm", "\u{202e}rm", "{rm,x}", "%rm%", "^rm",
        ] {
            assert!(mentioned(command, "rm"), "{command}");
            assert!(mentioned(command, "RM"), "{command}");
        }
        for command in ["", "r", "form", "rmdir x", "rm_x", "x_rm", "git-rm", "rm-x", "rm2", "2rm", "érm", "r m", "\"r\"m"] {
            assert!(!mentioned(command, "rm"), "{command}");
        }
        assert!(mentioned("git push --force", "--force"));
        assert!(!mentioned("git push --force-with-lease", "--force"));
        // An end that is a sign needs nothing beside it: it can't be the middle
        // of a name. So more is found, never less.
        for (command, word) in [
            ("make -C/etc", "/etc"),
            ("cat a/etc/x", "/etc"),
            ("tar -C/etc/ x", "/etc/"),
            ("cat /etc/passwd", "/etc/"),
            ("cat x~/.ssh/id", "~/.ssh"),
            ("a.sh", ".sh"),
            ("echo $HOME_x", "$HOME_x"),
            ("x=1;y", "=1;"),
        ] {
            assert!(mentioned(command, word), "{word} in {command}");
        }
        for (command, word) in [("cat /etcetera", "/etc"), ("cat /etc-old", "/etc"), ("a.shx", ".sh"), ("x--force", "--force")] {
            assert!(!mentioned(command, word), "{word} in {command}");
        }
        assert!(mentioned("cat ~/.ssh/id", "~/.ssh"));
        assert!(mentioned("cd ÄRGER", "ärger"));
        // A place that isn't one hides no later one, though they overlap.
        assert!(mentioned("xa.a.a", "a.a"));
        assert!(mentioned("éa.éa.éa", "éa.éa") && !mentioned("xéa.éax", "éa.éa"));
    }

    #[test]
    fn a_word_to_look_for_is_one_word() {
        assert_eq!(one_word("RM"), Some("rm".into()));
        for word in ["", " ", "rm -rf", "rm ", "a\tb", "a\nb", "a\u{a0}b", "\u{1b}"] {
            assert_eq!(one_word(word), None, "{word:?}");
        }
    }
}
