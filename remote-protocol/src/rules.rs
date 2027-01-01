//! Permission rules on the wire and in a session's meta (OpenSpec change
//! `agents-permission-rules`, design decision 8): `SPAWN_AGENT`'s and
//! `AGENT_RULES`' `rules`, what the core keeps of them with the session, and
//! what a try of a filter came to (`AGENT_RULE_TRIED`). This crate carries a filter as its text; `brindle-rules` reads it.
//!
//! **What can't be read is never less than it was.** A rule that this build
//! can't read, a list that is missing or said twice, and a list or a state
//! that it doesn't know leave a list broken, and while one is, nothing is
//! allowed. A list that wasn't said must not pass for one without a denial.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// What a rule does with a request that it matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleDecision {
    Allow,
    Ask,
    Deny,
}

/// A rule as the config has it, its fields in sorted order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleForm {
    pub decision: RuleDecision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its place in the config's list, from 1.
    pub number: u32,
    /// Its filter's text.
    pub when: String,
}

/// One of the user's lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleListForm {
    /// Every rule of the list.
    Ready { rules: Vec<RuleForm> },
    /// A list with an error: the rules of it that could be read, and why
    /// not all could.
    Broken { why: String, rules: Vec<RuleForm> },
}

impl RuleListForm {
    /// A list with no rule in it.
    pub fn none() -> Self {
        Self::Ready { rules: Vec::new() }
    }

    pub fn rules(&self) -> &[RuleForm] {
        match self {
            Self::Ready { rules } | Self::Broken { rules, .. } => rules,
        }
    }

    /// The same rules in a list that is broken.
    fn broken(self, why: &str) -> Self {
        match self {
            Self::Ready { rules } => Self::Broken { why: why.to_owned(), rules },
            broken @ Self::Broken { .. } => broken,
        }
    }

    /// Reads one list of [`RulesForm`]'s `lists`.
    fn read(value: &Value) -> Self {
        let given = value.get("rules").and_then(Value::as_array);
        let read: Vec<RuleForm> = given.into_iter().flatten().filter_map(|rule| RuleForm::deserialize(rule).ok()).collect();
        let whole = given.is_some_and(|given| given.len() == read.len());
        match value.get("state").and_then(Value::as_str) {
            Some("ready") if whole => Self::Ready { rules: read },
            Some("ready") => Self::Broken { why: "it has a rule that this server can't read".to_owned(), rules: read },
            Some("broken") => {
                let why = value.get("why").and_then(Value::as_str).unwrap_or("it has an error");
                Self::Broken { why: why.to_owned(), rules: read }
            }
            // What the rules of a state that isn't known are for isn't known.
            Some(_) | None => Self::Broken { why: "this server can't read it".to_owned(), rules: Vec::new() },
        }
    }

    fn to_value(&self, list: &str) -> Value {
        match self {
            Self::Ready { rules } => serde_json::json!({"list": list, "rules": rules, "state": "ready"}),
            Self::Broken { why, rules } => serde_json::json!({"list": list, "rules": rules, "state": "broken", "why": why}),
        }
    }
}

/// The rules of an agent session: both of the user's lists, and what a rule
/// may ask of the session's place.
///
/// It is written `{host, lists: [{list, state, rules, why?}], own}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesForm {
    /// `local`, or the remote's name.
    pub host: String,
    /// The list for every agent profile, and the session's profile's.
    pub global: RuleListForm,
    pub profile: RuleListForm,
    /// Brindle's own directories on the session's host, for a session on
    /// Brindle's. The core adds its own.
    pub own: Vec<String>,
}

const GLOBAL: &str = "global";
const PROFILE: &str = "profile";

impl RulesForm {
    /// Whether it says nothing: two whole lists with no rule.
    pub fn is_none(&self) -> bool {
        [&self.global, &self.profile].iter().all(|list| **list == RuleListForm::none())
    }
}

impl Serialize for RulesForm {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Form<'a> {
            host: &'a str,
            lists: [Value; 2],
            #[serde(skip_serializing_if = "<[String]>::is_empty")]
            own: &'a [String],
        }
        Form { host: &self.host, lists: [self.global.to_value(GLOBAL), self.profile.to_value(PROFILE)], own: &self.own }
            .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for RulesForm {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Form {
            host: String,
            #[serde(default)]
            lists: Vec<Value>,
            #[serde(default)]
            own: Vec<String>,
        }
        let form = Form::deserialize(deserializer)?;
        let named = |name: &str| {
            let mut found = form.lists.iter().filter(|list| list.get("list").and_then(Value::as_str) == Some(name));
            match (found.next(), found.next()) {
                (Some(list), None) => RuleListForm::read(list),
                (Some(list), Some(_)) => RuleListForm::read(list).broken("it was sent twice"),
                (None, _) => RuleListForm::Broken { why: "it wasn't sent".to_owned(), rules: Vec::new() },
            }
        };
        let (mut global, mut profile) = (named(GLOBAL), named(PROFILE));
        let is_known = |list: &Value| matches!(list.get("list").and_then(Value::as_str), Some(GLOBAL | PROFILE));
        if !form.lists.iter().all(is_known) {
            let why = "there is another list that this server can't read";
            (global, profile) = (global.broken(why), profile.broken(why));
        }
        Ok(Self { host: form.host, global, profile, own: form.own })
    }
}

/// The rules in a session's meta, and whether they are paused, so that both
/// outlast the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptRules {
    Whole { paused: bool, rules: RulesForm },
    /// There were some, and they aren't there: they couldn't be read, or were
    /// too long to keep. Never taken for a session without rules. The pause
    /// outlives them: only a person ends one, and one that can't be read
    /// counts as one.
    Lost { paused: bool },
}

impl KeptRules {
    pub fn paused(&self) -> bool {
        match self {
            Self::Whole { paused, .. } | Self::Lost { paused } => *paused,
        }
    }
}

impl Serialize for KeptRules {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Kept<'a> {
            #[serde(skip_serializing_if = "Option::is_none")]
            paused: Option<bool>,
            #[serde(skip_serializing_if = "Option::is_none")]
            rules: Option<&'a RulesForm>,
        }
        let rules = match self {
            Self::Whole { rules, .. } => Some(rules),
            Self::Lost { .. } => None,
        };
        Kept { paused: self.paused().then_some(true), rules }.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for KeptRules {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let paused = match value.as_object().map(|kept| kept.get("paused")) {
            Some(None) => Some(false),
            Some(Some(paused)) => paused.as_bool(),
            None => None,
        };
        let rules = value.get("rules").and_then(|rules| RulesForm::deserialize(rules).ok());
        Ok(match (paused, rules) {
            (Some(paused), Some(rules)) => Self::Whole { paused, rules },
            (paused, _) => Self::Lost { paused: paused.unwrap_or(true) },
        })
    }
}

/// What the `ERROR` that answers an `AGENT_RULE_TRY` says when a newer one of
/// the client's took its place before it began, so that the sender asks again.
pub const RULE_TRY_REPLACED: &str = "a newer AGENT_RULE_TRY took its place";

/// What an `AGENT_RULE_TRY` came to (decision 11), tagged `state`; an unknown
/// one is refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RuleTried {
    /// The request waits. `suggestions` are the filters that would allow it,
    /// the narrowest first, and `would_allow` says whether the filter of the
    /// try would, by itself; left out when it had none.
    Waits {
        #[serde(default)]
        suggestions: Vec<RuleSuggestion>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        would_allow: Option<bool>,
        /// The request's command as rules see it, sent only when it isn't the
        /// one in the log: Codex's, out of its wrapper (OpenSpec change
        /// `agents-rules-joined-commands`, decision 9).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
    /// The request waits for no answer any more.
    Gone,
    /// The core doesn't have the request to read again: it was read before a
    /// restart, or newer ones took its place.
    Lost,
    /// This core can't use the filter, and why.
    Refused { why: String },
}

impl RuleTried {
    /// The same without the suggestions that nobody can put in words.
    pub fn known(mut self) -> Self {
        if let Self::Waits { suggestions, .. } = &mut self {
            suggestions.retain(|suggestion| !matches!(suggestion.allows, RuleAllows::Unknown { .. }));
        }
        self
    }
}

/// A filter to offer for a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSuggestion {
    pub allows: RuleAllows,
    /// The filter's text, as a rule's `when`.
    pub filter: String,
}

/// What a suggestion allows, tagged `kind`: a name that Brindle has words
/// for, never a sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RuleAllows {
    /// This exact command, in this directory.
    ThisCommand,
    /// These first words with any arguments, in the session's directory.
    AnyArguments { words: String },
    /// The same, but for long options and paths.
    ShortArguments { words: String },
    /// Any change to these files exactly.
    ChangeFiles,
    ReadFiles,
    /// Any change in the session's directory.
    ChangeDirectory,
    ReadDirectory,
    /// This tool of this MCP server, with any arguments. The names are the
    /// agent's text.
    ThisTool { server: String, tool: String },
    /// This URL exactly.
    ThisUrl,
    /// Any of these, two at least, for the parts of a joined command
    /// (`agents-rules-joined-commands`, decision 11).
    Parts {
        #[serde(deserialize_with = "two_or_more")]
        each: Vec<AllowedCommand>,
    },
    /// One that this build doesn't know, or that lacks what it goes by. It
    /// isn't offered, since nothing can say what it would allow.
    #[serde(untagged)]
    Unknown { kind: String },
}

/// One of the commands that [`RuleAllows::Parts`] allows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowedCommand {
    /// Its first words, which any arguments may follow.
    pub words: String,
    /// But for long options and paths.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub short: bool,
}

/// Fewer would read as another kind, or as nothing, so they aren't known.
fn two_or_more<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<AllowedCommand>, D::Error> {
    let each = Vec::<AllowedCommand>::deserialize(deserializer)?;
    if each.len() < 2 {
        return Err(serde::de::Error::invalid_length(each.len(), &"two commands or more"));
    }
    Ok(each)
}

#[cfg(test)]
pub(crate) mod samples {
    use super::*;

    pub(crate) fn rule(number: u32, decision: RuleDecision, when: &str) -> RuleForm {
        RuleForm { decision, name: None, number, when: when.into() }
    }

    /// Both lists with rules, on this machine.
    pub(crate) fn rules() -> RulesForm {
        let named = RuleForm { name: Some("cargo test".into()), ..rule(1, RuleDecision::Allow, "runs(\"cargo test\")") };
        RulesForm {
            host: "local".into(),
            global: RuleListForm::Ready { rules: vec![named, rule(2, RuleDecision::Ask, ".kind == \"fetch\"")] },
            profile: RuleListForm::Broken {
                why: "rule 2 has an unknown decision".into(),
                rules: vec![rule(1, RuleDecision::Deny, "mentions(\"rm\")")],
            },
            own: vec!["/home/u/.config/brindle".into()],
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::samples::{rule, rules};
    use super::*;

    fn read(value: Value) -> RulesForm {
        serde_json::from_value(value).expect("rules")
    }

    fn is_broken(list: &RuleListForm) -> bool {
        matches!(list, RuleListForm::Broken { .. })
    }

    #[test]
    fn rules_read_back_and_have_sorted_keys() {
        let rules = rules();
        let text = serde_json::to_string(&rules).expect("a text");
        assert_eq!(
            text,
            concat!(
                r#"{"host":"local","lists":[{"list":"global","rules":[{"decision":"allow","name":"cargo test","number":1,"when":"runs(\"cargo test\")"},"#,
                r#"{"decision":"ask","number":2,"when":".kind == \"fetch\""}],"state":"ready"},"#,
                r#"{"list":"profile","rules":[{"decision":"deny","number":1,"when":"mentions(\"rm\")"}],"state":"broken","why":"rule 2 has an unknown decision"}],"#,
                r#""own":["/home/u/.config/brindle"]}"#
            )
        );
        assert_eq!(serde_json::from_str::<RulesForm>(&text).expect("rules"), rules);
        assert!(!rules.is_none());
        let none = RulesForm { global: RuleListForm::none(), profile: RuleListForm::none(), own: Vec::new(), ..rules };
        assert!(none.is_none());
        assert_eq!(read(serde_json::to_value(&none).expect("a value")), none);
        let broken = RulesForm { profile: RuleListForm::Broken { why: "a".into(), rules: Vec::new() }, ..none };
        assert!(!broken.is_none());
    }

    /// Whatever is missing, unknown, or said twice leaves a list broken, with
    /// the rules that could be read, never whole with fewer.
    #[test]
    fn what_cannot_be_read_breaks_its_list() {
        let ready = |list: &str, rules: Value| json!({"list": list, "state": "ready", "rules": rules});
        let deny = json!({"number": 1, "decision": "deny", "when": "true"});
        let whole = ready("global", json!([deny]));
        let profile = ready("profile", json!([]));
        assert!(!is_broken(&read(json!({"host": "local", "lists": [whole, profile]})).global));
        for global in [
            ready("global", json!([deny, {"number": 2, "decision": "later", "when": "true"}])),
            ready("global", json!([deny, {"number": 2, "decision": "allow"}])),
            ready("global", json!([deny, {"number": -2, "decision": "allow", "when": "true"}])),
            ready("global", json!([deny, {"number": 2, "decision": "allow", "when": ["true"]}])),
            ready("global", json!([deny, 7])),
            json!({"list": "global", "state": "broken", "rules": [deny]}),
        ] {
            let form = read(json!({"host": "local", "lists": [profile, global]}));
            assert!(is_broken(&form.global) && !is_broken(&form.profile), "{global}");
            assert_eq!(form.global.rules(), [rule(1, RuleDecision::Deny, "true")], "{global}");
        }
        for global in [
            ready("global", json!("x")),
            json!({"list": "global", "state": "later", "rules": [deny]}),
            json!({"list": "global", "rules": [deny]}),
            json!({"list": "global", "state": "ready"}),
        ] {
            let form = read(json!({"host": "local", "lists": [global, profile]}));
            assert!(is_broken(&form.global) && form.global.rules().is_empty(), "{global}");
        }
        // One that wasn't sent, sent twice, or isn't known.
        assert!(is_broken(&read(json!({"host": "local", "lists": [whole]})).profile));
        let none = read(json!({"host": "local"}));
        assert!(is_broken(&none.global) && is_broken(&none.profile) && !none.is_none());
        let twice = read(json!({"host": "local", "lists": [whole, whole, profile]}));
        assert!(is_broken(&twice.global) && twice.global.rules().len() == 1);
        for other in [ready("team", json!([deny])), json!(7), json!({"state": "ready"})] {
            let more = read(json!({"host": "local", "lists": [whole, profile, other]}));
            assert!(is_broken(&more.global) && is_broken(&more.profile), "{other}");
        }
        for value in [json!({}), json!({"host": 7}), json!({"host": "a", "lists": 7}), json!({"host": "a", "own": [7]}), json!([])] {
            assert!(serde_json::from_value::<RulesForm>(value.clone()).is_err(), "{value}");
        }
    }

    /// A suggestion that this build has no words for is read, and known as one.
    #[test]
    fn what_a_suggestion_allows_is_known_or_unknown() {
        let words = || "cargo test".to_owned();
        for (value, allows) in [
            (json!({"kind": "this_command"}), RuleAllows::ThisCommand),
            (json!({"kind": "any_arguments", "words": "cargo test"}), RuleAllows::AnyArguments { words: words() }),
            (json!({"kind": "short_arguments", "words": "cargo test"}), RuleAllows::ShortArguments { words: words() }),
            (
                json!({"kind": "parts", "each": [{"words": "cargo test", "short": true}, {"words": "ls"}]}),
                RuleAllows::Parts {
                    each: vec![AllowedCommand { words: words(), short: true }, AllowedCommand { words: "ls".into(), short: false }],
                },
            ),
            (json!({"kind": "change_files"}), RuleAllows::ChangeFiles),
            (json!({"kind": "read_files"}), RuleAllows::ReadFiles),
            (json!({"kind": "change_directory"}), RuleAllows::ChangeDirectory),
            (json!({"kind": "read_directory"}), RuleAllows::ReadDirectory),
            (json!({"kind": "this_tool", "server": "a", "tool": "b"}), RuleAllows::ThisTool { server: "a".into(), tool: "b".into() }),
            (json!({"kind": "this_url"}), RuleAllows::ThisUrl),
            (json!({"kind": "any_domain"}), RuleAllows::Unknown { kind: "any_domain".into() }),
        ] {
            assert_eq!(serde_json::from_value::<RuleAllows>(value.clone()).expect("a kind"), allows, "{value}");
            assert_eq!(serde_json::to_value(&allows).expect("a value"), value);
        }
        for value in [
            json!({"kind": "any_arguments"}),
            json!({"kind": "short_arguments", "words": 7}),
            json!({"kind": "this_tool", "server": "a"}),
            json!({"kind": "parts"}),
            json!({"kind": "parts", "each": []}),
            json!({"kind": "parts", "each": [{"words": "ls"}]}),
            json!({"kind": "parts", "each": [{"words": "ls"}, {"short": true}]}),
            json!({"kind": "any_domain", "domain": "a.example"}),
        ] {
            let read = serde_json::from_value::<RuleAllows>(value.clone()).expect("a kind");
            assert!(matches!(read, RuleAllows::Unknown { .. }), "{value}: {read:?}");
        }
        let suggestion = |allows| RuleSuggestion { allows, filter: "true".into() };
        let suggestions = vec![suggestion(RuleAllows::Unknown { kind: "any_domain".into() }), suggestion(RuleAllows::ThisUrl)];
        let waits = |suggestions| RuleTried::Waits { suggestions, would_allow: Some(true), command: Some("ls".into()) };
        assert_eq!(waits(suggestions).known(), waits(vec![suggestion(RuleAllows::ThisUrl)]));
        assert_eq!(RuleTried::Lost.known(), RuleTried::Lost);
        for value in [json!({}), json!({"kind": 7}), json!("this_url"), json!(null)] {
            assert!(serde_json::from_value::<RuleAllows>(value.clone()).is_err(), "{value}");
        }
    }

    #[test]
    fn kept_rules_read_back_and_what_cannot_be_read_is_lost() {
        for paused in [false, true] {
            let kept = KeptRules::Whole { paused, rules: rules() };
            let value = serde_json::to_value(&kept).expect("a value");
            assert_eq!(value.get("paused").is_some(), paused);
            assert_eq!(serde_json::from_value::<KeptRules>(value).expect("kept"), kept);
        }
        assert_eq!(serde_json::to_string(&KeptRules::Lost { paused: false }).expect("a text"), "{}");
        assert_eq!(serde_json::to_string(&KeptRules::Lost { paused: true }).expect("a text"), r#"{"paused":true}"#);
        let rules = serde_json::to_value(rules()).expect("a value");
        for (value, paused) in [
            (json!({}), false),
            (json!({"rules": {}}), false),
            (json!({"rules": 7, "paused": false}), false),
            (json!({"rules": 7, "paused": true}), true),
            (json!({"paused": true}), true),
            // A pause that can't be read counts as one.
            (json!({"rules": rules, "paused": "x"}), true),
            (json!({"rules": rules, "paused": null}), true),
            (json!(7), true),
            (json!([]), true),
            (json!("x"), true),
        ] {
            assert_eq!(serde_json::from_value::<KeptRules>(value.clone()).expect("kept"), KeptRules::Lost { paused }, "{value}");
        }
    }
}
