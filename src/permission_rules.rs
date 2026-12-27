//! The user's permission rules as the config has them (OpenSpec change
//! `agents-permission-rules`, design decisions 2 and 3): `[[agent.rules]]`,
//! for every agent profile, and an agent profile's own `rules`. The terminal
//! server decides with them; Brindle only reads and sends them.
//!
//! - **A rule that can't be used never stops the config from loading.** It
//!   leaves its list broken, with a finding, and while a list is broken the
//!   server allows nothing. Its `deny` and `ask` rules that can be read go on.
//! - **Both sides read a rule with `brindle-rules`,** so a filter that Brindle
//!   takes is one that a server of its version takes.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::fmt;

use brindle_remote_protocol::client::{RuleDecision, RuleForm, RuleListForm, RulesForm};
use brindle_rules::{self as rules, Decision, Filter, ListForm, RuleSet, Warning, lint};
use serde::Deserialize;

/// One list of the config, read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RuleList {
    /// The rules that count: all of them, or the `deny` and `ask` rules of a
    /// list with an error.
    rules: Vec<Placed>,
    faults: Vec<Fault>,
}

/// A rule and where it is in the config's text, in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Placed {
    at: usize,
    rule: RuleForm,
}

/// Why a rule, or the list as a whole, can't be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// The rule's number and name; `None` for the list.
    pub rule: Option<(u32, Option<String>)>,
    pub at: usize,
    pub why: String,
}

/// Something a rule may do that its writer didn't mean. It stops nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warned {
    /// How a line names it ([`shown`]).
    pub rule: String,
    pub line: usize,
    pub why: String,
}

impl fmt::Display for Warned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rule = self.rule.strip_prefix("rule ").unwrap_or(&self.rule);
        write!(f, "Permission rule {rule}, line {}: {}", self.line, self.why)
    }
}

impl RuleList {
    /// The list as a session gets it.
    pub fn form(&self) -> RuleListForm {
        let rules = self.rules.iter().map(|placed| placed.rule.clone()).collect();
        match self.faults.first() {
            None => RuleListForm::Ready { rules },
            Some(fault) => RuleListForm::Broken { why: fault.to_string(), rules },
        }
    }

    pub fn faults(&self) -> &[Fault] {
        &self.faults
    }

    /// Whether the config has no such list.
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty() && self.faults.is_empty()
    }

    /// What to warn of in the rules that count, of the list of `profile` or of
    /// every one, in the config `text`.
    pub fn warnings(&self, profile: Option<&str>, text: &str) -> Vec<Warned> {
        let of = |placed: &Placed| {
            let Placed { at, rule } = placed;
            let filter = Filter::read(&rule.when).ok()?;
            let shown = shown(rule.number, rule.name.as_deref(), profile);
            let warned = |warning: Warning| Warned { rule: shown.clone(), line: line_of(text, *at), why: warning.to_string() };
            Some(lint(decision(rule.decision), &filter).into_iter().map(warned).collect::<Vec<_>>())
        };
        self.rules.iter().filter_map(of).flatten().collect()
    }

    /// Reads the entries of a list, each at its place.
    fn read(entries: Vec<(usize, toml::Value)>) -> Self {
        let start = entries.first().map_or(0, |(at, _)| *at);
        let (mut placed, mut faults) = (Vec::new(), Vec::new());
        for (index, (at, value)) in entries.into_iter().enumerate() {
            let number = u32::try_from(index + 1).unwrap_or(u32::MAX);
            match entry(number, &value) {
                Ok(rule) => placed.push(Placed { at, rule }),
                Err(why) => faults.push(Fault { rule: Some((number, named(&value))), at, why }),
            }
        }
        let forms = placed.iter().map(|placed| crate_form(&placed.rule)).collect();
        let form = if faults.is_empty() { ListForm::Ready(forms) } else { ListForm::Broken(forms) };
        let (set, found) = RuleSet::compile(form, ListForm::Ready(Vec::new()));
        for fault in found {
            let rule = fault.number.and_then(|number| placed.iter().find(|placed| placed.rule.number == number));
            faults.push(Fault {
                rule: rule.map(|placed| (placed.rule.number, placed.rule.name.clone())),
                at: rule.map_or(start, |placed| placed.at),
                why: fault.why.to_string(),
            });
        }
        faults.sort_by_key(|fault| fault.at);
        // What the crate read, which leaves out every `allow` of a list with
        // an error.
        placed.retain(|placed| set.rules().iter().any(|rule| rule.number == placed.rule.number));
        Self { rules: placed, faults }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.rule {
            Some((number, _)) => write!(f, "rule {number}: {}", self.why),
            None => write!(f, "{}", self.why),
        }
    }
}

fn decision(decision: RuleDecision) -> Decision {
    match decision {
        RuleDecision::Allow => Decision::Allow,
        RuleDecision::Ask => Decision::Ask,
        RuleDecision::Deny => Decision::Deny,
    }
}

fn crate_form(rule: &RuleForm) -> rules::RuleForm {
    rules::RuleForm { number: rule.number, name: rule.name.clone(), decision: decision(rule.decision), when: rule.when.clone() }
}

/// The name of an entry that can't be used, if a line can show it.
fn named(value: &toml::Value) -> Option<String> {
    let name = value.get("name")?.as_str()?;
    let is_shown = !name.is_empty() && name.chars().count() <= rules::NAME && !name.contains(char::is_control);
    is_shown.then(|| name.to_owned())
}

/// Reads one entry's keys. Its name's length and its filter are the crate's to
/// check.
fn entry(number: u32, value: &toml::Value) -> Result<RuleForm, String> {
    let table = value.as_table().ok_or("a rule is a table with `decision` and `when`")?;
    if let Some(key) = table.keys().find(|key| !["name", "decision", "when"].contains(&key.as_str())) {
        return Err(format!("a rule has no `{}`, only `name`, `decision`, and `when`", key.escape_debug()));
    }
    let text = |key: &str| match table.get(key) {
        None => Ok(None),
        Some(value) => value.as_str().map(|text| Some(text.to_owned())).ok_or_else(|| format!("`{key}` is a text")),
    };
    let decision = match text("decision")?.as_deref() {
        Some("allow") => RuleDecision::Allow,
        Some("ask") => RuleDecision::Ask,
        Some("deny") => RuleDecision::Deny,
        Some(_) => return Err("`decision` is `allow`, `ask`, or `deny`".to_owned()),
        None => return Err("it has no `decision`".to_owned()),
    };
    let when = text("when")?.ok_or("it has no `when`")?;
    Ok(RuleForm { decision, name: text("name")?, number, when })
}

impl<'de> Deserialize<'de> for RuleList {
    /// Never an error: what isn't a list is a list with an error.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = toml::Spanned::<Entries>::deserialize(deserializer)?;
        let at = value.span().start;
        Ok(match value.into_inner() {
            Entries::List(entries) => Self::read(entries),
            Entries::Other => {
                let why = "`rules` is a list of tables, each `[[agent.rules]]` or `[[profiles.rules]]`".to_owned();
                Self { rules: Vec::new(), faults: vec![Fault { rule: None, at, why }] }
            }
        })
    }
}

/// What `rules` was set to.
enum Entries {
    List(Vec<(usize, toml::Value)>),
    Other,
}

impl<'de> Deserialize<'de> for Entries {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Entries;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a list of rules")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Entries, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = seq.next_element::<toml::Spanned<toml::Value>>()? {
                    entries.push((entry.span().start, entry.into_inner()));
                }
                Ok(Entries::List(entries))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Entries, A::Error> {
                while map.next_entry::<String, serde::de::IgnoredAny>()?.is_some() {}
                Ok(Entries::Other)
            }
            fn visit_bool<E>(self, _: bool) -> Result<Entries, E> {
                Ok(Entries::Other)
            }
            fn visit_i64<E>(self, _: i64) -> Result<Entries, E> {
                Ok(Entries::Other)
            }
            fn visit_f64<E>(self, _: f64) -> Result<Entries, E> {
                Ok(Entries::Other)
            }
            fn visit_str<E>(self, _: &str) -> Result<Entries, E> {
                Ok(Entries::Other)
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// The line of byte `at` of `text`, from 1.
pub fn line_of(text: &str, at: usize) -> usize {
    text.bytes().take(at).filter(|byte| *byte == b'\n').count() + 1
}

/// The list of the agent profile that a session's name of it means.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Named<'a> {
    One(&'a RuleList),
    /// The config has no such agent profile.
    None,
    /// Several have the name, and one of them has rules.
    Several,
    /// The session is on a remote that the config doesn't have.
    Elsewhere,
}

impl<'a> Named<'a> {
    /// `lists` are those of every agent profile that has the name.
    pub fn among(lists: impl IntoIterator<Item = &'a RuleList>) -> Self {
        let lists: Vec<&RuleList> = lists.into_iter().collect();
        match lists[..] {
            [] => Self::None,
            [list] => Self::One(list),
            [first, ..] if lists.iter().all(|list| list.is_empty()) => Self::One(first),
            [..] => Self::Several,
        }
    }
}

/// The rules for a session: the list for every agent profile, and its
/// `profile`'s. With a config that can't be read both are broken, since what
/// they said isn't known.
pub fn form(global: &RuleList, profile: Named, is_readable: bool, host: &str, own: Vec<String>) -> RulesForm {
    let broken = |why: &str| RuleListForm::Broken { why: why.to_owned(), rules: Vec::new() };
    let (global, profile) = match (is_readable, profile) {
        (false, _) => (broken(UNREADABLE), broken(UNREADABLE)),
        (true, Named::One(profile)) => (global.form(), profile.form()),
        (true, Named::None) => (global.form(), broken("the config has no such agent profile")),
        (true, Named::Several) => (global.form(), broken("several agent profiles have this one's name")),
        (true, Named::Elsewhere) => (global.form(), broken("the config has no such remote")),
    };
    RulesForm { host: host.to_owned(), global, profile, own }
}

const UNREADABLE: &str = "the config can't be read";

/// The most new rules that the notice of a change names.
const NAMED: usize = 5;

/// How a line names a rule: by its name, else by its number and its list's
/// `profile`.
pub fn shown(number: u32, name: Option<&str>, profile: Option<&str>) -> String {
    match name {
        Some(name) => format!("\"{name}\""),
        None => format!("rule {number} ({})", profile.unwrap_or("global")),
    }
}

/// The notice line's words when a reload changed the lists, each with the
/// profile it is of, or `None` for every one's. Nothing for the same rules; a
/// list with an error has its finding on the config line.
pub fn change_notice(before: &[(Option<&str>, &RuleList)], now: &[(Option<&str>, &RuleList)]) -> Option<String> {
    let rules = |lists: &[(Option<&str>, &RuleList)]| -> Vec<(Option<String>, RuleForm)> {
        lists.iter().flat_map(|(profile, list)| list.rules.iter().map(|placed| (profile.map(str::to_owned), placed.rule.clone()))).collect()
    };
    let (before, now) = (rules(before), rules(now));
    // A rule that moved is the same rule.
    let is_same = |a: &(Option<String>, RuleForm), b: &(Option<String>, RuleForm)| {
        (&a.0, a.1.decision, &a.1.name, &a.1.when) == (&b.0, b.1.decision, &b.1.name, &b.1.when)
    };
    let new: Vec<_> = now.iter().filter(|rule| !before.iter().any(|old| is_same(old, rule))).collect();
    let gone = before.iter().filter(|rule| !now.iter().any(|new| is_same(rule, new))).count();
    if new.is_empty() && gone == 0 {
        return None;
    }
    let word = |decision| match decision {
        RuleDecision::Allow => "allow",
        RuleDecision::Ask => "ask",
        RuleDecision::Deny => "deny",
    };
    let mut parts = Vec::new();
    if !new.is_empty() {
        let name = |(profile, rule): &&(Option<String>, RuleForm)| format!("{} {}", word(rule.decision), shown(rule.number, rule.name.as_deref(), profile.as_deref()));
        let mut names: Vec<String> = new.iter().take(NAMED).map(name).collect();
        if new.len() > NAMED {
            names.push(format!("and {} more", new.len() - NAMED));
        }
        parts.push(format!("{} new ({})", new.len(), names.join(", ")));
    }
    if gone > 0 {
        parts.push(format!("{gone} gone"));
    }
    Some(format!("Permission rules changed: {}", parts.join(", ")))
}

/// The most transient notices of a load, which the notice line shows at once.
const LINES: usize = 3;

/// What the notice line says after a load, oldest first: the warnings that the
/// config before didn't have, and what `change`d. What doesn't fit is counted,
/// and is in the log.
pub fn notices(now: &[Warned], before: &[Warned], change: Option<String>) -> Vec<String> {
    // One whose rule only moved was said.
    let is_said = |warned: &&Warned| before.iter().any(|old| (&old.rule, &old.why) == (&warned.rule, &warned.why));
    let new: Vec<&Warned> = now.iter().filter(|warned| !is_said(warned)).collect();
    let room = LINES - usize::from(change.is_some());
    let shown = if new.len() > room { room - 1 } else { new.len() };
    let mut lines: Vec<String> = new.iter().take(shown).map(ToString::to_string).collect();
    if new.len() > shown {
        lines.push(format!("{} more warnings about permission rules are in Brindle's log", new.len() - shown));
    }
    lines.extend(change);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Config {
        #[serde(default)]
        rules: RuleList,
    }

    fn list(text: &str) -> RuleList {
        toml::from_str::<Config>(text).expect("never an error").rules
    }

    fn numbers(list: &RuleList) -> Vec<u32> {
        list.form().rules().iter().map(|rule| rule.number).collect()
    }

    const TWO: &str = "\n[[rules]]\nname = \"cargo test\"\ndecision = \"allow\"\nwhen = 'runs(\"cargo test\")'\n\n[[rules]]\ndecision = \"deny\"\nwhen = 'mentions(\"rm\")'\n";

    #[test]
    fn a_list_is_read_with_its_numbers_names_and_places() {
        let read = list(TWO);
        assert_eq!(read.faults(), []);
        let form = read.form();
        assert!(matches!(form, RuleListForm::Ready { .. }));
        let [first, second] = form.rules() else { panic!("{form:?}") };
        assert_eq!((first.number, first.name.as_deref(), first.decision, first.when.as_str()), (1, Some("cargo test"), RuleDecision::Allow, "runs(\"cargo test\")"));
        assert_eq!((second.number, second.name.as_deref(), second.decision), (2, None, RuleDecision::Deny));
        assert_eq!(read.rules.iter().map(|placed| line_of(TWO, placed.at)).collect::<Vec<_>>(), [2, 7]);
        assert!(!read.is_empty() && list("").is_empty());
        // Written on one line.
        let inline = "x = 1\nrules = [{ decision = \"ask\", when = \"true\" }]";
        assert_eq!(numbers(&list(inline)), [1]);
    }

    /// Each error leaves the list broken, with its `deny` and `ask` rules and
    /// no `allow`, and says which rule it is, where, and why.
    #[test]
    fn a_rule_that_cant_be_used_breaks_its_list() {
        let long = "a".repeat(rules::NAME + 1);
        for (bad, why) in [
            ("decision = \"later\"\nwhen = \"true\"".to_owned(), "`decision` is `allow`, `ask`, or `deny`"),
            ("when = \"true\"".to_owned(), "it has no `decision`"),
            ("decision = \"allow\"".to_owned(), "it has no `when`"),
            ("decision = 1\nwhen = \"true\"".to_owned(), "`decision` is a text"),
            ("decision = \"allow\"\nwhen = 1".to_owned(), "`when` is a text"),
            ("decision = \"allow\"\nwhen = \"true\"\nname = 1".to_owned(), "`name` is a text"),
            ("decision = \"allow\"\nwhen = \"true\"\nif = 1".to_owned(), "a rule has no `if`, only `name`, `decision`, and `when`"),
            (format!("decision = \"allow\"\nwhen = \"true\"\nname = \"{long}\""), "a name has 1 to 80 characters, and no control character"),
            ("decision = \"allow\"\nwhen = \"true\"\nname = \"\"".to_owned(), "a name has 1 to 80 characters, and no control character"),
            ("decision = \"allow\"\nwhen = \".command |\"".to_owned(), "(at 11)"),
        ] {
            let text = format!("{TWO}\n[[rules]]\n{bad}\n");
            let read = list(&text);
            assert!(matches!(read.form(), RuleListForm::Broken { .. }), "{bad}");
            assert_eq!(numbers(&read), [2], "{bad}");
            let [fault] = read.faults() else { panic!("{bad}: {:?}", read.faults()) };
            assert_eq!((fault.rule.as_ref().map(|(number, _)| *number), line_of(&text, fault.at)), (Some(3), 11), "{bad}");
            assert!(fault.why.contains(why), "{bad}: {}", fault.why);
        }
    }

    #[test]
    fn what_isnt_a_list_is_a_broken_one() {
        for text in ["rules = 1", "rules = \"x\"", "rules = true", "rules = 1.5", "[rules]\ndecision = \"deny\"", "rules = 2026-12-27"] {
            let read = list(text);
            assert!(matches!(read.form(), RuleListForm::Broken { .. }), "{text}");
            assert_eq!((read.faults().len(), numbers(&read).len()), (1, 0), "{text}");
        }
        let odd = list("rules = [1, { decision = \"deny\", when = \"true\" }]");
        assert_eq!((numbers(&odd), odd.faults().len()), (vec![2], 1));
        assert_eq!(list("rules = []"), RuleList::default());
    }

    #[test]
    fn a_list_past_its_bounds_is_broken() {
        let rule = "[[rules]]\ndecision = \"deny\"\nwhen = \"true\"\n";
        assert_eq!(list(&rule.repeat(rules::RULES)).faults(), []);
        let many = list(&rule.repeat(rules::RULES + 1));
        assert_eq!((many.faults().len(), numbers(&many).len()), (1, rules::RULES));
        assert_eq!(many.faults()[0].rule, None);
        let long = format!("[[rules]]\ndecision = \"deny\"\nwhen = 'mentions(\"{}\")'\n", "a".repeat(4000));
        let long = list(&long.repeat(17));
        assert!(long.faults()[0].why.contains("64 KiB") && numbers(&long).len() == 16, "{:?}", long.faults());
    }

    #[test]
    fn a_rule_is_warned_of_with_its_place() {
        let text = "[[rules]]\nname = \"all\"\ndecision = \"allow\"\nwhen = \"true\"\n";
        let [warned] = &list(text).warnings(None, text)[..] else { panic!("one") };
        assert_eq!(warned.to_string(), "Permission rule \"all\", line 1: Allows everything Brindle can read whole");
        let text = text.replace("name = \"all\"\n", "");
        let warned = list(&text).warnings(Some("Claude"), &text);
        assert_eq!(warned[0].to_string(), "Permission rule 1 (Claude), line 1: Allows everything Brindle can read whole");
        assert_eq!(list(TWO).warnings(None, TWO), []);
    }

    /// At most three lines show at once, so more warnings than fit are counted.
    #[test]
    fn a_reload_says_what_changed_and_only_new_warnings() {
        let warned = |rule: &str, line: usize| Warned { rule: rule.into(), line, why: "w".into() };
        let lines = |now: &[Warned], before: &[Warned], change: Option<&str>| notices(now, before, change.map(str::to_owned));
        let three = [warned("rule 1 (global)", 3), warned("\"a\"", 9), warned("\"b\"", 12)];
        assert_eq!(lines(&three[..1], &[], None), ["Permission rule 1 (global), line 3: w"]);
        assert_eq!(lines(&three, &[], None).len(), 3);
        assert_eq!(
            lines(&three, &[], Some("changed")),
            ["Permission rule 1 (global), line 3: w", "2 more warnings about permission rules are in Brindle's log", "changed"]
        );
        // One that only moved was said.
        assert_eq!(lines(&[warned("\"a\"", 20), warned("\"b\"", 12)], &three[..2], None), ["Permission rule \"b\", line 12: w"]);
        assert!(lines(&three, &three, None).is_empty());
    }

    /// Decision 3's table: what a session gets when the config can't be read,
    /// or has no such profile.
    #[test]
    fn a_session_gets_broken_lists_for_what_isnt_known() {
        let (global, own) = (list(TWO), list("[[rules]]\ndecision = \"ask\"\nwhen = \"true\"\n"));
        let is_broken = |form: &RuleListForm| matches!(form, RuleListForm::Broken { .. });
        let whole = form(&global, Named::One(&own), true, "local", vec!["/c".into()]);
        assert_eq!((whole.host.as_str(), &whole.global, &whole.profile, &whole.own[..]), ("local", &global.form(), &own.form(), &["/c".to_owned()][..]));
        let none = RuleList::default();
        for named in [Named::among([]), Named::among([&own, &none]), Named::among([&none, &own])] {
            let gone = form(&global, named, true, "box", Vec::new());
            assert!(!is_broken(&gone.global) && is_broken(&gone.profile) && gone.profile.rules().is_empty(), "{named:?}");
        }
        assert_eq!((Named::among([&own]), Named::among([&none, &none])), (Named::One(&own), Named::One(&none)));
        let unread = form(&global, Named::One(&own), false, "box", Vec::new());
        assert!(is_broken(&unread.global) && is_broken(&unread.profile));
        assert!(unread.global.rules().is_empty() && unread.profile.rules().is_empty());
        assert!(form(&none, Named::One(&none), true, "box", Vec::new()).is_none());
    }

    #[test]
    fn a_change_is_said_with_the_new_rules_names() {
        let (none, two) = (RuleList::default(), list(TWO));
        assert_eq!(change_notice(&[(None, &two)], &[(None, &two)]), None);
        assert_eq!(
            change_notice(&[(None, &none)], &[(None, &two)]).as_deref(),
            Some("Permission rules changed: 2 new (allow \"cargo test\", deny rule 2 (global))")
        );
        assert_eq!(change_notice(&[(None, &two)], &[(None, &none)]).as_deref(), Some("Permission rules changed: 2 gone"));
        // The same rule after another came before it.
        let moved = format!("[[rules]]\ndecision = \"ask\"\nwhen = \"true\"\n{TWO}");
        assert_eq!(
            change_notice(&[(Some("Claude"), &two)], &[(Some("Claude"), &list(&moved))]).as_deref(),
            Some("Permission rules changed: 1 new (ask rule 1 (Claude))")
        );
        let many = "[[rules]]\ndecision = \"deny\"\nwhen = 'mentions(\"aN\")'\n";
        let many: String = (0..7).map(|n| many.replace('N', &n.to_string())).collect();
        let said = change_notice(&[], &[(None, &list(&many))]).expect("a change");
        assert!(said.starts_with("Permission rules changed: 7 new (") && said.ends_with(", and 2 more)"), "{said}");
    }
}
