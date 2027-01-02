//! Which shell a command is for, as far as the agent's own program says, and
//! the wrapper that Codex puts round one on Windows (OpenSpec change
//! `agents-rules-joined-commands`, decisions 1 and 2).
//!
//! Codex makes its text from a list of arguments, by one fixed function
//! ([`join`]). So a text that is exactly what that function writes for the
//! words in it stands for that list and for no other, and the command can be
//! taken out of it. A text of any other agent is for a shell to read, and has
//! no such one reading.

use crate::path::{self, Style};

/// Which shell runs a request's command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    /// Windows PowerShell 5.1 or PowerShell 7: nobody says which.
    PowerShell,
    /// bash, or another shell that reads as it does, such as zsh.
    Bash,
    Unknown,
}

/// What the caller knows of the shell, by who the agent is and what its
/// program said, and never by a text that the model wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellSaid {
    /// The agent is Codex, whose wrapper says it, if the text has one.
    ByCodexsWrapper,
    /// The agent's program named the tool that runs the command.
    ByTheTool(Shell),
}

/// How a command's text is written: by its shell, and on a Windows host or
/// not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Written {
    pub(crate) shell: Shell,
    pub(crate) on_windows: bool,
}

impl Written {
    /// For a command of `shell` in a session that runs in `cwd`.
    pub(crate) fn of(shell: Shell, cwd: &str) -> Written {
        Written { shell, on_windows: path::is_on_windows(cwd) }
    }

    /// Whether `cmd` may read it, which looks for a program in the directory
    /// that it is in before any other, and goes to no other drive by `cd`.
    pub(crate) fn may_be_cmds(self) -> bool {
        match self.shell {
            Shell::Unknown => self.on_windows,
            Shell::PowerShell | Shell::Bash => false,
        }
    }

    /// How the paths in it are written.
    pub(crate) fn paths(self) -> Style {
        match (self.on_windows, self.shell) {
            (true, Shell::Bash) => Style::GitBash,
            (true, Shell::PowerShell | Shell::Unknown) => Style::Windows,
            (false, _) => Style::Unix,
        }
    }
}

/// The one program that Codex's wrapper may name. An ordinary account can't
/// write there, while the model can choose any other path for its shell.
const POWERSHELL: &str = r"C:\Program Files\PowerShell\7\pwsh.exe";

/// The command in Codex's wrapper, when `text` is one that it writes for
/// PowerShell, in a session that runs in `cwd`. Every other program, switch,
/// order, and way to quote leaves the text as it is.
pub(crate) fn unwrapped(text: &str, cwd: &str) -> Option<String> {
    if !path::is_on_windows(cwd) {
        return None;
    }
    let words = split(text)?;
    if join(&words).as_deref() != Some(text) {
        return None;
    }
    let (program, command) = match words.as_slice() {
        [program, switch, command] if switch == "-Command" => (program, command),
        [program, first, switch, command] if first == "-NoProfile" && switch == "-Command" => (program, command),
        _ => return None,
    };
    // `-Command -` reads the commands from somewhere else.
    let says_something = command.trim_start_matches(' ').starts_with(|c| c != '-');
    (program.eq_ignore_ascii_case(POWERSHELL) && says_something).then(|| command.clone())
}

/// The name of the wrapper's program, as `runs` compares it.
pub(crate) const WRAPPER: &str = "pwsh";

/// The words of `text` by POSIX quoting. What [`join`] never writes, such as a
/// `\` outside quotes, isn't read: the text would fail the comparison with it.
fn split(text: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' => words.extend(word.take()),
            '\'' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => word.push(chars.next().filter(|c| matches!(c, '$' | '`' | '"' | '\\'))?),
                        c => word.push(c),
                    }
                }
            }
            '\\' => return None,
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    Some(words)
}

/// `words` as the crate `shlex` joins them (`try_join`, the same in 1.3 and
/// 2.0), or `None` for the one character that it refuses.
fn join(words: &[String]) -> Option<String> {
    let mut out = String::new();
    for (at, word) in words.iter().enumerate() {
        if at > 0 {
            out.push(' ');
        }
        if word.contains('\0') {
            return None;
        }
        if word.is_empty() {
            out.push_str("''");
        }
        let mut rest = word.as_str();
        while !rest.is_empty() {
            let (length, quotes) = next_chunk(rest);
            let (chunk, after) = rest.split_at(length);
            rest = after;
            match quotes {
                Quotes::None => out.push_str(chunk),
                Quotes::Single => out.extend(["'", chunk, "'"]),
                Quotes::Double => {
                    out.push('"');
                    for c in chunk.chars() {
                        if matches!(c, '$' | '`' | '"' | '\\') {
                            out.push('\\');
                        }
                        out.push(c);
                    }
                    out.push('"');
                }
            }
        }
    }
    Some(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quotes {
    None,
    Single,
    Double,
}

/// The longest start of `word`, which isn't empty, that one way to quote can
/// hold, and the first of those ways.
fn next_chunk(word: &str) -> (usize, Quotes) {
    let can_hold = |quotes: Quotes, c: char| match quotes {
        Quotes::None => c.is_ascii_alphanumeric() || "+-./:@]_".contains(c),
        Quotes::Single => !matches!(c, '\'' | '^' | '\\'),
        Quotes::Double => !matches!(c, '`' | '$' | '!' | '^'),
    };
    // A `^` stands right after an opening `'` only, for the sake of a bug in
    // bash.
    let caret = word.starts_with('^');
    let mut ways = if caret { vec![Quotes::Single] } else { vec![Quotes::None, Quotes::Single, Quotes::Double] };
    let start = usize::from(caret);
    for (at, c) in word.char_indices().filter(|(at, _)| *at >= start) {
        let still: Vec<Quotes> = ways.iter().copied().filter(|quotes| can_hold(*quotes, c)).collect();
        if still.is_empty() {
            return (at, ways.first().copied().unwrap_or(Quotes::Single));
        }
        ways = still;
    }
    (word.len(), ways.first().copied().unwrap_or(Quotes::Single))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAPTURED: &str = include_str!("../tests/fixtures/captured-commands.json");
    const HERE: &str = r"C:\w";

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_string()).collect()
    }

    /// The text that Codex writes for these arguments.
    fn written(arguments: &[&str]) -> String {
        join(&words(arguments)).expect("no NUL")
    }

    /// This is the evidence that one reading of Codex's text is certain.
    #[test]
    fn every_captured_wrapper_is_what_its_words_are_joined_to() {
        let captured: Vec<String> = serde_json::from_str(CAPTURED).expect("a list of texts");
        let wrapped: Vec<&String> = captured.iter().filter(|text| text.starts_with('"')).collect();
        assert_eq!(wrapped.len(), 35);
        let mut taken = 0;
        for text in wrapped {
            let words = split(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(join(&words).as_ref(), Some(text));
            // Two start a bash, one of them WSL's, which has other paths.
            let is_powershell = text.contains("pwsh.exe");
            assert_eq!(unwrapped(text, HERE).as_ref(), words.last().filter(|_| is_powershell), "{text}");
            taken += usize::from(is_powershell);
            // On Linux, Codex has no such wrapper.
            assert_eq!(unwrapped(text, "/w"), None);
        }
        assert_eq!(taken, 33);
        for text in captured.iter().filter(|text| !text.starts_with('"')) {
            assert_eq!(unwrapped(text, HERE), None, "{text}");
        }
    }

    #[test]
    fn what_is_in_the_wrapper_is_read_as_codex_wrote_it() {
        for (text, wanted) in [
            (r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command 'cmd /c echo 1 2 3 4'"#, "cmd /c echo 1 2 3 4"),
            (r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command "Get-Content 'a b' C:\\a\\b""#, r"Get-Content 'a b' C:\a\b"),
            (r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command Get-Location"#, "Get-Location"),
            (r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -NoProfile -Command 'rm x'"#, "rm x"),
            (r#""c:\\program files\\powershell\\7\\PWSH.EXE" -Command 'rm x'"#, "rm x"),
            // `'` and `!` need two ways to quote in one word.
            (r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command "rg -g '"'!a'"'""#, "rg -g '!a'"),
        ] {
            assert_eq!(unwrapped(text, HERE).as_deref(), Some(wanted), "{text}");
        }
    }

    #[test]
    fn any_other_wrapper_is_left_as_it_is() {
        // Every program, switch, and order but the two that are taken.
        for arguments in [
            &[POWERSHELL][..],
            &[POWERSHELL, "-Command"],
            &[POWERSHELL, "ls"],
            &[POWERSHELL, "-Command", "ls", "x"],
            &[POWERSHELL, "-NoProfile", "ls"],
            &[POWERSHELL, "-Command", "-NoProfile", "ls"],
            &[POWERSHELL, "-NoProfile", "-NoProfile", "-Command", "ls"],
            &[POWERSHELL, "-NoProfile", "-Command"],
            &[POWERSHELL, "-NoProfile", "-Command", "ls", "x"],
            &[POWERSHELL, "-command", "ls"],
            &[POWERSHELL, "-noprofile", "-Command", "ls"],
            &[POWERSHELL, "-c", "ls"],
            &[POWERSHELL, "-CommandWithArgs", "ls"],
            &[POWERSHELL, "-EncodedCommand", "bABzAA=="],
            &[POWERSHELL, "-File", "a.ps1"],
            &[POWERSHELL, "-ExecutionPolicy", "Bypass", "-Command", "ls"],
            &[POWERSHELL, "-ExecutionPolicy", "-Command", "ls"],
            &[POWERSHELL, "-Login", "-Command", "ls"],
            // What `-Command` reads from elsewhere, and nothing at all.
            &[POWERSHELL, "-Command", "-"],
            &[POWERSHELL, "-Command", " -"],
            &[POWERSHELL, "-Command", "-a"],
            &[POWERSHELL, "-Command", ""],
            &[POWERSHELL, "-Command", "  "],
            &[POWERSHELL, "-NoProfile", "-Command", "-"],
            &["pwsh", "-Command", "ls"],
            &["pwsh.exe", "-Command", "ls"],
            &[r"C:\w\pwsh.exe", "-Command", "ls"],
            &[r"C:\w\Program Files\PowerShell\7\pwsh.exe", "-Command", "ls"],
            &[r"D:\Program Files\PowerShell\7\pwsh.exe", "-Command", "ls"],
            &[r"C:\Program Files\PowerShell\7\..\7\pwsh.exe", "-Command", "ls"],
            &[r"C:\Program Files\PowerShell\7\pwsh", "-Command", "ls"],
            &[r"C:\Program Files\PowerShell\7\pwsh.exe ", "-Command", "ls"],
            &[r"C:\Program Files\PowerShell\7-preview\pwsh.exe", "-Command", "ls"],
            &[r"\Program Files\PowerShell\7\pwsh.exe", "-Command", "ls"],
            &["C:/Program Files/PowerShell/7/pwsh.exe", "-Command", "ls"],
            &[r"C:\Program Files (x86)\PowerShell\7\pwsh.exe", "-Command", "ls"],
            &[r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", "-Command", "ls"],
            &[r"C:\Users\u\AppData\Local\Microsoft\WindowsApps\pwsh.exe", "-Command", "ls"],
            &[r"C:\Windows\system32\bash.exe", "-lc", "ls"],
            &["/bin/bash", "-lc", "ls"],
            &["cmd.exe", "/c", "ls"],
            &["env", POWERSHELL, "-Command", "ls"],
        ] {
            assert_eq!(unwrapped(&written(arguments), HERE), None, "{arguments:?}");
        }
        // The same words, written in any way that Codex doesn't.
        for text in [
            r#"'C:\Program Files\PowerShell\7\pwsh.exe' -Command ls"#,
            r#""C:\Program Files\PowerShell\7\pwsh.exe" -Command ls"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe"  -Command ls"#,
            r#" "C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command ls"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command ls "#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command 'ls'"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command "ls""#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" "-Command" ls"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command "ls -la""#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command 'ls''-la'"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command ls\ -la"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command "ls \a""#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command 'ls"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command "ls"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command "ls\"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command ls # a"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command ls && rm x"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command ls; rm x"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command ls;rm"#,
            "\"C:\\\\Program Files\\\\PowerShell\\\\7\\\\pwsh.exe\" -Command\tls",
            "\"C:\\\\Program Files\\\\PowerShell\\\\7\\\\pwsh.exe\" -Command ls\n",
            r#"& "C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command ls"#,
            "", " ", "''", "ls",
        ] {
            assert_eq!(unwrapped(text, HERE), None, "{text}");
        }
        let good = written(&[POWERSHELL, "-Command", "ls"]);
        assert_eq!(unwrapped(&good, HERE).as_deref(), Some("ls"));
        for cwd in ["/w", "", "w", "C:w", "//server/share"] {
            assert_eq!(unwrapped(&good, cwd), None, "{cwd}");
        }
    }

    /// Some of `shlex`'s own results, read from its source and its tests.
    #[test]
    fn words_are_quoted_as_shlex_does() {
        for (word, wanted) in [
            ("", "''"),
            ("foobar", "foobar"),
            ("a+b-c./:@]_9", "a+b-c./:@]_9"),
            ("foo bar", "'foo bar'"),
            ("\"", "'\"'"),
            ("'", "\"'\""),
            ("\\", "\"\\\\\""),
            ("a\nb", "'a\nb'"),
            ("é", "'é'"),
            ("a,b", "'a,b'"),
            ("a=b", "'a=b'"),
            ("^", "'^'"),
            ("a^", "a'^'"),
            ("^^", "'^''^'"),
            ("'^", "\"'\"'^'"),
            ("foo bar^", "'foo bar''^'"),
            ("\\$", "\"\\\\\"'$'"),
            ("'\"$", "\"'\\\"\"'$'"),
            ("it's $5!", "\"it's \"'$5!'"),
        ] {
            assert_eq!(join(&words(&[word])).as_deref(), Some(wanted), "{word:?}");
        }
        assert_eq!(join(&words(&["a\0b"])), None);
        assert_eq!(join(&[]).as_deref(), Some(""));
    }

    #[test]
    fn random_words_come_back_from_their_text() {
        const PIECES: [&str; 20] =
            ["a", "b c", " ", "'", "\"", "$", "`", "\\", "!", "^", "\n", "\t", "é", "\u{a0}", "#", "-", ";", "&&", "\r", "]"];
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut below = |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 16) as usize % bound
        };
        let mut wrapped = 0;
        for _ in 0..50_000 {
            let mut word = || (0..below(8)).map(|_| PIECES[below(PIECES.len())]).collect::<String>();
            let given = vec![word(), word(), word()];
            let text = join(&given).expect("no NUL");
            assert_eq!(split(&text).as_ref(), Some(&given), "{text}");
            let command = &given[0];
            let text = written(&[POWERSHELL, "-Command", command]);
            let is_taken = command.trim_start_matches(' ').chars().next().is_some_and(|c| c != '-');
            assert_eq!(unwrapped(&text, HERE).as_ref(), is_taken.then_some(command), "{text}");
            wrapped += usize::from(is_taken);
        }
        assert!(wrapped > 10_000, "{wrapped}");
    }

    /// Whatever text is taken for a wrapper is the one text for its words.
    #[test]
    fn a_random_text_is_a_wrapper_only_as_codex_writes_it() {
        const PIECES: [&str; 16] = ["a", " ", "'", "\"", "\\\\", "\\", "\\\"", "$", "!", "'a b'", "\"'\"", ";", "-", "\n", "^", "é"];
        let mut state = 0xD1B5_4A32_D192_ED03_u64;
        let mut taken = 0;
        for _ in 0..100_000 {
            let mut text = written(&[POWERSHELL, "-Command"]) + " ";
            state ^= state << 13;
            for _ in 0..1 + state % 5 {
                state ^= state >> 7;
                state ^= state << 17;
                state ^= state << 13;
                text.push_str(PIECES[(state >> 16) as usize % PIECES.len()]);
            }
            if let Some(command) = unwrapped(&text, HERE) {
                taken += 1;
                assert_eq!(written(&[POWERSHELL, "-Command", &command]), text);
            }
        }
        assert!(taken > 1000, "{taken}");
    }
}
