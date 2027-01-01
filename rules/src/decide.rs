//! What the rules of a session decide about a request (OpenSpec change
//! `agents-permission-rules`, decisions 2 and 3).
//!
//! Whatever fails, is missing, or isn't understood ends with a person: an
//! `allow` is the last line of [`decide`], after every way to be asked.

use std::fmt;

use serde_json::Value;

use crate::filter::{Comparison, Filter, Join, Node, Step};
use crate::parts::{Free, Needs, Part, RunsIn};
use crate::refusal::Refusal;
use crate::request::{Act, CommandForm, Request, Unclear};
use crate::run::{Answer, Directory, Failure, Mode, Output, Seen, Steps};

/// The most rules in a list, and the most text in all their names and filters
/// (proposal decision 8, and decision 2).
pub const RULES: usize = 256;
pub const LIST_TEXT: usize = 64 * 1024;

/// The most characters of a rule's name.
pub const NAME: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

/// Which list a rule is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    /// The one for every agent profile.
    Global,
    /// The session's profile's.
    Profile,
}

/// A rule as it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleForm {
    /// Its place in the list as the user sees it, from 1.
    pub number: u32,
    pub name: Option<String>,
    pub decision: Decision,
    /// Its filter's text.
    pub when: String,
}

/// A list as it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListForm {
    /// Every rule of the list.
    Ready(Vec<RuleForm>),
    /// The rules that could be read of a list with an error. What was lost
    /// may have been a denial.
    Broken(Vec<RuleForm>),
}

/// A rule whose filter was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub list: List,
    pub number: u32,
    pub name: Option<String>,
    pub decision: Decision,
    pub filter: Filter,
}

/// What is wrong with a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub list: List,
    /// The rule it is about, or `None` for the list as a whole.
    pub number: Option<u32>,
    pub why: FaultWhy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FaultWhy {
    TooManyRules,
    TooMuchText,
    BadName,
    Filter(Refusal),
}

impl fmt::Display for FaultWhy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FaultWhy::TooManyRules => write!(f, "a list has at most {RULES} rules"),
            FaultWhy::TooMuchText => write!(f, "a list has at most 64 KiB of names and filters"),
            FaultWhy::BadName => write!(f, "a name has 1 to {NAME} characters, all of which a line can show"),
            FaultWhy::Filter(refusal) => refusal.fmt(f),
        }
    }
}

/// The rules of a session, which only [`RuleSet::compile`] makes, so that one
/// that couldn't be read is never taken for no rule.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuleSet {
    /// The global list's and then the profile's, in their order. A broken list
    /// has no `allow` here.
    rules: Vec<Rule>,
    broken: Vec<List>,
}

impl RuleSet {
    /// Reads both lists. One with a fault is broken: its `deny` and `ask`
    /// rules that can be read still count, and no rule of either list allows
    /// anything (decision 3).
    pub fn compile(global: ListForm, profile: ListForm) -> (RuleSet, Vec<Fault>) {
        let (mut set, mut faults) = (RuleSet::default(), Vec::new());
        for (list, form) in [(List::Global, global), (List::Profile, profile)] {
            let (forms, mut broken) = match form {
                ListForm::Ready(forms) => (forms, false),
                ListForm::Broken(forms) => (forms, true),
            };
            let (mut rules, before) = (Vec::new(), faults.len());
            let mut fault = |number, why| faults.push(Fault { list, number, why });
            let mut text = 0;
            for (index, form) in forms.into_iter().enumerate() {
                text += form.when.len() + form.name.as_ref().map_or(0, String::len);
                if index >= RULES {
                    fault(None, FaultWhy::TooManyRules);
                    break;
                }
                if text > LIST_TEXT {
                    fault(None, FaultWhy::TooMuchText);
                    break;
                }
                let number = form.number;
                match read(list, form) {
                    Ok(rule) => rules.push(rule),
                    Err(why) => fault(Some(number), why),
                }
            }
            broken |= faults.len() > before;
            if broken {
                rules.retain(|rule| rule.decision != Decision::Allow);
                set.broken.push(list);
            }
            set.rules.append(&mut rules);
        }
        (set, faults)
    }

    /// The rules that count, which leaves out every `allow` of a broken list.
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// The lists with an error. While there is one, nothing is allowed.
    pub fn broken(&self) -> &[List] {
        &self.broken
    }

    fn of(&self, decision: Decision) -> impl Iterator<Item = &Rule> {
        self.rules.iter().filter(move |rule| rule.decision == decision)
    }
}

/// Whether a rule may have this name: a line shows it as it is, with nothing in
/// it that breaks the line, isn't drawn, or turns the text beside it round.
pub fn is_name(name: &str) -> bool {
    let hides = |c: char| {
        c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    (1..=NAME).contains(&name.chars().count()) && !name.contains(hides)
}

fn read(list: List, form: RuleForm) -> Result<Rule, FaultWhy> {
    let RuleForm { number, name, decision, when } = form;
    if !name.as_deref().is_none_or(is_name) {
        return Err(FaultWhy::BadName);
    }
    let filter = Filter::read(&when).map_err(FaultWhy::Filter)?;
    Ok(Rule { list, number, name, decision, filter })
}

/// What becomes of a request.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict<'a> {
    /// The rule allows it, by the option with this id. `also` is for a command
    /// of several parts: the other rules that allow one of them, each once, in
    /// the order of the parts.
    Allow { rule: &'a Rule, also: Vec<&'a Rule>, option: &'a str },
    /// The rule denies it, by the option with this id.
    Deny { rule: &'a Rule, option: &'a str },
    /// A person is asked.
    Person(WhyAsked<'a>),
}

/// Why a person is asked.
#[derive(Clone, Debug, PartialEq)]
pub enum WhyAsked<'a> {
    /// This `deny` rule matches, but the request doesn't offer exactly one way
    /// to reject it once.
    NoRejectOnce(&'a Rule),
    /// A `deny` or an `ask` rule failed, so it isn't known what it would say.
    RuleFailed,
    /// A list has an error.
    ListBroken,
    /// This `ask` rule matches.
    Rule(&'a Rule),
    /// This `deny` or `ask` rule can't tell whether the request is one that it
    /// is about, by `runs` or `inside`.
    RuleInDoubt(&'a Rule),
    /// No rule may allow the request.
    Unclear(&'a Unclear),
    /// No rule matches.
    NoRule,
}

/// A verdict, and what went wrong on the way to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Decided<'a> {
    pub verdict: Verdict<'a>,
    /// The rules that are broken for this request, to be named once in the
    /// log. When the steps run out, it is the rule that they ran out in, and
    /// not each one after it. An `allow` rule that just isn't about this
    /// request ([`crate::Unanswered`]) is never here.
    pub failed: Vec<(&'a Rule, Failure)>,
}

/// Decides `request` by `rules`: decision 3's table, from the first line on.
pub fn decide<'a>(rules: &'a RuleSet, request: &'a Request) -> Decided<'a> {
    let mut matching = Matching::new(request, Steps::for_request());
    let verdict = matching.verdict(rules);
    Decided { verdict, failed: matching.failed }
}

struct Matching<'a> {
    request: &'a Request,
    steps: Steps,
    failed: Vec<(&'a Rule, Failure)>,
    /// The first `deny` or `ask` rule that can't tell.
    in_doubt: Option<&'a Rule>,
}

impl<'a> Matching<'a> {
    fn new(request: &'a Request, steps: Steps) -> Matching<'a> {
        Matching { request, steps, failed: Vec::new(), in_doubt: None }
    }

    fn verdict(&mut self, rules: &'a RuleSet) -> Verdict<'a> {
        let request = self.request;
        // `deny` first, so that no other rule can take its steps.
        if let Some(rule) = rules.of(Decision::Deny).find(|rule| self.matches(rule)) {
            return match request.reject_once() {
                Some(option) => Verdict::Deny { rule, option },
                None => Verdict::Person(WhyAsked::NoRejectOnce(rule)),
            };
        }
        let asks = rules.of(Decision::Ask).find(|rule| self.matches(rule));
        if !self.failed.is_empty() {
            return Verdict::Person(WhyAsked::RuleFailed);
        }
        if !rules.broken.is_empty() {
            return Verdict::Person(WhyAsked::ListBroken);
        }
        if let Some(rule) = asks {
            return Verdict::Person(WhyAsked::Rule(rule));
        }
        if let Some(rule) = self.in_doubt {
            return Verdict::Person(WhyAsked::RuleInDoubt(rule));
        }
        let (act, option) = match (request.act(), request.allow_once()) {
            (Ok(act), Some(option)) => (act, option),
            (Ok(_), None) => return Verdict::Person(WhyAsked::Unclear(&Unclear::NoAllowOnce)),
            (Err(unclear), _) => return Verdict::Person(WhyAsked::Unclear(unclear)),
        };
        let mut by = self.allowed_by(rules, act).into_iter();
        match by.next() {
            Some(rule) => Verdict::Allow { rule, also: by.collect(), option },
            None => Verdict::Person(WhyAsked::NoRule),
        }
    }

    /// The `allow` rules that allow `act` together, each once, or none: one
    /// that matches all of it, or for a joined command one for each part that
    /// needs one (the change `agents-rules-joined-commands`, decision 6).
    fn allowed_by(&mut self, rules: &'a RuleSet, act: &'a Act) -> Vec<&'a Rule> {
        let request = self.request;
        let json = request.json_for_allow();
        let seen = request.seen_by_allow(&json);
        let Act::Command { text, form } = act else {
            return rules.of(Decision::Allow).find(|rule| self.allows(rule, seen)).into_iter().collect();
        };
        // What the agent sent, when that was Codex's wrapper round the text.
        let sent = request.sent_for_allow();
        let sent = sent.as_ref().and_then(|json| Some((json.get("command")?.as_str()?, request.sent_seen_by_allow(json))));
        let whole = rules.of(Decision::Allow).find(|rule| {
            (*form == CommandForm::Simple || names_whole(&rule.filter.0, text)) && self.allows(rule, seen)
                || sent.is_some_and(|(text, seen)| names_whole(&rule.filter.0, text) && self.allows(rule, seen))
        });
        if let Some(rule) = whole {
            return vec![rule];
        }
        let CommandForm::Joined(joined) = form else {
            return Vec::new();
        };
        let mut by: Vec<&'a Rule> = Vec::new();
        for part in joined.each() {
            let longer = match &part.needs {
                Needs::Rule => None,
                Needs::RuleWithOpenArguments(longer) => Some(longer),
                Needs::Nothing(Free::Cd | Free::CutsOutput) => continue,
            };
            let Some(rule) = rules.of(Decision::Allow).find(|rule| self.allows_part(rule, part, longer, seen)) else {
                return Vec::new();
            };
            if !by.iter().any(|known| std::ptr::eq(*known, rule)) {
                by.push(rule);
            }
        }
        by
    }

    /// Whether `rule` allows `part` of the command in `seen` wherever it may
    /// run, and with `longer` for its text too.
    fn allows_part(&mut self, rule: &'a Rule, part: &Part, longer: Option<&Value>, seen: Seen<'_>) -> bool {
        let places = match &part.runs_in {
            RunsIn::AsSent => [Some(Directory::AsSent), None],
            RunsIn::There(directory) => [Some(Directory::There(directory)), None],
            RunsIn::Either(directory) => [Some(Directory::AsSent), Some(Directory::There(directory))],
            RunsIn::Unknown => [Some(Directory::Unknown), None],
        };
        places.into_iter().flatten().all(|directory| {
            let mut texts = std::iter::once(&part.text).chain(longer);
            texts.all(|text| self.allows(rule, seen.of_a_part(text, directory)))
        })
    }

    /// Whether the `allow` rule `rule` matches what it sees: it needs a value,
    /// and all of them to be `true` (decision 2).
    fn allows(&mut self, rule: &'a Rule, seen: Seen<'_>) -> bool {
        match rule.filter.run_on(seen, Mode::Strict, &mut self.steps) {
            Ok(Answer::Values(values)) => !values.is_empty() && values.iter().all(Output::is_true),
            Ok(Answer::Unanswered(_)) => false,
            Err(failure) => self.fails(rule, failure),
        }
    }

    /// Whether the `deny` or `ask` rule `rule` matches, for which one value
    /// that is `true` is enough.
    ///
    /// It is tried on each thing that the agent said of the request, and on
    /// each part of a command. One that can't tell is kept as `in_doubt`.
    fn matches(&mut self, rule: &'a Rule) -> bool {
        for seen in self.request.each_seen() {
            match rule.filter.run_on(seen, Mode::Lenient, &mut self.steps) {
                Ok(Answer::Values(values)) if values.iter().any(Output::is_true) => return true,
                Ok(Answer::Values(_)) => {}
                Ok(Answer::Unanswered(_)) => {
                    self.in_doubt.get_or_insert(rule);
                }
                Err(failure) => return self.fails(rule, failure),
            }
        }
        false
    }

    /// Keeps why `rule` failed, once, which is no match.
    fn fails(&mut self, rule: &'a Rule, failure: Failure) -> bool {
        let is_known = |(known, other): &(&Rule, Failure)| match failure {
            Failure::OutOfSteps => *other == Failure::OutOfSteps,
            Failure::WrongKind { .. } | Failure::NoOrder(..) => std::ptr::eq(*known, rule),
        };
        if !self.failed.iter().any(is_known) {
            self.failed.push((rule, failure));
        }
        false
    }
}

/// Whether `.command == "…"`, with all of `command`, is a part of the filter
/// that must hold for it to be `true`: the filter itself, or a side of an
/// `and`.
fn names_whole(filter: &Node, command: &str) -> bool {
    let is_command = |node: &Node| match node {
        Node::At(from, steps) => **from == Node::Input && *steps == [Step::Key("command".into())],
        Node::Input | Node::Literal(_) | Node::Join(..) | Node::Compare(..) | Node::Call(_) => false,
    };
    let is_text = |node: &Node| *node == Node::Literal(Value::String(command.into()));
    match filter {
        Node::Join(left, Join::And, right) => names_whole(left, command) || names_whole(right, command),
        Node::Compare(left, Comparison::Equal, right) => {
            is_command(left) && is_text(right) || is_text(left) && is_command(right)
        }
        Node::Input
        | Node::Literal(_)
        | Node::At(..)
        | Node::Join(_, Join::Pipe | Join::Comma | Join::Alternative | Join::Or, _)
        | Node::Compare(..)
        | Node::Call(_) => false,
    }
}

#[cfg(test)]
mod joined_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::samples::{command, facts, fetch, files, mcp, offered};
    use crate::request::{Facts, OptionKind, Reading, ToolKind};
    use crate::run::Kind;

    use Decision::{Allow, Ask, Deny};

    pub(super) fn forms(rules: &[(Decision, &str)]) -> Vec<RuleForm> {
        let form = |(index, (decision, when)): (usize, &(Decision, &str))| RuleForm {
            number: index as u32 + 1,
            name: None,
            decision: *decision,
            when: (*when).to_string(),
        };
        rules.iter().enumerate().map(form).collect()
    }

    pub(super) fn set(global: &[(Decision, &str)], profile: &[(Decision, &str)]) -> RuleSet {
        let (set, faults) = RuleSet::compile(ListForm::Ready(forms(global)), ListForm::Ready(forms(profile)));
        assert_eq!(faults, []);
        set
    }

    /// The verdict in short: `allow global 1`, `ask profile 2`, or why.
    pub(super) fn verdict(rules: &RuleSet, facts: Facts) -> String {
        let rule = |rule: &Rule| format!("{} {}", if rule.list == List::Global { "global" } else { "profile" }, rule.number);
        match decide(rules, &Request::new(facts)).verdict {
            Verdict::Allow { rule: by, also, option } => {
                assert_eq!(option, "yes");
                let each: Vec<String> = [by].into_iter().chain(also).map(rule).collect();
                format!("allow {}", each.join(", "))
            }
            Verdict::Deny { rule: by, option } => {
                assert_eq!(option, "no");
                format!("deny {}", rule(by))
            }
            Verdict::Person(WhyAsked::Rule(by)) => format!("ask {}", rule(by)),
            Verdict::Person(WhyAsked::NoRejectOnce(by)) => format!("no reject {}", rule(by)),
            Verdict::Person(WhyAsked::RuleInDoubt(by)) => format!("doubt {}", rule(by)),
            Verdict::Person(WhyAsked::RuleFailed) => "failed".into(),
            Verdict::Person(WhyAsked::ListBroken) => "broken".into(),
            Verdict::Person(WhyAsked::Unclear(_)) => "unclear".into(),
            Verdict::Person(WhyAsked::NoRule) => "no rule".into(),
        }
    }

    const FAILS: &str = ".kind.a";

    /// Decision 3's table, a line at a time: each set also has what every
    /// later line needs.
    #[test]
    fn the_first_line_that_holds_decides() {
        let unclear = || Facts { reading: Reading::LeftOut, ..command("ls") };
        let global = [(Allow, "true"), (Ask, "true"), (Deny, FAILS), (Deny, "true")];
        assert_eq!(verdict(&set(&global, &[]), unclear()), "deny global 4");
        assert_eq!(verdict(&set(&global[..3], &[]), unclear()), "failed");
        assert_eq!(verdict(&set(&[(Allow, "true"), (Ask, FAILS), (Ask, "true")], &[]), unclear()), "failed");
        let (broken, _) = RuleSet::compile(ListForm::Ready(forms(&global[..2])), ListForm::Broken(Vec::new()));
        assert_eq!(verdict(&broken, unclear()), "broken");
        assert_eq!(verdict(&set(&global[..2], &[]), unclear()), "ask global 2");
        assert_eq!(verdict(&set(&global[..1], &[]), unclear()), "unclear");
        assert_eq!(verdict(&set(&global[..1], &[]), command("ls")), "allow global 1");
        assert_eq!(verdict(&set(&[(Allow, "false")], &[]), command("ls")), "no rule");
        assert_eq!(verdict(&set(&[], &[]), command("ls")), "no rule");
    }

    #[test]
    fn deny_goes_over_ask_and_ask_over_allow_in_either_list() {
        for (global, profile, wanted) in [
            (&[(Allow, "true")][..], &[(Deny, "true")][..], "deny profile 1"),
            (&[(Deny, "true")], &[(Allow, "true")], "deny global 1"),
            (&[(Allow, "true")], &[(Ask, "true")], "ask profile 1"),
            (&[(Ask, "true")], &[(Allow, "true")], "ask global 1"),
            (&[(Ask, "true")], &[(Deny, "true")], "deny profile 1"),
            (&[(Allow, "false")], &[(Ask, "false"), (Allow, "true")], "allow profile 2"),
        ] {
            assert_eq!(verdict(&set(global, profile), command("ls")), wanted);
        }
    }

    #[test]
    fn an_allow_needs_every_value_true_and_the_others_one() {
        let two = || files(ToolKind::Edit, &["/w/a", "/x/hosts"]);
        for (filter, allow, other) in [
            (r#".paths[] | startswith("/w/")"#, false, true),
            (r#".paths[] | startswith("/")"#, true, true),
            (r#".paths[] | startswith("/y/")"#, false, false),
            // What jq would take for true.
            ("1", false, false),
            (r#""true""#, false, false),
        ] {
            assert_eq!(verdict(&set(&[(Allow, filter)], &[]), two()) == "allow global 1", allow, "allow {filter}");
            assert_eq!(verdict(&set(&[(Ask, filter)], &[]), two()) == "ask global 1", other, "ask {filter}");
            assert_eq!(verdict(&set(&[(Deny, filter)], &[]), two()) == "deny global 1", other, "deny {filter}");
        }
        // A filter that gives nothing.
        let none = r#".rawInput.items[] | . == 1"#;
        let empty = || Facts { raw_input: Some(serde_json::json!({"items": []})), ..mcp("a", "b") };
        assert_eq!(verdict(&set(&[(Allow, none)], &[]), empty()), "no rule");
        assert_eq!(verdict(&set(&[(Deny, none), (Allow, "true")], &[]), empty()), "allow global 2");
    }

    /// `all` and `any` say nothing of a list with nothing in it, so no kind of
    /// request without paths is allowed by them, turned round or below
    /// another part.
    #[test]
    fn an_empty_list_leads_to_no_allow() {
        let without_paths = [
            command("rm -rf x"),
            mcp("github", "get_issue"),
            fetch("https://example.com/"),
            facts(ToolKind::Edit),
            facts(ToolKind::Execute),
        ];
        for filter in [
            r#".paths | all(startswith("/w/"))"#,
            r#".paths | all(startswith("/w/")) | not | not"#,
            r#".paths | any(. == "/etc/x") | not"#,
            r#".paths | any(. == "/etc/x") == false"#,
            r#".paths | all(false)"#,
            r#".host == "local" and (.paths | all(startswith("/w/")))"#,
            r#"(.paths | all(startswith("/w/"))) or true"#,
            r#".host == "A8" or (.paths | all(startswith("/w/")))"#,
            // A list that isn't there.
            r#".rawInput.none | all(true)"#,
            r#".rawInput.none | any(true) | not"#,
            r#".locations | all(.path | startswith("/w/"))"#,
            "inside(.cwd) | not",
        ] {
            for request in &without_paths {
                let made = Request::new(request.clone());
                let rules = set(&[(Allow, filter)], &[]);
                let decided = decide(&rules, &made);
                assert!(!matches!(decided.verdict, Verdict::Allow { .. }), "{filter} on {request:?}");
                assert_eq!(decided.failed, [], "{filter} on {request:?}");
            }
        }
        // With paths, they answer.
        let edit = || files(ToolKind::Edit, &["/w/a"]);
        for filter in [r#".paths | all(startswith("/w/"))"#, r#".paths | any(. == "/etc/x") | not"#] {
            assert_eq!(verdict(&set(&[(Allow, filter)], &[]), edit()), "allow global 1", "{filter}");
        }
        // A `deny` keeps jq's answer.
        assert_eq!(verdict(&set(&[(Deny, r#".paths | all(false)"#)], &[]), command("ls")), "deny global 1");
    }

    #[test]
    fn a_compound_command_is_allowed_only_by_a_rule_that_names_it_whole() {
        let text = r#"cargo test 2>&1 | grep "a\b" && ls"#;
        let quoted = Value::from(text).to_string();
        let whole = format!(".command == {quoted}");
        for filter in [
            whole.clone(),
            format!("{quoted} == .command"),
            format!("(({whole}))"),
            format!(".host == \"local\" and {whole}"),
            format!("{whole} and .kind == \"execute\" and true"),
        ] {
            assert_eq!(verdict(&set(&[(Allow, &filter)], &[]), command(text)), "allow global 1", "{filter}");
        }
        for filter in [
            "true".to_string(),
            r#".kind == "execute""#.into(),
            r#".command | startswith("cargo test")"#.into(),
            r#"mentions("cargo")"#.into(),
            r#".command != "a""#.into(),
            format!("{whole} or true"),
            format!("{whole} | ."),
            format!(".rawInput.command == {quoted}"),
            format!(".command == ({quoted}, {quoted})"),
            format!("(.command | ascii_downcase) == {quoted}"),
            r#".command == .rawInput.command"#.into(),
            r#"runs("cargo test")"#.into(),
        ] {
            assert_eq!(verdict(&set(&[(Allow, &filter)], &[]), command(text)), "no rule", "{filter}");
        }
        // It holds for no rule but an `allow`.
        assert_eq!(verdict(&set(&[(Deny, r#"mentions("ls")"#)], &[]), command(text)), "deny global 1");
        assert_eq!(verdict(&set(&[(Allow, r#".command | startswith("cargo test")"#)], &[]), command("cargo test -q")), "allow global 1");
    }

    #[test]
    fn a_broken_list_allows_nothing_in_either_and_still_denies() {
        let bad = [(Deny, r#"mentions("rm")"#), (Allow, "true"), (Ask, r#"mentions("ls")"#), (Allow, "def f: f; f")];
        let good = [(Allow, "true"), (Deny, r#"mentions("sudo")"#)];
        for swapped in [false, true] {
            let (one, other) = (ListForm::Ready(forms(&bad)), ListForm::Ready(forms(&good)));
            let (rules, faults) = if swapped { RuleSet::compile(other, one) } else { RuleSet::compile(one, other) };
            let (list, name, second) = if swapped { (List::Profile, "profile", "global") } else { (List::Global, "global", "profile") };
            assert_eq!(rules.broken(), [list]);
            assert_eq!(faults.len(), 1);
            assert_eq!((faults[0].list, faults[0].number), (list, Some(4)));
            assert_eq!(faults[0].why.to_string(), "`def` isn't something a rule can use (at 1)");
            assert_eq!(verdict(&rules, command("make")), "broken");
            assert_eq!(verdict(&rules, command("ls")), "broken");
            assert_eq!(verdict(&rules, command("rm x")), format!("deny {name} 1"));
            assert_eq!(verdict(&rules, command("sudo make")), format!("deny {second} 2"));
            assert!(rules.rules().iter().all(|rule| rule.list != list || rule.decision != Allow));
        }
        // One that the config says is broken, whatever it still has.
        let (rules, faults) = RuleSet::compile(ListForm::Broken(forms(&good)), ListForm::Ready(forms(&good)));
        assert_eq!((rules.broken(), faults), (&[List::Global][..], vec![]));
        assert_eq!(verdict(&rules, command("make")), "broken");
        assert_eq!(verdict(&rules, command("sudo make")), "deny global 2");
    }

    #[test]
    fn a_list_past_a_bound_is_broken() {
        let fault = |form: Vec<RuleForm>| {
            let (rules, faults) = RuleSet::compile(ListForm::Ready(form), ListForm::Ready(Vec::new()));
            assert_eq!(rules.broken().is_empty(), faults.is_empty());
            faults.into_iter().map(|fault| (fault.number, fault.why)).collect::<Vec<_>>()
        };
        let many = |count: usize| forms(&vec![(Allow, "true"); count]);
        assert_eq!(fault(many(RULES)), []);
        assert_eq!(fault(many(RULES + 1)), [(None, FaultWhy::TooManyRules)]);
        let long = format!("\"{}\"", "a".repeat(4094));
        assert_eq!(fault(forms(&[(Allow, long.as_str()); 16])), []);
        assert_eq!(fault(forms(&[(Allow, long.as_str()); 17])), [(None, FaultWhy::TooMuchText)]);
        let named = |name: &str| vec![RuleForm { name: Some(name.into()), ..forms(&[(Allow, "true")]).remove(0) }];
        assert_eq!(fault(named(&"é".repeat(NAME))), []);
        for name in ["", "a\nb", "\u{1b}", "a\u{202e}b", "a\u{200b}b", "a\u{2028}b", &"a".repeat(NAME + 1)] {
            assert_eq!(fault(named(name)), [(Some(1), FaultWhy::BadName)], "{name:?}");
        }
        // Every rule at fault is named.
        assert_eq!(fault(forms(&[(Allow, "["), (Allow, "true"), (Deny, "]")])).len(), 2);
    }

    #[test]
    fn a_deny_needs_one_way_to_reject_and_no_allow_takes_its_place() {
        let rules = set(&[(Deny, "true"), (Allow, "true")], &[]);
        for options in [
            vec![offered(OptionKind::AllowOnce, "yes")],
            vec![offered(OptionKind::AllowOnce, "yes"), offered(OptionKind::RejectAlways, "never")],
            vec![offered(OptionKind::AllowOnce, "yes"), offered(OptionKind::RejectOnce, "no"), offered(OptionKind::RejectOnce, "not")],
        ] {
            assert_eq!(verdict(&rules, Facts { options, ..command("ls") }), "no reject global 1");
        }
        // A `deny` doesn't need a request that is clear.
        assert_eq!(verdict(&rules, Facts { options: vec![offered(OptionKind::RejectOnce, "no")], ..facts(ToolKind::SwitchMode) }), "deny global 1");
    }

    /// What is broken is told apart from what just isn't about the request.
    #[test]
    fn only_a_rule_that_is_broken_is_named_as_failed() {
        let failed = |rules: &[(Decision, &str)], facts: Facts| {
            let rules = set(rules, &[]);
            let request = Request::new(facts);
            decide(&rules, &request).failed.into_iter().map(|(rule, failure)| (rule.number, failure)).collect::<Vec<_>>()
        };
        let broken = Failure::WrongKind { part: ".name", got: Kind::Text };
        let edit = || files(ToolKind::Edit, &["/w/a"]);
        let ordinary = [
            (Allow, r#".command == "make""#), (Allow, r#"runs("make")"#), (Allow, r#".command | startswith("a") | not"#),
            (Allow, r#"inside("/x") | not"#), (Allow, r#".rawInput.none | all(true)"#), (Deny, r#"mentions("rm")"#),
        ];
        assert_eq!(failed(&ordinary, edit()), []);
        assert_eq!(failed(&ordinary, files(ToolKind::Edit, &["/w/a", "/w/.git/x"])), []);
        assert_eq!(failed(&[(Allow, FAILS), (Allow, "true")], edit()), [(1, broken.clone())]);
        assert_eq!(failed(&[(Deny, FAILS), (Ask, FAILS), (Allow, FAILS)], edit()), [(1, broken.clone()), (2, broken.clone())]);
        assert_eq!(failed(&[(Deny, FAILS), (Deny, "true")], edit()), [(1, broken)]);
        // The rule that the steps ran out in, and none after it.
        let large = command(&"a".repeat(60_000));
        let slow = r#"mentions("b")"#;
        let rules = vec![(Deny, slow); 200];
        let out = failed(&rules, large.clone());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].1, Failure::OutOfSteps);
        assert!(out[0].0 > 1);
        // `deny` rules go first: an `allow` before them takes none of theirs.
        let mut rules = vec![(Allow, slow); 200];
        rules.push((Deny, r#".command | startswith("a")"#));
        assert_eq!(verdict(&set(&rules, &[]), large), "deny global 201");
    }

    /// Only for files are the paths all there is to a request. An `allow` rule
    /// sees none of another, and a `deny` rule sees them.
    #[test]
    fn a_rule_about_paths_allows_files_only() {
        let at = |facts: Facts| Facts { locations: files(ToolKind::Read, &["/w/a"]).locations, ..facts };
        let raw = |facts: Facts, raw: Value| Facts { raw_input: Some(raw), ..facts };
        let others = [
            at(command("rm -rf /home/u/x")),
            at(command("cat /etc/shadow")),
            at(fetch("https://example.com/")),
            at(raw(facts(ToolKind::Search), serde_json::json!({"pattern": "a", "path": "/w/a"}))),
            raw(mcp("github", "create_or_update_file"), serde_json::json!({"owner": "o", "path": "src/a.rs", "branch": "main"})),
            raw(mcp("fs", "copy"), serde_json::json!({"path": "/w/a", "paths": ["/etc/shadow"], "destination": "/etc/x"})),
        ];
        for filter in [
            "inside(.cwd)",
            r#"inside("/w/secret") | not"#,
            r#".paths | all(startswith("/w/"))"#,
            r#".paths | all(startswith("src/"))"#,
            r#".paths[] == "/w/a""#,
            r#".paths[0] | startswith("/etc/") | not"#,
            r#".locations | all(.path | startswith("/w/"))"#,
            r#".locations[0].path == "/w/a""#,
            ".paths | length < 5",
        ] {
            let rules = set(&[(Allow, filter)], &[]);
            for request in &others {
                let request = Request::new(request.clone());
                let decided = decide(&rules, &request);
                assert_eq!(decided.verdict, Verdict::Person(WhyAsked::NoRule), "{filter} on {request:?}");
                assert_eq!(decided.failed, [], "{filter} on {request:?}");
            }
        }
        for request in &others {
            assert_eq!(verdict(&set(&[(Deny, ".paths[0] != null")], &[]), request.clone()), "deny global 1");
            assert_eq!(verdict(&set(&[(Ask, ".paths[0] != null"), (Allow, "true")], &[]), request.clone()), "ask global 1");
        }
        assert_eq!(verdict(&set(&[(Allow, "inside(.cwd)")], &[]), files(ToolKind::Edit, &["/w/a"])), "allow global 1");
    }

    /// The program that the text excludes, by any other name or place.
    #[test]
    fn a_negated_runs_does_not_allow_what_it_names() {
        let at = |text: &str, directory: &str| Facts { raw_input: Some(serde_json::json!({"command": text, "cwd": directory})), ..facts(ToolKind::Execute) };
        for filter in [r#"runs("rm") | not"#, r#"runs("rm") == false"#, r#".kind == "execute" and (runs("rm") | not)"#] {
            let rules = set(&[(Allow, filter)], &[]);
            for request in [
                command("rm x"), command("/bin/rm x"), command("RM x"), command("env rm x"), command("FOO=1 rm x"), command("bash -c 'rm x'"),
                at("rm x", "/x"), at("rm x", "./x"),
            ] {
                assert_eq!(verdict(&rules, request.clone()), "no rule", "{filter} on {request:?}");
            }
            assert_eq!(verdict(&rules, command("make")), "allow global 1");
        }
        let git = set(&[(Allow, r#"runs("git") and (runs("git push") | not)"#)], &[]);
        for (text, wanted) in [("git status", "allow global 1"), ("git push", "no rule"), ("git -C . push", "no rule")] {
            assert_eq!(verdict(&git, command(text)), wanted, "{text}");
        }
    }

    /// What a `deny` or an `ask` can't tell is asked, and never allowed.
    #[test]
    fn a_deny_or_ask_in_doubt_asks() {
        let at = |text: &str, directory: &str| Facts { raw_input: Some(serde_json::json!({"command": text, "cwd": directory})), ..facts(ToolKind::Execute) };
        for (decision, matched) in [(Deny, "deny global 1"), (Ask, "ask global 1")] {
            let push = set(&[(decision, r#"runs("git push --force")"#), (Allow, "true")], &[]);
            for (request, wanted) in [
                (command("git push --force"), matched),
                (command("git push origin --force"), "doubt global 1"),
                (command("git push -f"), "doubt global 1"),
                (command("env git push --force"), "doubt global 1"),
                // One part of several, and one that can't be told apart.
                (command("ls; git push --force"), matched),
                (command("ls; git push origin --force"), "doubt global 1"),
                (command("ls & git push --force"), "doubt global 1"),
                (command("ls $(git push --force)"), "doubt global 1"),
                (at("git push --force", "/x"), "doubt global 1"),
                (command("git status"), "allow global 2"),
                (command("ls"), "allow global 2"),
                (files(ToolKind::Edit, &["/w/a"]), "allow global 2"),
            ] {
                assert_eq!(verdict(&push, request.clone()), wanted, "{decision:?} {request:?}");
            }
            let secret = set(&[(decision, r#"inside("/w/secret")"#), (Allow, "true")], &[]);
            for (paths, wanted) in [
                (&["/w/secret/a"][..], matched),
                (&["/w/secret/a", "/w/b"], "doubt global 1"),
                (&["/w/secret/.a"], "doubt global 1"),
                (&["/w/b"], "allow global 2"),
            ] {
                assert_eq!(verdict(&secret, files(ToolKind::Edit, paths)), wanted, "{decision:?} {paths:?}");
            }
            // A command names no path.
            assert_eq!(verdict(&secret, command("ls")), "allow global 2");
        }
        // A rule that is sure goes before one that isn't.
        let rules = set(&[(Deny, r#"runs("rm")"#), (Ask, r#"mentions("rm")"#), (Deny, r#"mentions("rm")"#)], &[]);
        assert_eq!(verdict(&rules, command("env rm x")), "deny global 3");
        assert_eq!(verdict(&set(&[(Deny, r#"runs("rm")"#), (Ask, r#"mentions("rm")"#)], &[]), command("env rm x")), "ask global 2");
        // What makes a `deny` match because of the doubt still does.
        assert_eq!(verdict(&set(&[(Deny, r#"runs("make") | not"#), (Allow, "true")], &[]), command("make; ls")), "deny global 1");
    }

    /// What the agent said first and what it asks for now are both looked at,
    /// and an `allow` never sees one of two that differ.
    #[test]
    fn a_deny_sees_both_the_request_and_its_call() {
        let mcp = |now: Value, before: Value| Facts { raw_input: Some(now), earlier_input: Some(before), ..mcp("g", "t") };
        for (now, before) in [
            (serde_json::json!({"a": 1}), serde_json::json!({"a": 1, "force": true})),
            (serde_json::json!({"a": 1, "force": false}), serde_json::json!({"a": 1, "force": true})),
            (serde_json::json!({"a": 1, "force": true}), serde_json::json!({"a": 1, "force": false})),
            (serde_json::json!({"a": 1, "force": true}), serde_json::json!({"a": 1})),
        ] {
            let rules = set(&[(Deny, ".rawInput.force == true"), (Allow, "true")], &[]);
            assert_eq!(verdict(&rules, mcp(now.clone(), before.clone())), "deny global 1", "{now} {before}");
            let asks = set(&[(Ask, ".rawInput.force == true"), (Allow, "true")], &[]);
            assert_eq!(verdict(&asks, mcp(now, before)), "ask global 1");
        }
        // A hook of the user's put a program before the command.
        let hooked = Facts { earlier_input: Some(serde_json::json!({"command": "rm x"})), ..command("rtk rm x") };
        assert_eq!(verdict(&set(&[(Deny, r#"runs("rm")"#), (Allow, "true")], &[]), hooked), "deny global 1");
        let terminal = |text: &str| Some(crate::request::TerminalCommand { text: text.into(), directory: None });
        let other = Facts { terminal: terminal("rm x"), ..command("ls") };
        assert_eq!(verdict(&set(&[(Deny, r#"mentions("rm")"#), (Allow, "true")], &[]), other.clone()), "deny global 1");
        assert_eq!(verdict(&set(&[(Allow, "true")], &[]), other), "unclear");
        let kinds = Facts { earlier_kind: Some(ToolKind::Delete), ..files(ToolKind::Read, &["/w/a"]) };
        assert_eq!(verdict(&set(&[(Deny, r#".kind == "delete""#), (Allow, "true")], &[]), kinds.clone()), "deny global 1");
        assert_eq!(verdict(&set(&[(Allow, r#".kind == "read""#)], &[]), kinds), "unclear");
        // A rule that fails on both is named once.
        let rules = set(&[(Deny, FAILS)], &[]);
        let request = Request::new(mcp(serde_json::json!({"a": 1}), serde_json::json!({"a": 2})));
        assert_eq!(decide(&rules, &request).failed.len(), 1);
    }

    #[test]
    fn options_that_share_an_id_are_never_chosen() {
        let options = vec![offered(OptionKind::AllowOnce, "x"), offered(OptionKind::AllowAlways, "x"), offered(OptionKind::RejectOnce, "x")];
        let shared = || Facts { options: options.clone(), ..command("ls") };
        assert_eq!(verdict(&set(&[(Allow, "true")], &[]), shared()), "unclear");
        assert_eq!(verdict(&set(&[(Deny, "true")], &[]), shared()), "no reject global 1");
    }

    /// A rule that takes the last step exactly leaves none for the next, which
    /// then fails and is named.
    #[test]
    fn a_rule_with_no_step_left_has_failed() {
        let rules = set(&[(Deny, "false"), (Deny, "false"), (Allow, "true")], &[]);
        let request = Request::new(command("ls"));
        let mut matching = Matching::new(&request, Steps::of(1));
        assert_eq!(matching.verdict(&rules), Verdict::Person(WhyAsked::RuleFailed));
        assert_eq!(matching.failed.iter().map(|(rule, failure)| (rule.number, failure.clone())).collect::<Vec<_>>(), [(2, Failure::OutOfSteps)]);
    }

    /// Random sets over random requests: with a `deny` or an `ask` that
    /// failed, a broken list, or a request that isn't clear, nothing is ever
    /// allowed, and what is allowed was allowed by a rule that matches.
    #[test]
    fn nothing_uncertain_is_ever_allowed() {
        const FILTERS: [&str; 24] = [
            r#".title == "A title""#, ".rawInput.none == null", ".directory == null", r#"runs("cd")"#,
            "true", "false", FAILS, r#"mentions("rm")"#, r#"runs("cargo")"#, r#"runs("cargo") | not"#, "inside(.cwd)",
            r#"inside("/w/secret") | not"#, r#".kind == "edit""#, r#".kind == "execute""#, r#".paths | all(startswith("/w/"))"#,
            r#".paths | any(. == "/etc/x") | not"#, r#".command | startswith("rm") | not"#, ".command | ascii_downcase",
            r#".command == "ls | wc""#, r#".mcp.server == "github""#, ".paths[] | . < 1", "def f: f; f", "(", "null",
        ];
        let requests = [
            command("cargo test"), command("rm x"), command("ls | wc"), command("cargo test && rm x"), command("cd /etc && cargo test"),
            command("cargo test; ls\nrm x"), command("cargo test > a && ls"),
            files(ToolKind::Edit, &["/w/a"]), files(ToolKind::Edit, &["/w/a", "/etc/x"]), files(ToolKind::Edit, &[]),
            files(ToolKind::Read, &["/w/secret/../a"]), files(ToolKind::Edit, &["/home/u/.config/brindle/config.toml"]),
            mcp("github", "get_issue"), fetch("https://example.com/"), facts(ToolKind::SwitchMode),
            Facts { reading: Reading::KeyTwice, ..command("cargo test") }, Facts { options: Vec::new(), ..command("cargo test") },
        ];
        let requests: Vec<Request> = requests.into_iter().map(Request::new).collect();
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut below = |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 16) as usize % bound
        };
        let (mut allowed, mut denied, mut asked) = (0, 0, 0);
        for _ in 0..20_000 {
            let mut list = || {
                let rules: Vec<_> = (0..below(4)).map(|_| ([Allow, Allow, Ask, Deny][below(4)], FILTERS[below(FILTERS.len())])).collect();
                if below(12) == 0 { ListForm::Broken(forms(&rules)) } else { ListForm::Ready(forms(&rules)) }
            };
            let (global, profile) = (list(), list());
            let (rules, _) = RuleSet::compile(global.clone(), profile.clone());
            for request in &requests {
                let decided = decide(&rules, request);
                // Each rule by itself, with steps of its own.
                let alone = |rule: &Rule| {
                    let mut matching = Matching::new(request, Steps::for_request());
                    let matches = rules.rules().iter().find(|other| *other == rule).is_some_and(|rule| matching.matches(rule));
                    (matches, matching.failed.is_empty() && matching.in_doubt.is_none())
                };
                let others = || rules.rules().iter().filter(|rule| rule.decision != Allow);
                match decided.verdict {
                    Verdict::Allow { rule, also, .. } => {
                        allowed += 1;
                        let by: Vec<&Rule> = [rule].into_iter().chain(also).collect();
                        assert!(by.iter().all(|rule| rule.decision == Allow));
                        let is_one = |rule: &&Rule| by.iter().any(|by| std::ptr::eq(*by, *rule));
                        let only = RuleSet { rules: rules.rules().iter().filter(is_one).cloned().collect(), broken: Vec::new() };
                        let again = decide(&only, request);
                        assert!(matches!(again.verdict, Verdict::Allow { also, .. } if also.len() + 1 == by.len()));
                        assert_eq!(again.failed, []);
                        // A rule that names a part, or nothing, isn't enough for
                        // what can't be divided.
                        assert!(!matches!(request.act(), Ok(Act::Command { form: CommandForm::Compound, .. })) || by.len() == 1);
                        assert!(rules.broken().is_empty() && request.act().is_ok());
                        assert!(others().all(|rule| alone(rule) == (false, true)), "{global:?} {profile:?}");
                    }
                    Verdict::Deny { rule, .. } => {
                        denied += 1;
                        assert_eq!((rule.decision, alone(rule).0), (Deny, true));
                    }
                    Verdict::Person(_) => {
                        asked += 1;
                        let denies = others().any(|rule| rule.decision == Deny && alone(rule).0);
                        assert!(!denies || request.reject_once().is_none());
                    }
                }
            }
        }
        assert!(allowed > 1000 && denied > 1000 && asked > 1000, "{allowed} allowed, {denied} denied, {asked} asked");
    }
}
