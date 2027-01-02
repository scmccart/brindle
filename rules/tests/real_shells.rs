//! Opt-in suite: what real shells run of a text that the rules divide, one
//! case a shell. It starts the shells that are installed, and ends by saying
//! which it compared and which are missing:
//!
//! ```sh
//! BRINDLE_REAL_SHELLS=1 cargo test -p brindle-rules --test real_shells                 # every shell
//! BRINDLE_REAL_SHELLS=1 cargo test -p brindle-rules --test real_shells -- zsh          # shells matching "zsh"
//! BRINDLE_REAL_SHELLS=1 cargo test -p brindle-rules --test real_shells -- --list       # the shells selected
//! BRINDLE_REAL_SHELLS=1 cargo test -p brindle-rules --test real_shells -- --shard 1/2  # every 2nd one from the 1st
//! BRINDLE_REAL_SHELLS=1 cargo test -p brindle-rules --test real_shells -- --self-test  # the harness's own tests
//! ```
//!
//! Every command of a text is `note`, a function that each shell is given
//! first and that writes its arguments to a file. So the file has each command
//! that ran, with the words that it got.

#[path = "../../tests/common/runner.rs"]
mod runner;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs, process};

use brindle_rules::{Act, Asked, CommandForm, Facts, Offered, OptionKind, PatternSaid, Reading, Request, Shell, ShellSaid, ToolKind};
use runner::{Result, Selection};
use serde_json::json;

/// A shell, and how many texts it is compared on.
struct Case {
    shell: &'static str,
    texts: usize,
    /// Its own, so that no two shells get the same texts.
    seed: u64,
}

const CASES: [Case; 4] = [
    Case { shell: "bash", texts: 400, seed: 0x9E37_79B9_7F4A_7C15 },
    Case { shell: "dash", texts: 400, seed: 0xBF58_476D_1CE4_E5B9 },
    Case { shell: "zsh", texts: 400, seed: 0x94D0_49BB_1331_11EB },
    // It is slow to start.
    Case { shell: "pwsh", texts: 40, seed: 0xD6E8_FEB8_6659_FD93 },
];

/// What the texts are made of: the first 7 are commands, and the 9 after them
/// stand between two.
const PIECES: [&str; 30] = [
    "note a", "note b", "note 'c d'", "note \"e f\" g", "note -n --x=y", "note a/b,c", "note h 2>&1", " && ", " && ", " || ", " | ", "; ", "\n", "&&", ";",
    "|", " ", "&", "'", "\"", "\\", ",", "$x", "#", "\r", "(", ")", " 2>&1", "!", "note i",
];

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

    /// Half of the texts are made to be divided, and the others of anything.
    fn text(&mut self) -> String {
        if self.below(2) == 0 {
            let more: String = (0..1 + self.below(4)).map(|_| self.one(&PIECES[7..16]).to_owned() + self.one(&PIECES[..7])).collect();
            format!("{}{more}", PIECES[self.below(7)])
        } else {
            (0..2 + self.below(7)).map(|_| self.one(&PIECES)).collect()
        }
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
        pattern: PatternSaid::MayBePaths,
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

/// What a shell notes of `text`, whose `parts` these are, and how many parts
/// it leaves out. `note` always does its work, so only what is after a `||` is
/// left out, up to the next other sign than a `|`.
fn wanted(text: &str, parts: &[String]) -> (Vec<String>, usize) {
    let (mut left, mut wanted, mut skipped, mut is_left_out) = (text, Vec::new(), 0, false);
    for part in parts {
        let at = left.find(part.as_str()).expect("a part of the text");
        let sign = left[..at].trim_matches(' ');
        is_left_out = sign == "||" || (is_left_out && sign == "|");
        left = &left[at + part.len()..];
        if is_left_out { skipped += 1 } else { wanted.push(noted(part)) }
    }
    (wanted, skipped)
}

/// A new directory of a case's own, which goes with it.
struct OwnDir(PathBuf);

impl OwnDir {
    fn new(name: &str) -> Result<Self> {
        let path = env::temp_dir().join(format!("brindle-real-shells-{}-{name}", process::id()));
        // One that is there already isn't ours, so that is an error.
        fs::create_dir(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for OwnDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `shell`, to run `text` with no input and no output.
fn command(shell: &str, text: &str) -> Command {
    let arguments: &[&str] = if shell == "pwsh" { &["-NoProfile", "-NonInteractive", "-Command"] } else { &["-c"] };
    let mut command = Command::new(shell);
    command.args(arguments).arg(text).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

fn is_installed(shell: &str) -> bool {
    command(shell, "exit 0").status().is_ok_and(|status| status.success())
}

/// What `shell` runs of `text`, in the directory `dir`.
fn ran(shell: &str, text: &str, dir: &Path) -> Result<Vec<String>> {
    let notes = dir.join("notes");
    let _ = fs::remove_file(&notes);
    let note = match shell {
        "pwsh" => "function note { $line = ($args | ForEach-Object { '|' + $_ }) -join ''; [IO.File]::AppendAllText('notes', $line + \"`n\") }\n",
        _ => "note() { line=; for word in \"$@\"; do line=\"$line|$word\"; done; printf '%s\\n' \"$line\" >>notes; }\n",
    };
    // How it ends says nothing: a text may be none that it can read.
    command(shell, &format!("{note}{text}")).current_dir(dir).status().map_err(|e| format!("{shell}: {e}"))?;
    Ok(fs::read_to_string(&notes).unwrap_or_default().lines().map(str::to_owned).collect())
}

/// Compares what the shell runs of each text with the text's parts. How many
/// parts a `||` left out.
fn compare(case: &Case) -> Result<usize> {
    let shell = case.shell;
    let dir = OwnDir::new(shell)?;
    let mut random = Random(case.seed);
    let (mut compared, mut skipped) = (0, 0);
    while compared < case.texts {
        let text = random.text();
        // A part may be made of any words, and only `note` says that it ran.
        let Some(parts) = parts(&text).filter(|parts| parts.iter().all(|part| part.starts_with("note "))) else { continue };
        // PowerShell makes a list of `b,c`, and hands over its items.
        if shell == "pwsh" && text.contains(',') {
            continue;
        }
        let (mut wanted, left_out) = wanted(&text, &parts);
        let mut ran = ran(shell, &text, &dir.0)?;
        // The parts of a pipe run side by side.
        ran.sort();
        wanted.sort();
        ensure!(ran == wanted, "{text:?} ran {ran:?}, and its parts are {wanted:?}");
        compared += 1;
        skipped += left_out;
    }
    Ok(skipped)
}

fn self_test_wanted() -> Result {
    for (text, notes, left_out) in [
        ("note a && note 'c d'", vec!["|a", "|c d"], 0),
        ("note \"e f\" g; note h 2>&1", vec!["|e f|g", "|h"], 0),
        ("note a || note b | note i && note -n --x=y", vec!["|a", "|-n|--x=y"], 2),
        ("note a\nnote a", vec!["|a", "|a"], 0),
    ] {
        let parts = parts(text).ok_or_else(|| format!("{text:?} isn't divided"))?;
        let got = wanted(text, &parts);
        ensure!(got.0 == notes && got.1 == left_out, "{text:?}: {got:?}");
    }
    ensure!(parts("note a & note b").is_none(), "a text that the rules don't divide was");
    Ok(())
}

fn self_test_dir() -> Result {
    let dir = OwnDir::new("self-test")?;
    let path = dir.0.clone();
    fs::write(path.join("notes"), "|a\n").map_err(|e| e.to_string())?;
    ensure!(OwnDir::new("self-test").is_err(), "a directory that was there was taken");
    ensure!(path.is_dir(), "the one that failed took the first one's directory away");
    drop(dir);
    ensure!(!path.exists(), "{} is still there", path.display());
    Ok(())
}

/// The harness's own unit tests (`--self-test`); there is no libtest here.
fn self_test() -> i32 {
    type Test = (&'static str, fn() -> Result);
    let tests: [Test; 3] = [("shards", runner::self_test_shard), ("wanted notes", self_test_wanted), ("own directory", self_test_dir)];
    let mut failed = 0;
    for (name, test) in tests {
        match test() {
            Ok(()) => println!("ok      {name}"),
            Err(why) => {
                failed += 1;
                println!("FAILED  {name}: {why}");
            }
        }
    }
    i32::from(failed > 0)
}

fn usage(why: &str) -> ! {
    eprintln!("real_shells: {why}");
    eprintln!("usage: BRINDLE_REAL_SHELLS=1 cargo test -p brindle-rules --test real_shells -- [SHELL…] [--shard K/N] [--list | --self-test]");
    process::exit(2);
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if env::var("BRINDLE_REAL_SHELLS").as_deref() != Ok("1") {
        println!("real_shells: skipped (set BRINDLE_REAL_SHELLS=1 to run; it starts the shells that are installed)");
        return;
    }
    if args.iter().any(|a| a == "--self-test") {
        process::exit(self_test());
    }
    let selection = Selection::parse(&args).unwrap_or_else(|why| usage(&why));
    let selected = selection.select(CASES.iter().collect(), |case| case.shell);
    if args.iter().any(|a| a == "--list") {
        for case in &selected {
            println!("{}", case.shell);
        }
        return;
    }
    let (mut compared, mut missing, mut failed) = (Vec::new(), Vec::new(), Vec::new());
    for case in selected {
        let shell = case.shell;
        if !is_installed(shell) {
            println!("skipped {shell}: no `{shell}` on the PATH starts; install it to compare it");
            missing.push(shell);
            continue;
        }
        match compare(case) {
            Ok(left_out) => {
                println!("ok      {shell}: {} texts compared, with {left_out} parts that a `||` left out", case.texts);
                compared.push(shell);
            }
            Err(why) => {
                println!("FAILED  {shell}: {why}");
                failed.push(shell);
            }
        }
    }
    let named = |shells: &[&str]| if shells.is_empty() { "none".to_owned() } else { shells.join(", ") };
    println!("real_shells: the same: {}; different: {}; missing: {}", named(&compared), named(&failed), named(&missing));
    if !failed.is_empty() {
        process::exit(1);
    }
}
