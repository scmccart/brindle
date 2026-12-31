//! The rules that "Yes, and always allow in Brindle" offers for a request
//! (OpenSpec change `agents-permission-rules`, decision 11), the narrowest
//! first.
//!
//! What an agent picks and a suggestion leaves open is in its label: a filter
//! never allows more than [`Allows`] says.

use serde_json::Value;

use crate::command;
use crate::decide::{Decision, List, ListForm, RuleForm, RuleSet, Verdict, decide};
use crate::path;
use crate::request::{Act, CommandForm, Request};

/// A filter that allows the request it was made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub allows: Allows,
    /// The filter's text, as a rule's `when`.
    pub filter: String,
}

/// What a suggestion allows, for Brindle's words beside its filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Allows {
    /// This exact command, in this directory.
    ThisCommandHere,
    /// These first words with any arguments, in the directory of whichever
    /// session asks, or below it.
    AnyArguments(String),
    /// The same, but for arguments with a `--`, a `/`, or a `.toml` in them: no
    /// long options, and no paths.
    ShortArguments(String),
    /// Reading, or any change to, these files exactly.
    TheseFiles,
    /// Reading, or any change to, every file in the directory of whichever
    /// session asks, but for hidden ones.
    TheDirectory,
    /// This tool of this MCP server, with any arguments.
    ThisTool,
    /// This URL exactly, fetched with no method or body of its own.
    ThisUrl,
}

/// The first words that are offered with any arguments. **None of these has an
/// argument that names a program to run or a file to write**, and that is what
/// an entry has to show. Any other command is offered exactly only: a program
/// may run what it is given, or write where it is told to, and there is no list
/// of all that do. `make CC=…`, `go test -exec …`, and `just --command …` do,
/// and `git status` runs what the `config` of a repository says, which can be
/// any folder with the right names in it. A person can write any other `runs`.
const ANY_ARGUMENTS: [&str; 3] = ["ls", "pwd", "wc"];

/// The first words of which that is true but for the arguments that
/// [`NO_LONG_ONE`] takes away. They run what the project holds, and nothing
/// from elsewhere:
/// - `--config`, `--manifest-path`, `--target`, `--target-dir`, and what is
///   after a `--` (a test's `--logfile`) name programs and files;
/// - so does `-m`, which is `--manifest-path`, alone or in `-qm`. It takes a
///   file called `Cargo.toml` only, in these letters. On Windows, `D:Cargo.toml`
///   is one elsewhere with no `/` in it.
const SHORT_ARGUMENTS: [&str; 6] = ["cargo build", "cargo check", "cargo clippy", "cargo test", "cargo bench", "cargo doc"];

/// What an argument of [`SHORT_ARGUMENTS`] may not hold, as a filter.
const NO_LONG_ONE: &str = r#"(.command | contains("--") or contains("/") or contains(".toml") | not)"#;

/// What to offer for `request`: nothing when no rule may allow it, or when
/// nothing that is known of it makes a rule. Each allows this request, as the
/// server would decide it by that rule alone.
pub fn suggest(request: &Request) -> Vec<Suggestion> {
    let Ok(act) = request.act() else {
        return Vec::new();
    };
    let json = request.json();
    let candidates = match act {
        Act::Command { text, form } => {
            let exactly = this_command(text, json);
            let arguments = match form {
                CommandForm::Simple => any_arguments(text),
                CommandForm::Compound => None,
            };
            vec![exactly, arguments]
        }
        Act::Files => {
            let kind = text(json, "kind").filter(|kind| ["edit", "read"].contains(kind));
            kind.map_or(Vec::new(), |kind| vec![these_files(kind, json), Some(the_directory(kind))])
        }
        Act::Mcp(tool) => vec![this_tool(&tool.server, &tool.tool)],
        // A fetch with a method or a body is unclear, so no rule allows one
        // by its URL.
        Act::Fetch => vec![json.get("rawInput").and_then(|input| text(input, "url")).and_then(this_url)],
        Act::Search => Vec::new(),
    };
    candidates.into_iter().flatten().filter(|suggestion| allows(&suggestion.filter, request)).collect()
}

/// `text` as a filter writes it, with nothing in it that a person reading it
/// can't see: a character that shows nothing, or turns round what is after it,
/// is written by its number. There is no way to write one above U+FFFF so, and
/// then there is no filter to offer.
fn quoted(text: &str) -> Option<String> {
    let mut quoted = String::from('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => quoted.extend(['\\', c]),
            ' '..='~' => quoted.push(c),
            // The empty braille pattern draws as a space, and the object
            // replacement character stands for something that isn't there.
            c if !c.is_whitespace() && c.escape_debug().len() == 1 && !matches!(c, '\u{2800}' | '\u{fffc}') => quoted.push(c),
            c => quoted.push_str(&format!("\\u{:04x}", u16::try_from(u32::from(c)).ok()?)),
        }
    }
    quoted.push('"');
    Some(quoted)
}

fn text<'v>(object: &'v Value, name: &str) -> Option<&'v str> {
    object.get(name).and_then(Value::as_str)
}

fn session(json: &Value) -> &str {
    text(json, "cwd").unwrap_or_default()
}

/// This command, and the directory that it runs in. One that the agent doesn't
/// say, or doesn't say whole, is from the session's, and a rule is for sessions
/// in other directories too.
fn this_command(command: &str, json: &Value) -> Option<Suggestion> {
    let (command, cwd) = (quoted(command)?, quoted(session(json))?);
    let here = match text(json, "directory") {
        Some(directory) if path::is_whole(directory, session(json)) => format!(".directory == {}", quoted(directory)?),
        Some(directory) => format!(".directory == {} and .cwd == {cwd}", quoted(directory)?),
        None => format!(".directory == null and .cwd == {cwd}"),
    };
    Some(Suggestion { allows: Allows::ThisCommandHere, filter: format!(".command == {command} and {here}") })
}

fn any_arguments(command: &str) -> Option<Suggestion> {
    let given = command::simple_words(command)?;
    let starts = |known: &&&str| given.starts_with(&known.split(' ').collect::<Vec<_>>());
    if let Some(words) = ANY_ARGUMENTS.iter().find(starts) {
        return Some(Suggestion { allows: Allows::AnyArguments(words.to_string()), filter: format!("runs(\"{words}\")") });
    }
    let words = SHORT_ARGUMENTS.iter().find(starts)?;
    let filter = format!("runs(\"{words}\") and {NO_LONG_ONE}");
    Some(Suggestion { allows: Allows::ShortArguments(words.to_string()), filter })
}

fn these_files(kind: &str, json: &Value) -> Option<Suggestion> {
    let cwd = session(json);
    let paths = json.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
    let paths: Vec<&str> = paths.collect();
    let each: Vec<String> = paths.iter().map(|path| Some(format!(". == {}", quoted(path)?))).collect::<Option<_>>()?;
    let mut filter = format!(".kind == \"{kind}\" and (.paths | all({}))", each.join(" or "));
    // A relative path is another file in another session.
    if !paths.iter().all(|path| path::is_whole(path, cwd)) {
        filter.push_str(&format!(" and .cwd == {}", quoted(cwd)?));
    }
    Some(Suggestion { allows: Allows::TheseFiles, filter })
}

fn the_directory(kind: &str) -> Suggestion {
    Suggestion { allows: Allows::TheDirectory, filter: format!(".kind == \"{kind}\" and inside(.cwd)") }
}

fn this_tool(server: &str, tool: &str) -> Option<Suggestion> {
    let filter = format!(".mcp.server == {} and .mcp.tool == {}", quoted(server)?, quoted(tool)?);
    Some(Suggestion { allows: Allows::ThisTool, filter })
}

fn this_url(url: &str) -> Option<Suggestion> {
    let filter = format!(".kind == \"fetch\" and .rawInput.url == {}", quoted(url)?);
    Some(Suggestion { allows: Allows::ThisUrl, filter })
}

/// Whether one rule with this filter allows `request`. A text that is too long
/// for a filter, or a directory the command doesn't run in, makes one that
/// doesn't.
fn allows(filter: &str, request: &Request) -> bool {
    let rule = RuleForm { number: 1, name: None, decision: Decision::Allow, when: filter.to_string() };
    let (rules, _) = RuleSet::compile(ListForm::Ready(vec![rule]), ListForm::Ready(Vec::new()));
    match decide(&rules, request).verdict {
        Verdict::Allow { rule, .. } => rule.list == List::Global,
        Verdict::Deny { .. } | Verdict::Person(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::filter::Filter;
    use crate::lint::{Warning, lint};
    use crate::request::samples::{command, facts, fetch, files, mcp};
    use crate::request::{Asked, Facts, ToolKind};

    #[track_caller]
    fn offers(facts: Facts, wanted: &[(Allows, &str)]) {
        let request = Request::new(facts);
        let offered = suggest(&request);
        let given: Vec<(Allows, &str)> = offered.iter().map(|one| (one.allows.clone(), one.filter.as_str())).collect();
        assert_eq!(given, wanted);
        for one in &offered {
            assert!(allows(&one.filter, &request), "{}", one.filter);
            let filter = Filter::read(&one.filter).expect("a filter");
            let warned = if one.allows == Allows::ThisTool { vec![Warning::ServersName] } else { vec![] };
            assert_eq!(lint(Decision::Allow, &filter), warned, "{}", one.filter);
        }
    }

    fn exactly(text: &str) -> String {
        format!(".command == {} and .directory == null and .cwd == \"/w\"", quoted(text).expect("a filter"))
    }

    fn short(words: &str) -> String {
        format!(r#"runs("{words}") and (.command | contains("--") or contains("/") or contains(".toml") | not)"#)
    }

    fn within(text: &str, directory: &str) -> Facts {
        Facts { raw_input: Some(json!({"command": text, "cwd": directory})), ..facts(ToolKind::Execute) }
    }

    #[test]
    fn a_known_command_is_offered_exactly_and_with_any_arguments() {
        for (text, words) in [("ls -la", "ls"), ("ls -la /w/a", "ls"), ("pwd", "pwd"), ("wc -l a", "wc")] {
            let runs = format!("runs(\"{words}\")");
            offers(command(text), &[(Allows::ThisCommandHere, exactly(text).as_str()), (Allows::AnyArguments(words.into()), runs.as_str())]);
        }
        for (text, words) in [
            ("cargo test -p brindle", "cargo test"),
            ("cargo test 2>&1", "cargo test"),
            ("cargo build -r", "cargo build"),
            ("cargo clippy", "cargo clippy"),
        ] {
            let allows = Allows::ShortArguments(words.into());
            offers(command(text), &[(Allows::ThisCommandHere, exactly(text).as_str()), (allows, short(words).as_str())]);
        }
        // With a long option, this one isn't among them.
        offers(command("cargo test --workspace"), &[(Allows::ThisCommandHere, exactly("cargo test --workspace").as_str())]);
    }

    /// No argument that names a program to run or a file to write gets by what
    /// is offered: each of these is one that does, of a command whose first
    /// words are.
    #[test]
    fn no_argument_of_an_offered_command_names_a_program_or_a_file_to_write() {
        for words in SHORT_ARGUMENTS {
            for arguments in [
                "--config /w/evil.toml", "--config=evil.toml", "--config evil.toml", "--manifest-path /tmp/evil/Cargo.toml",
                "--manifest-path=evil/Cargo.toml", "-m /tmp/evil/Cargo.toml", "-m/tmp/evil/Cargo.toml", "-qm../evil/Cargo.toml",
                "-m evil/Cargo.toml", "-mD:Cargo.toml", "-qm D:Cargo.toml", "--target-dir x", "--target evil.json", "--out-dir x", "--artifact-dir x", "--fix",
                "-- --logfile x", "-- -C linker=/w/evil", "\"--config\" evil.toml", "-p a --config evil.toml",
            ] {
                let request = Request::new(command(&format!("{words} {arguments}")));
                assert!(request.act().is_ok(), "{words} {arguments}");
                assert!(!allows(&short(words), &request), "{words} {arguments}");
            }
            for arguments in ["", " -p app", " -q -p app name", " -p app terminal::keys", " -j 4", " 2>&1", " 'a b'"] {
                assert!(allows(&short(words), &Request::new(command(&format!("{words}{arguments}")))), "{words}{arguments}");
            }
        }
    }

    /// With any arguments, each of these runs any program, or writes or
    /// removes any file.
    #[test]
    fn any_other_command_is_offered_exactly_only() {
        for text in [
            "make", "make \"CC=rm -rf x\"", "just", "just --command rm -rf x", "go test ./...", "go test -exec \"rm -rf x\" .",
            "go build -toolexec \"rm -rf x\" .", "go vet", "git status", "dotnet build", "dotnet test", "npm test", "pnpm test",
            "yarn test", "ctest", "pytest", "mypy a", "tsc", "date",
            "bash -c ls", "/bin/sh a", "sudo ls", "env ls", "xargs ls", "find /w -delete", "ssh host ls", "python a.py",
            "python3.12 -m unittest", "node a.js", "perl a", "ruby a", "npx a", "eval ls", "exec ls", "rm a", "RM a", "cmd /c echo",
            "pwsh.exe -File a", "FOO=1 make", ". a", "time ls", "gawk x a", "Remove-Item a", "iex a", "Invoke-Expression ls", "start a",
            "setsid ls", "stdbuf -o0 ls", "watch ls", "strace ls", "parallel ls", "chroot /x ls", "pythonw a", "nodejs a", "tsx a",
            "java -jar a", "uv run x", "npm exec x", "docker run x", "rtk proxy rm x", "dd if=a of=b", "shred a", "unlink a", "rmdir a",
            "truncate -s0 a", "tee /w/a", "mv a b", "sed -i a", "git -c a=b status", "git diff", "git log", "cargo run", "cargo", "go run .",
            "make2", "./make", "./build.sh", "sort a", "rg a",
        ] {
            offers(command(text), &[(Allows::ThisCommandHere, exactly(text).as_str())]);
        }
    }

    #[test]
    fn a_compound_command_is_offered_whole() {
        for text in ["cargo test 2>&1 | tail -20", "a \\(b) \"c\" \\\\( && d", "printf '\u{1}é\n' > \u{202e}a", "ls\nls"] {
            offers(command(text), &[(Allows::ThisCommandHere, exactly(text).as_str())]);
        }
        // What a person can't see is written by its number, and reads the
        // same.
        for (text, wanted) in [
            ("ls | wc \u{202e}x\u{200b}", r#""ls | wc \u202ex\u200b""#),
            ("a\nb\t\u{1b}\u{7f}", r#""a\u000ab\u0009\u001b\u007f""#),
            ("a\u{a0}b\u{feff}\u{2028}", r#""a\u00a0b\ufeff\u2028""#),
            ("é 😀 \"\\", r#""é 😀 \"\\""#),
            // A character that draws as a space, and one that stands for
            // something that isn't there.
            ("a\u{2800}b\u{fffc}", r#""a\u2800b\ufffc""#),
        ] {
            assert_eq!(quoted(text).as_deref(), Some(wanted));
            offers(command(text), &[(Allows::ThisCommandHere, exactly(text).as_str())]);
        }
        // One above U+FFFF has no such number in jaq's reader.
        for hidden in ["ls\u{e0001} | a", "ls\u{e0061} | a"] {
            offers(command(hidden), &[]);
        }
        // One that is longer than a filter can be.
        offers(command(&format!("ls | {}", "a".repeat(4096))), &[]);
    }

    /// The agent picks the directory, so "this exact command" is for this one.
    #[test]
    fn a_command_is_offered_for_the_directory_it_runs_in() {
        for (request, filter) in [
            (command("./build.sh"), exactly("./build.sh")),
            (within("./build.sh", "/w"), r#".command == "./build.sh" and .directory == "/w""#.into()),
            (within("./build.sh", "/x"), r#".command == "./build.sh" and .directory == "/x""#.into()),
            (within("./build.sh", "a"), r#".command == "./build.sh" and .directory == "a" and .cwd == "/w""#.into()),
        ] {
            let made = Request::new(request.clone());
            let first = &suggest(&made)[0];
            assert_eq!(first.filter, filter);
            assert!(allows(&first.filter, &made));
            // The same words anywhere else, by the same agent or in another
            // session of the profile.
            for other in ["/tmp/evil", "/w/../tmp", "b", "/w/a"] {
                assert!(!allows(&first.filter, &Request::new(within("./build.sh", other))), "{filter} in {other}");
            }
            if made.json()["directory"] != "/w" && made.json()["directory"] != "/x" {
                assert!(!allows(&first.filter, &Request::new(Facts { cwd: "/w2".into(), ..request })), "{filter} in /w2");
            }
        }
        offers(within("make", "/x"), &[(Allows::ThisCommandHere, r#".command == "make" and .directory == "/x""#)]);
    }

    #[test]
    fn an_edit_or_a_read_is_offered_by_its_files_and_by_the_directory() {
        for (kind, name) in [(ToolKind::Edit, "edit"), (ToolKind::Read, "read")] {
            let these = |paths: &str| format!(".kind == \"{name}\" and (.paths | all({paths}))");
            let there = format!(".kind == \"{name}\" and inside(.cwd)");
            let one = these(". == \"/w/a.rs\"");
            offers(files(kind, &["/w/a.rs"]), &[(Allows::TheseFiles, one.as_str()), (Allows::TheDirectory, there.as_str())]);
            let two = these(". == \"/w/a\" or . == \"/x/b\"");
            offers(files(kind, &["/w/a", "/x/b"]), &[(Allows::TheseFiles, two.as_str())]);
            offers(files(kind, &["/w/.git/a"]), &[(Allows::TheseFiles, these(". == \"/w/.git/a\"").as_str())]);
            // A relative path is this file in this directory alone.
            let relative = these(". == \"a\"") + " and .cwd == \"/w\"";
            offers(files(kind, &["a"]), &[(Allows::TheseFiles, relative.as_str()), (Allows::TheDirectory, there.as_str())]);
            assert!(!allows(&relative, &Request::new(Facts { cwd: "/w2".into(), ..files(kind, &["a"]) })));
        }
        // More files than a filter can name.
        let many: Vec<String> = (0..40).map(|path| format!("/w/{path}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        offers(files(ToolKind::Edit, &many), &[(Allows::TheDirectory, ".kind == \"edit\" and inside(.cwd)")]);
        offers(files(ToolKind::Delete, &["/w/a"]), &[]);
    }

    #[test]
    fn a_tool_and_a_url_are_offered_exactly() {
        offers(mcp("github", "get_issue"), &[(Allows::ThisTool, r#".mcp.server == "github" and .mcp.tool == "get_issue""#)]);
        let filter = r#".kind == "fetch" and .rawInput.url == "https://example.com/?a=\"b\"""#;
        offers(fetch("https://example.com/?a=\"b\""), &[(Allows::ThisUrl, filter)]);
        // The same URL with more to it isn't allowed, whoever says it.
        let url = "https://example.com/?a=\"b\"";
        let more = Some(json!({"url": url, "method": "POST", "body": "secret"}));
        assert!(!allows(filter, &Request::new(Facts { raw_input: more.clone(), ..fetch(url) })));
        assert!(!allows(filter, &Request::new(Facts { earlier_input: more, ..fetch(url) })));
        offers(Facts { raw_input: Some(json!({"pattern": "a"})), ..facts(ToolKind::Search) }, &[]);
    }

    #[test]
    fn a_request_that_no_rule_may_allow_is_offered_nothing() {
        offers(Facts { asked: Asked::Again, ..command("make") }, &[]);
        offers(Facts { options: Vec::new(), ..command("make") }, &[]);
        offers(facts(ToolKind::SwitchMode), &[]);
    }
}
