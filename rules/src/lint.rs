//! What a rule may do that its writer didn't mean (OpenSpec change
//! `agents-permission-rules`, decision 6). A warning never stops a rule.

use std::fmt;

use serde_json::{Value, json};

use crate::decide::Decision;
use crate::filter::{Comparison, Filter, Function, Join, Node, Step};
use crate::run::{Failure, Mode, Steps};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    /// An `allow` reads words that the model chose.
    AgentsWords,
    /// An `allow` looks at a part of a command's text.
    PartOfACommand,
    /// An `allow` reads nothing that tells one request from another.
    Everything,
    /// An `allow` goes by an MCP server's name.
    ServersName,
    /// A `deny` uses `runs`, which a command joined to another escapes.
    DenyWithRuns,
    /// A `deny` or an `ask` fails on a request with no command.
    FailsWithoutCommand,
    /// A `deny` or an `ask` uses `inside`, which isn't true of a request with
    /// only some paths there.
    MissesSomePaths,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Warning::AgentsWords => "The agent words this, so it proves nothing",
            Warning::PartOfACommand => "This reads only a part of the command. Use `runs`, which takes one simple command",
            Warning::Everything => "Allows everything Brindle can read whole",
            Warning::ServersName => "A project's own configuration can give a server this name",
            Warning::DenyWithRuns => "Use `mentions`, or `cd x && rm …` isn't denied",
            Warning::FailsWithoutCommand => {
                "Fails on a request with no command, so each is asked. Put `.kind == \"execute\" and` before it, or use `mentions`"
            }
            Warning::MissesSomePaths => {
                "Misses a request with only some of its paths inside. Use `.paths[] | startswith(\"…\")`, or `inside(…) | not`"
            }
        })
    }
}

/// The fields of a request that are the same for every one of a session.
const OF_THE_SESSION: [&str; 4] = ["profile", "cwd", "host", "options"];

/// What to warn of in a rule, each once.
pub fn lint(decision: Decision, filter: &Filter) -> Vec<Warning> {
    let filter = &filter.0;
    let mut warnings = Vec::new();
    let mut warn = |holds: bool, warning| {
        if holds {
            warnings.push(warning);
        }
    };
    match decision {
        Decision::Allow => {
            let reads = |names: &[&str]| any_node(filter, &|node| reads_any(node, names));
            warn(reads(&["title", "description", "toolSummary"]), Warning::AgentsWords);
            warn(any_node(filter, &looks_at_a_part), Warning::PartOfACommand);
            warn(!any_node(filter, &tells_requests_apart), Warning::Everything);
            warn(reads(&["mcp"]), Warning::ServersName);
        }
        Decision::Ask | Decision::Deny => {
            let runs = any_node(filter, &|node| matches!(node, Node::Call(Function::Runs(_))));
            warn(runs && decision == Decision::Deny, Warning::DenyWithRuns);
            warn(fails_without_command(filter), Warning::FailsWithoutCommand);
            warn(has_inside(filter, false), Warning::MissesSomePaths);
        }
    }
    warnings
}

/// Whether `holds` for `node` or a part of it.
fn any_node(node: &Node, holds: &dyn Fn(&Node) -> bool) -> bool {
    let inner = |node: &Node| any_node(node, holds);
    holds(node)
        || match node {
            Node::Input | Node::Literal(_) => false,
            Node::At(from, _) => inner(from),
            Node::Join(left, _, right) | Node::Compare(left, _, right) => inner(left) || inner(right),
            Node::Call(Function::Any(filter) | Function::All(filter) | Function::Inside(filter)) => inner(filter),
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

/// Whether this pipes a command into a test of a part of a text.
fn looks_at_a_part(node: &Node) -> bool {
    match node {
        Node::Join(left, Join::Pipe, right) => {
            let is_part = |node: &Node| {
                matches!(node, Node::Call(Function::StartsWith(_) | Function::EndsWith(_) | Function::Contains(_)))
            };
            any_node(left, &|node| reads_any(node, &["command", "CommandLine"])) && any_node(right, &is_part)
        }
        Node::Input | Node::Literal(_) | Node::At(..) | Node::Join(..) | Node::Compare(..) | Node::Call(_) => false,
    }
}

fn tells_requests_apart(node: &Node) -> bool {
    matches!(node, Node::Call(Function::Runs(_) | Function::Mentions(_) | Function::Inside(_)))
        || names(node).next().is_some_and(|name| !OF_THE_SESSION.contains(&name))
}

/// Whether the filter fails on an edit or a fetch, by running it on one.
fn fails_without_command(filter: &Node) -> bool {
    let request = |kind: &str, paths: Value, input: Value| {
        json!({
            "kind": kind, "command": null, "directory": null, "paths": paths, "mcp": null, "title": "A title",
            "rawInput": input, "locations": [], "options": ["allow_once", "reject_once"], "profile": "Agent",
            "cwd": "/w", "host": "local",
        })
    };
    let requests = [
        request("edit", json!(["/w/a"]), json!({"file_path": "/w/a"})),
        request("fetch", json!([]), json!({"url": "https://example.com/"})),
    ];
    let filter = Filter(filter.clone());
    requests.iter().any(|request| match filter.run(request, Mode::Lenient, &mut Steps::for_request()) {
        Ok(_) | Err(Failure::OutOfSteps) => false,
        Err(Failure::WrongKind { .. } | Failure::NoOrder(..)) => true,
    })
}

/// Whether the filter has an `inside` whose `true` it goes by, not its
/// `false`: `inside(…) | not` is true of a request with a path elsewhere.
fn has_inside(node: &Node, turned: bool) -> bool {
    match node {
        Node::Input | Node::Literal(_) => false,
        Node::At(from, _) => has_inside(from, turned),
        Node::Join(left, Join::Pipe, right) => has_inside(left, turned != starts_with_not(right)) || has_inside(right, turned),
        Node::Join(left, Join::And | Join::Or | Join::Comma | Join::Alternative, right) => {
            has_inside(left, turned) || has_inside(right, turned)
        }
        Node::Compare(left, comparison, right) => {
            let false_side = [left, right].iter().any(|side| ***side == Node::Literal(Value::Bool(false)));
            let true_side = [left, right].iter().any(|side| ***side == Node::Literal(Value::Bool(true)));
            let turns = match comparison {
                Comparison::Equal => false_side,
                Comparison::NotEqual => true_side,
                Comparison::Less | Comparison::LessOrEqual | Comparison::Greater | Comparison::GreaterOrEqual => false,
            };
            has_inside(left, turned != turns) || has_inside(right, turned != turns)
        }
        Node::Call(Function::Inside(_)) => !turned,
        Node::Call(Function::Any(filter) | Function::All(filter)) => has_inside(filter, turned),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn warns(decision: Decision, filter: &str, wanted: &[Warning]) {
        let read = Filter::read(filter).unwrap_or_else(|refusal| panic!("{filter}: {refusal}"));
        assert_eq!(lint(decision, &read), wanted, "{decision:?} {filter}");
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
        for filter in [r#"runs("cargo test")"#, r#".command == "cargo test""#, r#".paths[] | startswith("/w/")"#] {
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
            r#".profile == "Claude" and .cwd == "/w""#,
            r#".options | any(. == "allow_once")"#,
        ] {
            warns(Decision::Allow, filter, &[Warning::Everything]);
        }
        for filter in [r#".kind == "edit""#, "inside(.cwd)", r#"mentions("a")"#] {
            warns(Decision::Allow, filter, &[]);
        }
    }

    #[test]
    fn a_deny_rule_is_warned_of_what_escapes_it() {
        warns(Decision::Deny, r#"runs("rm")"#, &[Warning::DenyWithRuns]);
        warns(Decision::Deny, r#".host == "local" and runs("rm")"#, &[Warning::DenyWithRuns]);
        warns(Decision::Ask, r#"runs("rm")"#, &[]);
        warns(Decision::Allow, r#"runs("rm")"#, &[]);
        for decision in [Decision::Deny, Decision::Ask] {
            for filter in [r#"mentions("rm")"#, "true", r#".title | contains("a")"#, r#".command | startswith("rm")"#] {
                warns(decision, filter, &[]);
            }
        }
    }

    #[test]
    fn a_deny_or_ask_rule_is_warned_that_it_fails_without_a_command() {
        for decision in [Decision::Deny, Decision::Ask] {
            for filter in [
                r#".command | ascii_downcase | contains("rm")"#,
                r#".command < "b""#,
                r#".command[] | . == "rm""#,
                r#".kind == "fetch" and (.command | ascii_downcase | contains("rm"))"#,
            ] {
                warns(decision, filter, &[Warning::FailsWithoutCommand]);
            }
            for filter in [
                r#".kind == "execute" and (.command | ascii_downcase | contains("rm"))"#,
                r#".command | contains("rm")"#,
                r#".command == "rm""#,
                r#".mcp.server == "github""#,
            ] {
                warns(decision, filter, &[]);
            }
        }
        warns(Decision::Allow, r#".command | ascii_downcase == "rm""#, &[]);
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
                r#"(inside(.cwd) | not) or inside("/w/secret")"#,
                r#"any(inside("/w/secret"))"#,
            ] {
                warns(decision, filter, &[Warning::MissesSomePaths]);
            }
            for filter in [
                "inside(.cwd) | not",
                r#".kind == "edit" and (inside(.cwd) | not)"#,
                "inside(.cwd) == false",
                "true != inside(.cwd)",
                r#"(inside(.cwd) and .kind == "edit") | not"#,
            ] {
                warns(decision, filter, &[]);
            }
        }
        warns(Decision::Allow, "inside(.cwd)", &[]);
    }

    #[test]
    fn each_thing_is_warned_of_once() {
        warns(
            Decision::Allow,
            r#".title == "a" or .title == "b" or (.command | contains("a"))"#,
            &[Warning::AgentsWords, Warning::PartOfACommand],
        );
        for warning in [
            Warning::AgentsWords, Warning::PartOfACommand, Warning::Everything, Warning::ServersName, Warning::DenyWithRuns,
            Warning::FailsWithoutCommand, Warning::MissesSomePaths,
        ] {
            assert!(!warning.to_string().is_empty());
        }
    }
}
