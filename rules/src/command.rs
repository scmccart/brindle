//! What a command's text says (OpenSpec change `agents-permission-rules`,
//! decision 4): a strict reading to allow with, [`simple_words`], and a loose
//! one to deny with, [`mentions`].
//!
//! A request doesn't say which shell its command is for, so one reading serves
//! bash, PowerShell, and `cmd`: a command is simple only when all three run
//! one program from it, with the words that are written. Whatever is in doubt
//! isn't simple, and a person is asked.

/// The one thing that isn't a word and that a simple command may end with:
/// errors go where the output goes.
const ERRORS_TOO: &str = "2>&1";

/// The words of `command`, without their quotes, when it is one simple
/// command.
///
/// They are divided by spaces and made of ASCII letters, digits, and
/// `_-./:=,@+`. A word after the first may stand in quotes, with spaces in it
/// too. No shell starts something else for any of these (zsh reads `=ls` as
/// the path of `ls`, which is the same program). The
/// first word takes no quotes: PowerShell reads a quoted one as a text, and
/// `cmd` takes `'` as a part of the name.
pub(crate) fn simple_words(command: &str) -> Option<Vec<&str>> {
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
            let quoted = word.chars().all(|c| c == ' ' || is_plain(c)) && word.chars().any(is_plain);
            if words.is_empty() || !quoted {
                return None;
            }
            (word, after)
        } else {
            let (word, after) = rest.split_at(rest.find(' ').unwrap_or(rest.len()));
            if !word.chars().all(is_plain) {
                return None;
            }
            (word, after)
        };
        // A quote that ends inside a word makes it longer: `"a"b` is `ab`.
        if !after.is_empty() && !after.starts_with(' ') {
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

/// The words that a rule gives [`runs`], when a simple command can start with
/// them. The errors' [`ERRORS_TOO`] isn't one: it is never in the first words.
pub(crate) fn first_words(text: &str) -> Option<Vec<String>> {
    let words = if text.contains('>') { None } else { simple_words(text) }?;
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
pub(crate) fn runs(command: &str, words: &[String]) -> Runs {
    let (Some(given), Some((program, _))) = (simple_words(command), words.split_first()) else {
        return Runs::InDoubt;
    };
    let same = given.iter().zip(words).take_while(|(given, wanted)| *given == wanted).count();
    let doubt = match (given.get(same..).unwrap_or_default(), words.get(same..).unwrap_or_default()) {
        (_, []) => return Runs::Yes,
        // The program alone, or with fewer words.
        ([], _) => false,
        (given, _) if same == 0 => given.iter().any(|word| names_program(word, program_name(program))),
        (given, words) => stand_later(given, words),
    };
    if doubt { Runs::InDoubt } else { Runs::No }
}

/// Whether what a rule still wants after the same first words may be in the
/// rest of a command: an option before the next word (`git -C . push`), one of
/// the words further on (`git push origin --force`), or an option that the rule
/// wants next, which may have another name (`-f`). `git status` has none of
/// `push`, so it isn't `git push --force`.
fn stand_later(given: &[&str], words: &[String]) -> bool {
    let is_option = |word: &str| !word.starts_with(|c: char| c.is_ascii_alphanumeric());
    // One by one: the caller pays for each word over the whole command.
    let is_wanted = |part: &str| words.iter().any(|word| word.eq_ignore_ascii_case(part));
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
            part.split('/').find(|piece| !piece.is_empty()).is_some_and(ends_with_name)
        })
}

/// What stands beside a word in another one, which may be a list, a value, or
/// a text of its own.
const BESIDE_A_WORD: [char; 5] = [' ', '=', ':', ',', '@'];

/// The words that may stand in one.
fn parts(word: &str) -> impl Iterator<Item = &str> {
    word.split(BESIDE_A_WORD).flat_map(|part| part.split('/'))
}

/// The name of a program, without its directories and the end that Windows lets
/// a command leave out.
fn program_name(program: &str) -> &str {
    const ENDS: [&str; 5] = ["exe", "cmd", "bat", "com", "ps1"];
    let name = program.rsplit('/').next().unwrap_or(program);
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
pub(crate) fn mentions<E>(command: &str, word: &str, mut pay: impl FnMut() -> Result<(), E>) -> Result<bool, E> {
    let joins = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-'));
    let (first, last) = (joins(word.chars().next()), joins(word.chars().next_back()));
    let mut from = 0;
    loop {
        pay()?;
        let Some(at) = command[from..].find(word).map(|found| from + found) else {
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

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_string()).collect()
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

    /// Every command that the captures of `remote-agent/tests/fixtures/acp/`
    /// hold, in a request or a call, each once.
    const CAPTURED: &str = include_str!("../tests/fixtures/captured-commands.json");

    #[test]
    fn the_captured_commands_are_simple_or_not_as_they_look() {
        let captured: Vec<String> = serde_json::from_str(CAPTURED).expect("a list of texts");
        assert_eq!(captured.len(), 88);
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
