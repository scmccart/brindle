//! What real shells run of a text that the rules divide. Ignored, since it
//! starts the shells that are installed:
//!
//! ```sh
//! cargo test -p brindle-rules --test real_shells -- --ignored --nocapture
//! ```
//!
//! Every command of a text is `note`, a function that each shell is given
//! first and that writes its arguments to a file. So the file has each command
//! that ran, with the words that it got.

use std::path::Path;
use std::process::{Command, Stdio};
use std::{env, fs, process};

use brindle_rules::{Act, Asked, CommandForm, Facts, Offered, OptionKind, Reading, Request, Shell, ShellSaid, ToolKind};
use serde_json::json;

struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % bound
    }

    fn one<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }
}

/// The parts of `text`, if the rules divide it.
fn parts(text: &str) -> Option<Vec<String>> {
    let request = Request::new(Facts {
        reading: Reading::Whole,
        asked: Asked::ForTheFirstTime,
        title: String::new(),
        kind: ToolKind::Execute,
        earlier_kind: None,
        raw_input: Some(json!({"command": text})),
        earlier_input: None,
        terminal: None,
        shell: ShellSaid::ByTheTool(Shell::Unknown),
        locations: Vec::new(),
        changes: Vec::new(),
        mcp: None,
        earlier_mcp: None,
        options: vec![Offered { kind: OptionKind::AllowOnce, id: Some("yes".into()) }],
        profile: "Agent".into(),
        cwd: "/w".into(),
        worktrees: Vec::new(),
        host: "local".into(),
        own: Vec::new(),
    });
    match request.act() {
        Ok(Act::Command { form: CommandForm::Joined(joined), .. }) => Some(joined.texts().map(str::to_owned).collect()),
        _ => None,
    }
}

/// The line that `note` writes for a part: its words, each with a `|` before
/// it.
fn noted(part: &str) -> String {
    let (mut line, mut quote, mut in_word) = (String::new(), None, false);
    for c in part.trim_end().trim_end_matches("2>&1").chars() {
        match (c, quote) {
            (c, Some(open)) if c == open => quote = None,
            ('"' | '\'', None) => {
                quote = Some(c);
                line.push('|');
                in_word = true;
            }
            (' ', None) => in_word = false,
            (c, _) => {
                if !in_word {
                    line.push('|');
                    in_word = true;
                }
                line.push(c);
            }
        }
    }
    line.strip_prefix("|note").unwrap_or_else(|| panic!("{part:?} isn't one of these")).to_owned()
}

/// What `shell` runs of `text`, or `None` when it isn't installed.
fn ran(shell: &str, text: &str, notes: &Path) -> Option<Vec<String>> {
    let _ = fs::remove_file(notes);
    let file = notes.to_str().expect("a path of ASCII");
    let (arguments, start): (&[&str], String) = match shell {
        "pwsh" => (
            &["-NoProfile", "-NonInteractive", "-Command"],
            format!("function note {{ $line = ($args | ForEach-Object {{ '|' + $_ }}) -join ''; [IO.File]::AppendAllText('{file}', $line + \"`n\") }}\n"),
        ),
        _ => (
            &["-c"],
            format!("note() {{ line=; for word in \"$@\"; do line=\"$line|$word\"; done; printf '%s\\n' \"$line\" >>'{file}'; }}\n"),
        ),
    };
    let mut command = Command::new(shell);
    command.args(arguments).arg(start + text).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command.status().ok()?;
    Some(fs::read_to_string(notes).unwrap_or_default().lines().map(str::to_owned).collect())
}

#[test]
#[ignore = "starts the shells that are installed"]
fn a_shell_runs_the_parts_and_nothing_else() {
    const PIECES: [&str; 30] = [
        "note a", "note b", "note 'c d'", "note \"e f\" g", "note -n --x=y", "note a/b,c", "note h 2>&1", " && ", " && ", " || ", " | ", "; ", "\n", "&&", ";",
        "|", " ", "&", "'", "\"", "\\", ",", "$x", "#", "\r", "(", ")", " 2>&1", "!", "note i",
    ];
    let notes = env::temp_dir().join(format!("brindle-rules-{}", process::id()));
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    for (shell, wanted) in [("bash", 400), ("dash", 400), ("zsh", 400), ("pwsh", 40)] {
        let (mut compared, mut skipped) = (0, 0);
        while compared < wanted {
            // Half of them are made to be divided, and the others of anything.
            let text: String = if random.below(2) == 0 {
                let more = (0..1 + random.below(4)).map(|_| random.one(&PIECES[7..16]).to_owned() + random.one(&PIECES[..7]));
                let more: String = more.collect();
                format!("{}{more}", PIECES[random.below(7)])
            } else {
                (0..2 + random.below(7)).map(|_| random.one(&PIECES)).collect()
            };
            // A part may be made of any words, and only `note` says that it ran.
            let Some(parts) = parts(&text).filter(|parts| parts.iter().all(|part| part.starts_with("note "))) else { continue };
            // PowerShell makes a list of `b,c`, and hands over its items.
            if shell == "pwsh" && text.contains(',') {
                continue;
            }
            let Some(mut ran) = ran(shell, &text, &notes) else {
                println!("{shell} isn't installed");
                break;
            };
            // `note` always does its work, so only what is after a `||` is left
            // out, up to the next other sign than a `|`.
            let (mut left, mut wanted, mut is_left_out) = (text.as_str(), Vec::new(), false);
            for part in &parts {
                let at = left.find(part.as_str()).expect("a part of the text");
                let sign = left[..at].trim_matches(' ');
                is_left_out = sign == "||" || (is_left_out && sign == "|");
                left = &left[at + part.len()..];
                if is_left_out { skipped += 1 } else { wanted.push(noted(part)) }
            }
            // The parts of a pipe run side by side.
            ran.sort();
            wanted.sort();
            assert_eq!(ran, wanted, "{shell} on {text:?}");
            compared += 1;
        }
        println!("{shell}: {compared} texts compared, {skipped} parts after a `||`");
    }
    let _ = fs::remove_file(notes);
}
