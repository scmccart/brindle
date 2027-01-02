//! What a rule may do that its writer didn't mean (OpenSpec change
//! `agents-permission-rules`, decision 6). A warning never stops a rule. What
//! one recommends is shown by a test to do what it says.

use std::fmt;

use serde_json::{Value, json};

use crate::decide::Decision;
use crate::filter::{Comparison, Filter, Function, Join, Node, Step};
use crate::run::{Answer, Failure, Mode, Output, Steps};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    /// An `allow` reads words that the model chose.
    AgentsWords,
    /// An `allow` looks at a part of a command's text.
    PartOfACommand,
    /// An `allow` goes by what isn't in a command's text, or by its length,
    /// which each part of a joined command may pass where the whole doesn't.
    LostInParts,
    /// An `allow` goes by a word anywhere in a command.
    WordAnywhere,
    /// An `allow` goes by `runs` being false, which another name of the
    /// program is enough for.
    NotRuns,
    /// An `allow` names a command, and not the directory it runs in.
    AnyDirectory,
    /// An `allow` reads nothing that tells one request from another.
    Everything,
    /// An `allow` goes by an MCP server's name.
    ServersName,
    /// A `deny` goes by `runs`, which a program started by another escapes.
    DenyWithRuns,
    /// A `deny` or an `ask` that reads the command fails on a request with
    /// none.
    FailsWithoutCommand,
    /// A `deny` or an `ask` fails on a request without another value.
    FailsWithoutValue,
    /// A `deny` or an `ask` goes by `inside`, which isn't true of a request
    /// with only some paths there.
    MissesSomePaths,
    /// A `deny` or an `ask` goes by `inside` being false, which it is of a
    /// request with no path.
    MatchesWithoutPaths,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Warning::AgentsWords => "The agent words this, so it proves nothing",
            Warning::PartOfACommand => "This reads only a part of the command. Use `runs`, which takes one simple command",
            Warning::LostInParts => {
                "A joined command is tried part by part, so `a | sh` passes a test that `| sh` isn't in it. Name what is allowed with `runs`"
            }
            Warning::WordAnywhere => "Matches the word anywhere in a command. Use `runs`, which takes a command's first words",
            Warning::NotRuns => {
                "Another name of the program passes this. `mentions(\"…\") | not` lets fewer pass, and naming what is allowed lets none"
            }
            Warning::AnyDirectory => {
                "Allows this command in any directory, which the agent picks. Add `and .directory == null and .cwd == \"…\"`"
            }
            Warning::Everything => "Allows everything Brindle can read whole",
            Warning::ServersName => "A project's own configuration can give a server this name",
            Warning::DenyWithRuns => "Use `mentions`, or `env rm …` is asked about and not denied",
            Warning::FailsWithoutCommand => {
                "Fails on a request with no command, so each is asked. Put `.kind == \"execute\" and` before it, or use `mentions`"
            }
            Warning::FailsWithoutValue => {
                "Fails on a request that doesn't have this value, so each is asked. Put a test before it, such as `.directory != null and`"
            }
            Warning::MissesSomePaths => {
                "Doesn't match a request with only some of its paths inside, which is asked about. Use `.paths[] | ascii_downcase | contains(\"…\")` with the directory's name in small letters, which matches a little more"
            }
            Warning::MatchesWithoutPaths => {
                "Matches every request that names no path, a command included. Put `.paths[0] != null and` before it"
            }
        })
    }
}

/// The fields of a request that are the same for every one of a session.
const OF_THE_SESSION: [&str; 4] = ["profile", "cwd", "host", "options"];

/// What to warn of in a rule, each once.
pub fn lint(decision: Decision, filter: &Filter) -> Vec<Warning> {
    let samples = Samples::new();
    let node = &filter.0;
    let mut warnings = Vec::new();
    let mut warn = |holds: bool, warning| {
        if holds {
            warnings.push(warning);
        }
    };
    let any = |holds: &dyn Fn(&Node) -> bool| any_part(node, false, &|part, _| holds(part));
    let reads = |names: &[&str]| any(&|part| reads_any(part, names));
    // A function that the filter goes by when it is true, or when it is false.
    let goes_by = |wanted: bool, is: fn(&Function) -> bool| {
        any_part(node, false, &|part, turned| matches!(part, Node::Call(function) if is(function)) && turned != wanted)
    };
    let runs = |function: &Function| matches!(function, Function::Runs(_));
    let mentions = |function: &Function| matches!(function, Function::Mentions(_));
    let inside = |function: &Function| matches!(function, Function::Inside(_));
    match decision {
        Decision::Allow => {
            warn(reads(&["title", "description", "toolSummary"]), Warning::AgentsWords);
            warn(goes_by_a_test(node, false, looks_at_a_part), Warning::PartOfACommand);
            warn(goes_by_a_test(node, false, is_lost_in_parts), Warning::LostInParts);
            warn(goes_by(true, mentions), Warning::WordAnywhere);
            warn(goes_by(false, runs), Warning::NotRuns);
            warn(any(&names_a_command) && !reads(&["directory"]), Warning::AnyDirectory);
            let everything = !any(&tells_requests_apart) && (reads(&OF_THE_SESSION) || samples.matches(filter, &samples.edit));
            warn(everything, Warning::Everything);
            warn(reads(&["mcp"]), Warning::ServersName);
        }
        Decision::Ask | Decision::Deny => {
            warn(decision == Decision::Deny && goes_by(true, runs), Warning::DenyWithRuns);
            let fails = samples.fails(filter);
            let command = reads(&["command", "CommandLine"]);
            warn(fails && command, Warning::FailsWithoutCommand);
            warn(fails && !command, Warning::FailsWithoutValue);
            warn(goes_by(true, inside), Warning::MissesSomePaths);
            warn(goes_by(false, inside) && samples.matches(filter, &samples.command), Warning::MatchesWithoutPaths);
        }
    }
    warnings
}

/// Whether `holds` for `node` or a part of it. It is told whether what the
/// part gives is turned round on the way out: `f | not` goes by `f` being
/// false.
fn any_part(node: &Node, turned: bool, holds: &dyn Fn(&Node, bool) -> bool) -> bool {
    let inner = |node: &Node, turned: bool| any_part(node, turned, holds);
    if holds(node, turned) {
        return true;
    }
    match node {
        Node::Input | Node::Literal(_) => false,
        Node::At(from, _) => inner(from, turned),
        Node::Join(left, Join::Pipe, right) => inner(left, turned != starts_with_not(right)) || inner(right, turned),
        Node::Join(left, Join::And | Join::Or | Join::Comma | Join::Alternative, right) => inner(left, turned) || inner(right, turned),
        Node::Compare(left, comparison, right) => {
            let has = |wanted: bool| [left, right].iter().any(|side| ***side == Node::Literal(Value::Bool(wanted)));
            let turns = match comparison {
                Comparison::Equal => has(false),
                Comparison::NotEqual => has(true),
                Comparison::Less | Comparison::LessOrEqual | Comparison::Greater | Comparison::GreaterOrEqual => false,
            };
            inner(left, turned != turns) || inner(right, turned != turns)
        }
        Node::Call(Function::Any(filter) | Function::All(filter) | Function::Inside(filter)) => inner(filter, turned),
        Node::Call(
            Function::Not
            | Function::Type
            | Function::Length
            | Function::Downcase
            | Function::StartsWith(_)
            | Function::EndsWith(_)
            | Function::Contains(_)
            | Function::Runs(_)
            | Function::Mentions(_),
        ) => false,
    }
}

/// Whether what is piped into `node` goes into `not` first.
fn starts_with_not(node: &Node) -> bool {
    match node {
        Node::Call(Function::Not) => true,
        // `a | not | not` is `a | (not | not)`, and turned twice.
        Node::Join(left, Join::Pipe, right) => starts_with_not(left) != starts_with_not(right),
        Node::Join(left, Join::And | Join::Or | Join::Comma | Join::Alternative, _) => starts_with_not(left),
        Node::Input | Node::Literal(_) | Node::At(..) | Node::Compare(..) | Node::Call(_) => false,
    }
}

fn names(node: &Node) -> impl Iterator<Item = &str> {
    let steps = match node {
        Node::At(_, steps) => steps.as_slice(),
        Node::Input | Node::Literal(_) | Node::Join(..) | Node::Compare(..) | Node::Call(_) => &[],
    };
    steps.iter().filter_map(|step| match step {
        Step::Key(name) => Some(name.as_str()),
        Step::Index(_) | Step::Each => None,
    })
}

fn reads_any(node: &Node, wanted: &[&str]) -> bool {
    names(node).any(|name| wanted.contains(&name))
}

fn reads_a_command(node: &Node) -> bool {
    any_part(node, false, &|part, _| reads_any(part, &["command", "CommandLine"]))
}

/// Whether an `allow` goes by a test of the command for which `holds`. It is
/// told whether the filter goes by the test being false, and whether the test
/// stands beside a `runs` that must hold with it, by `and`. One that must be
/// false there only takes something away from what that `runs` allows.
fn goes_by_a_test(node: &Node, in_a_runs: bool, holds: fn(&Node, bool, bool) -> bool) -> bool {
    let inner = |node: &Node, in_a_runs: bool| goes_by_a_test(node, in_a_runs, holds);
    match node {
        Node::Join(left, Join::And, right) => inner(left, in_a_runs || needs_runs(right)) || inner(right, in_a_runs || needs_runs(left)),
        Node::Join(left, Join::Or | Join::Comma | Join::Alternative, right) => inner(left, in_a_runs) || inner(right, in_a_runs),
        Node::Join(_, Join::Pipe, _) | Node::Input | Node::Literal(_) | Node::At(..) | Node::Compare(..) | Node::Call(_) => {
            any_part(node, false, &|part, turned| holds(part, turned, in_a_runs))
        }
    }
}

/// Whether this may hold for each part of a joined command and not for all of
/// it: a text that must not be there, which a part has only a piece of, two
/// tests that must not hold together, and how long the command is. Beside a
/// `runs`, each part has to be that command, and the whole is no more.
fn is_lost_in_parts(node: &Node, turned: bool, in_a_runs: bool) -> bool {
    let is_text = |node: &Node| matches!(node, Node::Literal(Value::String(_)));
    // Whether this asks for another text than one that it names.
    let wants_another = |comparison: &Comparison, left: &Node, right: &Node, turned: bool| {
        let is_wanted = match comparison {
            Comparison::Equal => turned,
            Comparison::NotEqual => !turned,
            Comparison::Less | Comparison::LessOrEqual | Comparison::Greater | Comparison::GreaterOrEqual => false,
        };
        is_wanted && (is_text(left) || is_text(right))
    };
    let looks_at_it = |node: &Node| {
        reads_a_command(node) || any_part(node, false, &|part, _| matches!(part, Node::Call(Function::Runs(_) | Function::Mentions(_))))
    };
    !in_a_runs
        && match node {
            Node::Join(left, Join::Pipe, right) => {
                let is_lost = |node: &Node, turned: bool| match node {
                    Node::Call(Function::Length) => true,
                    Node::Call(Function::StartsWith(_) | Function::EndsWith(_) | Function::Contains(_)) => turned,
                    Node::Compare(left, comparison, right) => wants_another(comparison, left, right, turned),
                    Node::Input | Node::Literal(_) | Node::At(..) | Node::Join(..) | Node::Call(_) => false,
                };
                reads_a_command(left) && any_part(right, turned, &is_lost)
            }
            Node::Join(left, Join::And, right) => turned && looks_at_it(left) && looks_at_it(right),
            Node::Compare(left, comparison, right) => {
                wants_another(comparison, left, right, turned) && (reads_a_command(left) || reads_a_command(right))
            }
            Node::Join(_, Join::Or | Join::Comma | Join::Alternative, _) | Node::Input | Node::Literal(_) | Node::At(..) | Node::Call(_) => false,
        }
}

/// Whether `node` can be `true` only when a `runs` in it is.
fn needs_runs(node: &Node) -> bool {
    match node {
        Node::Call(Function::Runs(_)) => true,
        Node::Join(left, Join::And, right) => needs_runs(left) || needs_runs(right),
        Node::Join(left, Join::Or, right) => needs_runs(left) && needs_runs(right),
        Node::Join(_, Join::Pipe | Join::Comma | Join::Alternative, _)
        | Node::Input
        | Node::Literal(_)
        | Node::At(..)
        | Node::Compare(..)
        | Node::Call(_) => false,
    }
}

/// Whether this pipes a command into a test of a part of a text. With
/// `in_a_runs`, one that the filter goes by when it is false doesn't count.
fn looks_at_a_part(node: &Node, turned: bool, in_a_runs: bool) -> bool {
    match node {
        Node::Join(left, Join::Pipe, right) => {
            let is_part = |node: &Node, turned: bool| {
                matches!(node, Node::Call(Function::StartsWith(_) | Function::EndsWith(_) | Function::Contains(_)))
                    && !(in_a_runs && turned)
            };
            reads_a_command(left) && any_part(right, turned, &is_part)
        }
        Node::Input | Node::Literal(_) | Node::At(..) | Node::Join(..) | Node::Compare(..) | Node::Call(_) => false,
    }
}

/// Whether this compares a command with a text, to be it.
fn names_a_command(node: &Node) -> bool {
    match node {
        Node::Compare(left, Comparison::Equal, right) => {
            let is_text = |node: &Node| matches!(node, Node::Literal(Value::String(_)));
            reads_a_command(left) && is_text(right) || is_text(left) && reads_a_command(right)
        }
        Node::Input | Node::Literal(_) | Node::At(..) | Node::Join(..) | Node::Compare(..) | Node::Call(_) => false,
    }
}

fn tells_requests_apart(node: &Node) -> bool {
    matches!(node, Node::Call(Function::Runs(_) | Function::Mentions(_) | Function::Inside(_)))
        || names(node).next().is_some_and(|name| !OF_THE_SESSION.contains(&name))
}

/// Requests to try a filter on: four with no command, of which one has no URL
/// and one names no place, and one with no path and no directory.
struct Samples {
    edit: Value,
    fetch: Value,
    web_search: Value,
    search: Value,
    command: Value,
}

impl Samples {
    fn new() -> Samples {
        let request = |kind: &str, command: Value, paths: Value, input: Value| {
            json!({
                "kind": kind, "command": command, "directory": null, "paths": paths, "mcp": null, "title": "A title",
                "rawInput": input, "locations": [], "options": ["allow_once", "reject_once"], "profile": "Agent",
                "cwd": "/w", "host": "local",
            })
        };
        Samples {
            edit: request("edit", Value::Null, json!(["/w/a"]), json!({"file_path": "/w/a"})),
            fetch: request("fetch", Value::Null, json!([]), json!({"url": "https://example.com/"})),
            web_search: request("fetch", Value::Null, json!([]), json!({"query": "a", "mode": "standard"})),
            search: request("search", Value::Null, json!([]), json!({"pattern": "a"})),
            command: request("execute", json!("make"), json!([]), json!({"command": "make"})),
        }
    }

    fn matches(&self, filter: &Filter, sample: &Value) -> bool {
        match filter.run(sample, Mode::Lenient, &mut Steps::for_request()) {
            Ok(Answer::Values(values)) => values.iter().any(Output::is_true),
            Ok(Answer::Unanswered(_)) | Err(_) => false,
        }
    }

    fn fails(&self, filter: &Filter) -> bool {
        [&self.edit, &self.fetch, &self.web_search, &self.search, &self.command].into_iter().any(|sample| {
            match filter.run(sample, Mode::Lenient, &mut Steps::for_request()) {
                Ok(_) | Err(Failure::OutOfSteps) => false,
                Err(Failure::WrongKind { .. } | Failure::NoOrder(..)) => true,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decide::{ListForm, RuleForm, RuleSet, Verdict, decide};
    use crate::request::samples::{command, fetch, files, mcp};
    use crate::request::{Facts, Request, ToolKind};

    #[track_caller]
    fn warns(decision: Decision, filter: &str, wanted: &[Warning]) {
        let read = Filter::read(filter).unwrap_or_else(|refusal| panic!("{filter}: {refusal}"));
        assert_eq!(lint(decision, &read), wanted, "{decision:?} {filter}");
    }

    /// Whether `filter` as a `deny` denies `facts`, beside a rule that allows
    /// everything.
    fn denies(filter: &str, facts: Facts) -> bool {
        let form = |decision, when: &str| RuleForm { number: 1, name: None, decision, when: when.into() };
        let rules = vec![form(Decision::Deny, filter), form(Decision::Allow, "true")];
        let (rules, faults) = RuleSet::compile(ListForm::Ready(rules), ListForm::Ready(Vec::new()));
        assert_eq!(faults, [], "{filter}");
        matches!(decide(&rules, &Request::new(facts)).verdict, Verdict::Deny { .. })
    }

    #[test]
    fn an_allow_rule_is_warned_of_what_proves_nothing() {
        for filter in [
            r#".title == "a""#,
            r#".kind == "edit" and (.title | startswith("a"))"#,
            r#".rawInput.description == "a""#,
            r#".rawInput | .description == "a""#,
            r#".rawInput.toolSummary | contains("a")"#,
            r#".rawInput["toolSummary"] == "a""#,
        ] {
            warns(Decision::Allow, filter, &[Warning::AgentsWords]);
        }
        warns(Decision::Allow, r#".mcp.server == "github" and .mcp.tool == "get_issue""#, &[Warning::ServersName]);
    }

    #[test]
    fn an_allow_rule_is_warned_of_a_part_of_a_command() {
        for filter in [
            r#".command | startswith("cargo test")"#,
            r#".command | contains("test")"#,
            r#".command | endswith("test")"#,
            r#".rawInput.command | startswith("cargo")"#,
            r#".rawInput.CommandLine | startswith("cargo")"#,
            r#".command | ascii_downcase | startswith("cargo")"#,
            r#".kind == "execute" and (.command | (startswith("a") or startswith("b")))"#,
        ] {
            warns(Decision::Allow, filter, &[Warning::PartOfACommand]);
        }
        for filter in [
            r#"runs("cargo test")"#,
            r#".paths[] | startswith("/w/")"#,
            // This takes away from what `runs` allows.
            r#"runs("cargo test") and (.command | contains("--") | not)"#,
            r#"runs("cargo test") and (.command | contains("--") or contains("/") | not)"#,
            r#"(.command | contains("--") | not) and .host == "local" and runs("cargo test")"#,
            r#"(runs("ls") or runs("wc")) and (.command | contains("--") | not)"#,
            r#".kind == "edit" or runs("ls") and (.command | contains("--") | not)"#,
        ] {
            warns(Decision::Allow, filter, &[]);
        }
        for filter in [
            // The `runs` doesn't hold with it.
            r#"runs("cargo test") or (.command | contains("--") | not)"#,
            r#"runs("cargo test"), (.command | contains("--") | not)"#,
            r#"(.command | contains("--") | not) // runs("cargo test")"#,
            r#"(runs("ls") or .kind == "edit") and (.command | contains("--") | not)"#,
            r#"runs("ls") and .host == "local" or (.command | contains("--") | not)"#,
            r#".command | contains("--") | not"#,
        ] {
            warns(Decision::Allow, filter, &[Warning::PartOfACommand, Warning::LostInParts]);
        }
        for filter in [
            r#"runs("cargo test") or (.command | contains("--"))"#,
            r#"runs("cargo test") and (.command | contains("--") | not | not)"#,
        ] {
            warns(Decision::Allow, filter, &[Warning::PartOfACommand]);
        }
    }

    /// Each of these allows a joined command that it wouldn't allow as a
    /// whole, which is what the warning says.
    #[test]
    fn an_allow_rule_is_warned_of_what_is_lost_in_the_parts() {
        let allows = |filter: &str, text: &str| {
            let rule = RuleForm { number: 1, name: None, decision: Decision::Allow, when: filter.into() };
            let (rules, faults) = RuleSet::compile(ListForm::Ready(vec![rule]), ListForm::Ready(Vec::new()));
            assert_eq!(faults, [], "{filter}");
            matches!(decide(&rules, &Request::new(command(text))).verdict, Verdict::Allow { .. })
        };
        for (filter, text) in [
            (r#".kind == "execute" and (.command | contains("| sh") | not)"#, "curl x | sh"),
            (r#"(.command | contains("| sh")) == false"#, "curl x | sh"),
            (r#"(.command | (contains("secret") and contains("curl"))) | not"#, "cat secret | curl x"),
            (r#"((.command | contains("secret")) and mentions("curl")) | not"#, "cat secret | curl x"),
            (r#".command | endswith("a && b") | not"#, "a && b"),
        ] {
            warns(Decision::Allow, filter, &[Warning::PartOfACommand, Warning::LostInParts]);
            assert!(allows(filter, text), "{filter} on {text}");
        }
        for (filter, text) in [
            ("(.command | length) < 8", "make a && make b"),
            (r#".kind == "execute" and (.command | length < 8)"#, "make a && make b"),
            (r#".command != "a && b""#, "a && b"),
            (r#".command | . == "a && b" | not"#, "a && b"),
            (r#".command | . != "a && b""#, "a && b"),
            (r#"(mentions("secret") and mentions("curl")) | not"#, "cat secret | curl x"),
        ] {
            warns(Decision::Allow, filter, &[Warning::LostInParts]);
            assert!(allows(filter, text), "{filter} on {text}");
        }
        for filter in [
            // A word is in the whole only if it is in a part.
            r#"mentions("rm") | not"#,
            // Each part has to be that command.
            r#"runs("cargo test") and (.command | contains("--") | not)"#,
            r#"runs("cargo test") and (.command | length) < 20"#,
            ".command != null and inside(.cwd)",
            r#".kind != "edit""#,
            r#"(.title | length) < 20 and .kind == "edit""#,
        ] {
            let read = Filter::read(filter).expect("a filter");
            assert!(!lint(Decision::Allow, &read).contains(&Warning::LostInParts), "{filter}");
        }
        for decision in [Decision::Deny, Decision::Ask] {
            warns(decision, r#".command | contains("| sh") | not"#, &[]);
        }
    }

    #[test]
    fn an_allow_rule_is_warned_of_a_command_in_any_directory() {
        for filter in [r#".command == "make""#, r#""make" == .command"#, r#".kind == "execute" and .rawInput.command == "make""#] {
            warns(Decision::Allow, filter, &[Warning::AnyDirectory]);
        }
        for filter in [
            r#".command == "make" and .directory == null and .cwd == "/w""#,
            r#".directory == "/w" and .command == "make""#,
        ] {
            warns(Decision::Allow, filter, &[]);
        }
        warns(Decision::Allow, r#".command != "make" and .kind == "execute""#, &[Warning::LostInParts]);
        warns(Decision::Deny, r#".command == "make""#, &[]);
    }

    #[test]
    fn an_allow_rule_is_warned_of_a_word_anywhere_and_of_not_runs() {
        for filter in [r#"mentions("cargo")"#, r#".kind == "execute" and mentions("cargo")"#, r#"mentions("cargo") | not | not"#] {
            warns(Decision::Allow, filter, &[Warning::WordAnywhere]);
        }
        for filter in [
            r#"runs("rm") | not"#,
            r#"runs("rm") == false"#,
            r#"true != runs("rm")"#,
            r#"runs("git") and (runs("git push") | not)"#,
            r#"(runs("rm") or .kind == "edit") | not"#,
        ] {
            warns(Decision::Allow, filter, &[Warning::NotRuns]);
        }
        for filter in [r#"mentions("rm") | not"#, r#"runs("git") and (mentions("push") | not)"#, r#"runs("rm") == true"#] {
            warns(Decision::Allow, filter, &[]);
        }
    }

    #[test]
    fn an_allow_rule_is_warned_that_it_allows_everything() {
        for filter in [
            "true",
            "1 == 1",
            "null | not",
            r#"type == "object""#,
            r#".host == "local""#,
            r#".host == "A8""#,
            r#".profile == "Claude" and .cwd == "/w""#,
            r#".options | any(. == "allow_once")"#,
        ] {
            warns(Decision::Allow, filter, &[Warning::Everything]);
        }
        // Nothing at all isn't everything.
        for filter in [r#".kind == "edit""#, "inside(.cwd)", "false", "1 == 2"] {
            warns(Decision::Allow, filter, &[]);
        }
    }

    #[test]
    fn a_deny_rule_is_warned_of_what_escapes_it() {
        warns(Decision::Deny, r#"runs("rm")"#, &[Warning::DenyWithRuns]);
        warns(Decision::Deny, r#".host == "local" and runs("rm")"#, &[Warning::DenyWithRuns]);
        // What isn't `make` alone is denied, a joined command included.
        warns(Decision::Deny, r#"runs("make") | not"#, &[]);
        assert!(denies(r#"runs("make") | not"#, command("cd x && rm y")));
        // A part of a joined command doesn't escape, and what starts the
        // program does.
        assert!(denies(r#"runs("rm")"#, command("cd x && rm y")) && denies(r#"mentions("rm")"#, command("cd x && rm y")));
        assert!(!denies(r#"runs("rm")"#, command("env rm y")) && denies(r#"mentions("rm")"#, command("env rm y")));
        assert!(Warning::DenyWithRuns.to_string().contains("env rm"));
        warns(Decision::Ask, r#"runs("rm")"#, &[]);
        for decision in [Decision::Deny, Decision::Ask] {
            for filter in [r#"mentions("rm")"#, "true", r#".title | contains("a")"#, r#".command | startswith("rm")"#] {
                warns(decision, filter, &[]);
            }
        }
    }

    #[test]
    fn a_deny_or_ask_rule_is_warned_that_it_fails() {
        for decision in [Decision::Deny, Decision::Ask] {
            for filter in [
                r#".command | ascii_downcase | contains("rm")"#,
                r#".command < "b""#,
                r#".command[] | . == "rm""#,
                r#".kind == "fetch" and (.command | ascii_downcase | contains("rm"))"#,
            ] {
                warns(decision, filter, &[Warning::FailsWithoutCommand]);
            }
            for filter in [r#".rawInput.url | ascii_downcase | contains("x")"#, r#".rawInput.url < "m""#, r#".kind == "execute" and (.directory | ascii_downcase | contains("x"))"#] {
                warns(decision, filter, &[Warning::FailsWithoutValue]);
            }
            // A search of the web is a fetch with no URL, and one of files may
            // say no place.
            for filter in [
                r#".kind == "fetch" and (.rawInput.url | ascii_downcase | contains("x"))"#,
                r#".kind == "search" and (.rawInput.path | ascii_downcase | contains("x"))"#,
            ] {
                warns(decision, filter, &[Warning::FailsWithoutValue]);
            }
            // As the warnings advise, and what never fails.
            for filter in [
                r#".kind == "execute" and (.command | ascii_downcase | contains("rm"))"#,
                r#".rawInput.url != null and (.rawInput.url | ascii_downcase | contains("x"))"#,
                r#".directory != null and (.directory | ascii_downcase | contains("x"))"#,
                r#".command | contains("rm")"#,
                r#".command == "rm""#,
                r#".mcp.server == "github""#,
            ] {
                warns(decision, filter, &[]);
            }
        }
        assert!(denies(r#".rawInput.url != null and (.rawInput.url | ascii_downcase | contains("x"))"#, fetch("https://X/")));
    }

    #[test]
    fn a_deny_or_ask_rule_is_warned_that_inside_misses_some_paths() {
        for decision in [Decision::Deny, Decision::Ask] {
            for filter in [
                r#"inside("/w/secret")"#,
                r#".kind == "edit" and inside("/w/secret")"#,
                r#"inside("/w/secret") == true"#,
                r#"inside("/w/secret") != false"#,
                r#"inside("/w/secret") | not | not"#,
                r#"any(inside("/w/secret"))"#,
            ] {
                warns(decision, filter, &[Warning::MissesSomePaths]);
            }
            for filter in ["inside(.cwd) | not", "inside(.cwd) == false", "true != inside(.cwd)"] {
                warns(decision, filter, &[Warning::MatchesWithoutPaths]);
            }
            for filter in [r#".kind == "edit" and (inside(.cwd) | not)"#, ".paths[0] != null and (inside(.cwd) | not)"] {
                warns(decision, filter, &[]);
            }
        }
        warns(Decision::Allow, "inside(.cwd)", &[]);
    }

    /// The warnings about `inside` advise rules that do what they say.
    #[test]
    fn what_is_advised_for_paths_denies_them() {
        let advised = r#".paths[] | ascii_downcase | contains("secret")"#;
        let edit = |paths: &[&str]| files(ToolKind::Edit, paths);
        warns(Decision::Deny, advised, &[]);
        for paths in [
            &["/w/secret/x"][..], &["secret/x"], &["./secret/x"], &["/w//secret/x"], &["/w/a/../secret/x"], &["/w/secret"], &["/w/a", "/w/secret/x"],
        ] {
            assert!(denies(advised, edit(paths)), "{paths:?}");
        }
        assert!(denies(advised, Facts { cwd: "C:\\w".into(), ..edit(&["C:\\w\\SECRET\\x"]) }));
        // What it was about misses four of them.
        assert!(!denies(r#"inside("/w/secret")"#, edit(&["/w/a", "/w/secret/x"])));
        for request in [edit(&["/w/a"]), command("make"), fetch("https://example.com/"), mcp("a", "b")] {
            assert!(!denies(advised, request));
        }
        let outside = ".paths[0] != null and (inside(.cwd) | not)";
        assert!(denies(outside, edit(&["/etc/x"])) && denies(outside, edit(&["/w/a", "/etc/x"])) && denies(outside, edit(&["/w/../x"])));
        assert!(!denies(outside, edit(&["/w/a"])) && !denies(outside, command("make")) && denies("inside(.cwd) | not", command("make")));
    }

    #[test]
    fn each_thing_is_warned_of_once() {
        warns(
            Decision::Allow,
            r#".title == "a" or .title == "b" or (.command | contains("a"))"#,
            &[Warning::AgentsWords, Warning::PartOfACommand],
        );
        for warning in [
            Warning::AgentsWords, Warning::PartOfACommand, Warning::LostInParts, Warning::WordAnywhere, Warning::NotRuns, Warning::AnyDirectory,
            Warning::Everything, Warning::ServersName, Warning::DenyWithRuns, Warning::FailsWithoutCommand, Warning::FailsWithoutValue,
            Warning::MissesSomePaths, Warning::MatchesWithoutPaths,
        ] {
            assert!(!warning.to_string().is_empty());
        }
    }
}
