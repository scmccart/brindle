//! The rules that "Always allow in Brindle…" offers for a request (OpenSpec
//! change `agents-permission-rules`, decision 11), the narrowest first.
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

/// The first words that are offered with any arguments. Any other command is
/// offered exactly only: a program may run what it is given, or write where it
/// is told to, and there is no list of all that do. These build and test the
/// project, and so run what it holds anyway, or only look at it. A person can
/// write any other `runs`.
const ANY_ARGUMENTS: [&str; 25] = [
    "cargo build", "cargo check", "cargo clippy", "cargo test", "cargo bench", "cargo doc", "go build", "go test", "go vet",
    "dotnet build", "dotnet test", "npm test", "pnpm test", "yarn test", "make", "just", "ctest", "pytest", "mypy", "tsc",
    "git status", "ls", "pwd", "date", "wc",
];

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
            let exactly = Suggestion {
                allows: Allows::ThisCommandHere,
                filter: format!(".command == {} and {}", quoted(text), here(json)),
            };
            let words = match form {
                CommandForm::Simple => any_arguments(text),
                CommandForm::Compound => None,
            };
            let runs = words.map(|words| Suggestion {
                filter: format!("runs({})", quoted(words)),
                allows: Allows::AnyArguments(words.to_string()),
            });
            [Some(exactly), runs].into_iter().flatten().collect()
        }
        Act::Files => files(json),
        Act::Mcp(tool) => {
            let filter = format!(".mcp.server == {} and .mcp.tool == {}", quoted(&tool.server), quoted(&tool.tool));
            vec![Suggestion { allows: Allows::ThisTool, filter }]
        }
        // A fetch with a method or a body is unclear, so no rule allows one
        // by its URL.
        Act::Fetch => json.get("rawInput").and_then(|input| text(input, "url")).into_iter().map(this_url).collect(),
        Act::Search => Vec::new(),
    };
    candidates.into_iter().filter(|suggestion| allows(&suggestion.filter, request)).collect()
}

/// `text` as a filter writes it.
fn quoted(text: &str) -> String {
    Value::from(text).to_string()
}

fn text<'v>(object: &'v Value, name: &str) -> Option<&'v str> {
    object.get(name).and_then(Value::as_str)
}

fn session(json: &Value) -> &str {
    text(json, "cwd").unwrap_or_default()
}

/// The directory that a request's command runs in. One that the agent doesn't
/// say, or doesn't say whole, is the session's, and a rule is for sessions in
/// other directories too.
fn here(json: &Value) -> String {
    let cwd = session(json);
    match text(json, "directory") {
        Some(directory) if path::is_whole(directory, cwd) => format!(".directory == {}", quoted(directory)),
        Some(directory) => format!(".directory == {} and .cwd == {}", quoted(directory), quoted(cwd)),
        None => format!(".directory == null and .cwd == {}", quoted(cwd)),
    }
}

fn any_arguments(command: &str) -> Option<&'static str> {
    let given = command::simple_words(command)?;
    ANY_ARGUMENTS.into_iter().find(|known| {
        let known: Vec<&str> = known.split(' ').collect();
        given.starts_with(&known)
    })
}

fn files(json: &Value) -> Vec<Suggestion> {
    let Some(kind @ ("edit" | "read")) = text(json, "kind") else {
        return Vec::new();
    };
    let cwd = session(json);
    let paths = json.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
    let paths: Vec<&str> = paths.collect();
    let each: Vec<String> = paths.iter().map(|path| format!(". == {}", quoted(path))).collect();
    let these = format!(".kind == \"{kind}\" and (.paths | all({}))", each.join(" or "));
    // A relative path is another file in another session.
    let there = if paths.iter().all(|path| path::is_whole(path, cwd)) { String::new() } else { format!(" and .cwd == {}", quoted(cwd)) };
    vec![
        Suggestion { allows: Allows::TheseFiles, filter: these + &there },
        Suggestion { allows: Allows::TheDirectory, filter: format!(".kind == \"{kind}\" and inside(.cwd)") },
    ]
}

fn this_url(url: &str) -> Suggestion {
    Suggestion { allows: Allows::ThisUrl, filter: format!(".kind == \"fetch\" and .rawInput.url == {}", quoted(url)) }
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
        format!(".command == {} and .directory == null and .cwd == \"/w\"", quoted(text))
    }

    fn within(text: &str, directory: &str) -> Facts {
        Facts { raw_input: Some(json!({"command": text, "cwd": directory})), ..facts(ToolKind::Execute) }
    }

    #[test]
    fn a_known_command_is_offered_exactly_and_with_any_arguments() {
        for (text, words) in [
            ("cargo test -p brindle", "cargo test"),
            ("cargo test 2>&1", "cargo test"),
            ("make", "make"),
            ("ls -la", "ls"),
            ("git status", "git status"),
        ] {
            let runs = format!("runs(\"{words}\")");
            offers(command(text), &[(Allows::ThisCommandHere, exactly(text).as_str()), (Allows::AnyArguments(words.into()), runs.as_str())]);
        }
    }

    /// With any arguments, each of these runs any program, or writes or
    /// removes any file.
    #[test]
    fn any_other_command_is_offered_exactly_only() {
        for text in [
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
