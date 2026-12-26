//! The rules that "Always allow in Brindle…" offers for a request (OpenSpec
//! change `agents-permission-rules`, decision 11), the narrowest first.

use serde_json::Value;

use crate::command;
use crate::decide::{Decision, List, ListForm, RuleForm, RuleSet, Verdict, decide};
use crate::request::{Act, CommandForm, Request};

/// A filter that allows the request it was made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub allows: Allows,
    /// The filter's text, as a rule's `when`.
    pub filter: String,
}

/// What a suggestion allows, in Brindle's words beside its filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Allows {
    /// This command exactly.
    ThisCommand,
    /// These first words, with any arguments.
    AnyArguments(String),
    /// These files exactly.
    TheseFiles,
    /// Every file in the session's directory.
    TheDirectory,
    /// This tool of this MCP server, with any arguments.
    ThisTool,
    /// This URL exactly.
    ThisUrl,
}

/// The programs for which "any arguments" is any program at all, or the loss
/// of any file: they run what they are given, or remove it. The list only
/// narrows what is suggested. A version at the end of a name doesn't count.
const RUNS_ANYTHING: [&str; 44] = [
    // Shells, and the words by which they run something.
    "sh", "bash", "zsh", "dash", "fish", "ksh", "csh", "tcsh", "busybox", "cmd", "powershell", "pwsh", "wsl",
    "eval", "exec", "source", ".", "command",
    // Programs that start another.
    "sudo", "doas", "su", "env", "nohup", "nice", "time", "timeout", "xargs", "find", "ssh", "npx", "bunx", "uvx",
    // Languages.
    "python", "py", "node", "deno", "bun", "perl", "ruby", "php", "lua", "awk",
    // Removal.
    "rm", "del",
];

/// What to offer for `request`: nothing when no rule may allow it, or when
/// nothing that is known of it makes a rule. Each allows this request, as the
/// server would decide it by that rule alone.
pub fn suggest(request: &Request) -> Vec<Suggestion> {
    let Ok(act) = request.act() else {
        return Vec::new();
    };
    let candidates = match act {
        Act::Command { text, form } => {
            let exactly = Suggestion { allows: Allows::ThisCommand, filter: format!(".command == {}", quoted(text)) };
            let words = match form {
                CommandForm::Simple => any_arguments(text),
                CommandForm::Compound => None,
            };
            let runs = words.map(|words| Suggestion {
                filter: format!("runs({})", quoted(&words)),
                allows: Allows::AnyArguments(words),
            });
            [Some(exactly), runs].into_iter().flatten().collect()
        }
        Act::Files => files(request.json()),
        Act::Mcp(tool) => {
            let filter = format!(".mcp.server == {} and .mcp.tool == {}", quoted(&tool.server), quoted(&tool.tool));
            vec![Suggestion { allows: Allows::ThisTool, filter }]
        }
        Act::Other => url(request.json()).into_iter().collect(),
    };
    candidates.into_iter().filter(|suggestion| allows(&suggestion.filter, request)).collect()
}

/// `text` as a filter writes it.
fn quoted(text: &str) -> String {
    Value::from(text).to_string()
}

/// The program and its first argument, when that is a plain word, or the
/// program alone.
fn any_arguments(command: &str) -> Option<String> {
    let words = command::simple_words(command)?;
    let (program, rest) = words.split_first()?;
    // `A=1 make` runs `make` with a variable, and starts with neither.
    if program.contains('=') || runs_anything(program) {
        return None;
    }
    let is_plain = |word: &&&str| {
        word.starts_with(|c: char| c.is_ascii_alphabetic())
            && word.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
    };
    Some(match rest.first().filter(is_plain) {
        Some(first) => format!("{program} {first}"),
        None => (*program).to_string(),
    })
}

fn runs_anything(program: &str) -> bool {
    let name = program.rsplit('/').next().unwrap_or(program).to_ascii_lowercase();
    let name = [".exe", ".cmd", ".bat"].iter().find_map(|end| name.strip_suffix(end)).unwrap_or(&name);
    let unversioned = name.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-'));
    RUNS_ANYTHING.contains(&name) || RUNS_ANYTHING.contains(&unversioned)
}

fn files(json: &Value) -> Vec<Suggestion> {
    let Some(kind @ ("edit" | "read")) = json.get("kind").and_then(Value::as_str) else {
        return Vec::new();
    };
    let paths = json.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
    let each: Vec<String> = paths.map(|path| format!(". == {}", quoted(path))).collect();
    vec![
        Suggestion {
            allows: Allows::TheseFiles,
            filter: format!(".kind == \"{kind}\" and (.paths | all({}))", each.join(" or ")),
        },
        Suggestion { allows: Allows::TheDirectory, filter: format!(".kind == \"{kind}\" and inside(.cwd)") },
    ]
}

fn url(json: &Value) -> Option<Suggestion> {
    let is_fetch = json.get("kind").and_then(Value::as_str) == Some("fetch");
    let url = json.get("rawInput")?.get("url")?.as_str().filter(|_| is_fetch)?;
    Some(Suggestion { allows: Allows::ThisUrl, filter: format!(".kind == \"fetch\" and .rawInput.url == {}", quoted(url)) })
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

    fn any(words: &str) -> Allows {
        Allows::AnyArguments(words.into())
    }

    #[test]
    fn a_simple_command_is_offered_exactly_and_with_any_arguments() {
        for (text, words) in [
            ("cargo test -p brindle", "cargo test"),
            ("cargo test 2>&1", "cargo test"),
            ("make", "make"),
            ("ls -la", "ls"),
            ("ls /w/a", "ls"),
            ("./run.sh now", "./run.sh now"),
            ("git commit -m \"a b\"", "git commit"),
            ("seq 1 4", "seq"),
            ("makefile2 a", "makefile2 a"),
        ] {
            let exactly = format!(".command == {}", quoted(text));
            offers(command(text), &[(Allows::ThisCommand, exactly.as_str()), (any(words), format!("runs(\"{words}\")").as_str())]);
        }
    }

    #[test]
    fn a_program_that_runs_what_it_is_given_is_offered_exactly_only() {
        for text in [
            "bash -c ls", "/bin/sh a", "sudo ls", "env ls", "xargs ls", "find /w -delete", "ssh host ls", "python a.py", "python3 a.py",
            "python3.12 -m unittest", "/usr/bin/python3 a", "node a.js", "perl a", "ruby a", "npx a", "eval ls", "exec ls", "rm a", "RM a",
            "cmd /c echo", "pwsh.exe -File a", "FOO=1 make", ". a", "time ls",
        ] {
            offers(command(text), &[(Allows::ThisCommand, format!(".command == {}", quoted(text)).as_str())]);
        }
    }

    #[test]
    fn a_compound_command_is_offered_whole() {
        for text in ["cargo test 2>&1 | tail -20", "a \\(b) \"c\" \\\\( && d", "printf '\u{1}é\n' > \u{202e}a", "ls\nls"] {
            offers(command(text), &[(Allows::ThisCommand, format!(".command == {}", quoted(text)).as_str())]);
        }
        // One that is longer than a filter can be.
        offers(command(&format!("ls | {}", "a".repeat(4096))), &[]);
    }

    /// In another directory, `runs` doesn't hold.
    #[test]
    fn a_command_elsewhere_is_offered_exactly_only() {
        let elsewhere = Facts { raw_input: Some(json!({"command": "make", "cwd": "/x"})), ..facts(ToolKind::Execute) };
        offers(elsewhere, &[(Allows::ThisCommand, r#".command == "make""#)]);
    }

    #[test]
    fn an_edit_or_a_read_is_offered_by_its_files_and_by_the_directory() {
        for (kind, name) in [(ToolKind::Edit, "edit"), (ToolKind::Read, "read")] {
            let one = format!(".kind == \"{name}\" and (.paths | all(. == \"/w/a.rs\"))");
            let there = format!(".kind == \"{name}\" and inside(.cwd)");
            offers(files(kind, &["/w/a.rs"]), &[(Allows::TheseFiles, one.as_str()), (Allows::TheDirectory, there.as_str())]);
            let two = format!(".kind == \"{name}\" and (.paths | all(. == \"/w/a\" or . == \"/x/b\"))");
            offers(files(kind, &["/w/a", "/x/b"]), &[(Allows::TheseFiles, two.as_str())]);
            offers(files(kind, &["/w/.git/a"]), &[(Allows::TheseFiles, format!(".kind == \"{name}\" and (.paths | all(. == \"/w/.git/a\"))").as_str())]);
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
        offers(fetch("https://example.com/?a=\"b\""), &[(Allows::ThisUrl, r#".kind == "fetch" and .rawInput.url == "https://example.com/?a=\"b\"""#)]);
        offers(Facts { raw_input: Some(json!({"query": "a"})), ..facts(ToolKind::Fetch) }, &[]);
        offers(Facts { raw_input: Some(json!({"url": "a"})), ..facts(ToolKind::Search) }, &[]);
    }

    #[test]
    fn a_request_that_no_rule_may_allow_is_offered_nothing() {
        offers(Facts { asked: Asked::Again, ..command("make") }, &[]);
        offers(Facts { options: Vec::new(), ..command("make") }, &[]);
        offers(facts(ToolKind::SwitchMode), &[]);
    }
}
