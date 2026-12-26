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
/// too. No shell gives any of these a meaning that starts something else. The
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

/// Whether `command` is one simple command whose first words are `words`.
pub(crate) fn runs(command: &str, words: &[String]) -> bool {
    simple_words(command).is_some_and(|given| given.len() >= words.len() && given.iter().zip(words).all(|(a, b)| a == b))
}

/// Whether `directory` is the session's directory `cwd` or below it, by its
/// names as they are written. Another spelling of the same place isn't found
/// to be it, so a person is asked.
pub(crate) fn is_at_or_below(directory: &str, cwd: &str) -> bool {
    // On Linux a `\` is a part of a name.
    let unix = cwd.starts_with('/');
    let divides = |c: char| c == '/' || (!unix && c == '\\');
    if cwd.is_empty() {
        return false;
    }
    let Some(below) = directory.strip_prefix(cwd.trim_end_matches(divides)) else {
        return false;
    };
    let below = below.trim_end_matches(divides);
    let Some(names) = below.strip_prefix(divides) else {
        return below.is_empty();
    };
    names.split(divides).all(|name| {
        // Windows drops dots and spaces at a name's end, so `.. ` may be `..`.
        // `:` starts a stream, and `~` is in a short name.
        let misleads = !unix && (name.ends_with(['.', ' ']) || name.contains([':', '~']));
        !matches!(name, "" | "." | "..") && !misleads
    })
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

/// The places after which `word` stands in `command` as a word of its own:
/// with no letter, digit, `_`, or `-` beside it. Both are [`lower`]ed.
/// `pay` is called before each search from a place in the text, and ends them
/// by its error.
pub(crate) fn mentions<E>(command: &str, word: &str, mut pay: impl FnMut() -> Result<(), E>) -> Result<bool, E> {
    let joins = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-'));
    let mut from = 0;
    loop {
        pay()?;
        let Some(at) = command[from..].find(word).map(|found| from + found) else {
            return Ok(false);
        };
        if !joins(command[..at].chars().next_back()) && !joins(command[at + word.len()..].chars().next()) {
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
            assert!(!runs(&command, &words(&["cargo", "test"])), "{command:?}");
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
            assert!(runs(command, &test), "{command}");
        }
        for command in ["cargo", "cargo testify", "cargo tes", "Cargo test", "cargo build test", "./cargo test", "cargo.exe test", "FOO=1 cargo test", "sudo cargo test", "cargo 'test a'", "cargo,test"] {
            assert!(!runs(command, &test), "{command}");
        }
        assert!(runs("git commit -m 'a b' c", &words(&["git", "commit", "-m", "a b"])));
        assert!(!runs("git commit -m a b", &words(&["git", "commit", "-m", "a b"])));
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
        assert!(!runs("bash -lc 'python --version'", &words(&["python"])));
    }

    #[test]
    fn a_directory_is_at_or_below_the_sessions_by_its_names() {
        for (directory, cwd) in [
            ("/w", "/w"),
            ("/w/", "/w"),
            ("/w", "/w/"),
            ("/w/a/b", "/w"),
            ("/w/.git", "/w"),
            ("/a", "/"),
            ("/", "/"),
            ("C:\\w", "C:\\w"),
            ("C:\\w\\a", "C:\\w"),
            ("C:\\w/a", "C:\\w\\"),
            ("C:\\a", "C:\\"),
        ] {
            assert!(is_at_or_below(directory, cwd), "{directory} in {cwd}");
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
            ("/w//a", "/w"),
            ("/W", "/w"),
            ("a", "/w"),
            ("~", "/w"),
            ("..", "/"),
            ("/tmp/x", "/w"),
            ("C:\\w2", "C:\\w"),
            ("C:\\w\\..", "C:\\w"),
            ("C:\\w\\.. ", "C:\\w"),
            ("C:\\w\\...\\a", "C:\\w"),
            ("C:\\w\\a:b", "C:\\w"),
            ("C:\\w\\PROGRA~1", "C:\\w"),
            ("C:/w", "C:\\w"),
        ] {
            assert!(!is_at_or_below(directory, cwd), "{directory} in {cwd}");
        }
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
