//! A profile's starting values for an agent's session options (OpenSpec
//! change `agents-option-defaults`, design decisions 1, 2 and 4): which
//! held option a value names, which of its choices it means, and which
//! value is set next. The start sequence (`lifecycle.rs`) sets them one at
//! a time before the agent is ready.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::fmt;

use brindle_remote_protocol::client::{OptionValue, StartingOption, StartingValue};
use brindle_transcript::{
    AgentState, NoticeLevel, NoticeWeight, StartStage, OptionCategory, OptionChoice, OptionControl, SessionOption, clean,
};


use super::lifecycle::{Applied, Greeting, Phase};
use super::options::default_met;
use super::{Answer, Moment, Step};

/// Why a starting value can't be set: its text is the notice the log gets.
/// It names no profile, since a value may come from the command line
/// (OpenSpec change `agents-option-flags` decision 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Unmatched {
    /// No option has the key's category, id or name.
    NoOption { key: String },
    /// The option `name` has no choice the value means.
    NoChoice { name: String, value: String },
}

impl fmt::Display for Unmatched {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoOption { key } => {
                write!(f, "the starting option \"{}\" isn't one the agent offers", clean(key))
            }
            Self::NoChoice { name, value } => {
                write!(f, "the starting value \"{}\" for {name} isn't one the agent offers", clean(value))
            }
        }
    }
}

/// The category a key names, when it is one of ACP's category words
/// (ignoring ASCII case).
fn category_of(key: &str) -> Option<OptionCategory> {
    [
        ("mode", OptionCategory::Mode),
        ("model", OptionCategory::Model),
        ("model_config", OptionCategory::ModelConfig),
        ("thought_level", OptionCategory::ThoughtLevel),
    ]
    .into_iter()
    .find_map(|(word, category)| key.eq_ignore_ascii_case(word).then_some(category))
}

/// Whether two texts are the same, ignoring case.
fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// The held option `key` names (decision 1): the first of that category
/// when it is a category word, else the one with that id, else the one
/// with that name, ignoring case.
pub(super) fn named<'a>(options: &'a [SessionOption], key: &str) -> Option<&'a SessionOption> {
    category_of(key)
        .and_then(|category| options.iter().find(|option| option.category == category))
        .or_else(|| options.iter().find(|option| option.id == key))
        .or_else(|| options.iter().find(|option| same(&option.name, key)))
}

/// The value as a notice shows it.
fn shown(value: &StartingValue) -> String {
    match value {
        StartingValue::Text { text } => text.clone(),
        StartingValue::Flag { on } => on.to_string(),
    }
}

/// The words an on/off value matches in a choice's value or name.
fn flag_words(on: bool) -> [&'static str; 2] {
    if on { ["on", "true"] } else { ["off", "false"] }
}

/// The choice a value means (decision 2): by value, else by name ignoring
/// case, else by value ignoring case; an on/off value, the choice valued or
/// named `on`/`true` or `off`/`false`.
fn choice<'a>(choices: &'a [OptionChoice], value: &StartingValue) -> Option<&'a OptionChoice> {
    match value {
        StartingValue::Text { text } => choices
            .iter()
            .find(|choice| choice.value == *text)
            .or_else(|| choices.iter().find(|choice| same(&choice.name, text)))
            .or_else(|| choices.iter().find(|choice| same(&choice.value, text))),
        StartingValue::Flag { on } => choices.iter().find(|choice| {
            flag_words(*on)
                .iter()
                .any(|word| same(&choice.value, word) || same(&choice.name, word))
        }),
    }
}

/// What a toggle's value means: on/off, or the text `on`, `off`, `true` or
/// `false`, ignoring case.
fn toggle(value: &StartingValue) -> Option<bool> {
    match value {
        StartingValue::Flag { on } => Some(*on),
        StartingValue::Text { text } => [true, false]
            .into_iter()
            .find(|on| flag_words(*on).iter().any(|word| same(text, word))),
    }
}

/// The held option a starting value names and the value to set it to, or
/// why it can't be set.
pub(super) fn resolve(
    options: &[SessionOption],
    wanted: &StartingOption,
) -> Result<(String, OptionValue), Unmatched> {
    let Some(option) = named(options, &wanted.option) else {
        return Err(Unmatched::NoOption {
            key: wanted.option.clone(),
        });
    };
    let value = match &option.kind {
        OptionControl::Select { choices, .. } => {
            choice(choices, &wanted.value).map(|choice| OptionValue::Choice {
                value: choice.value.clone(),
            })
        }
        OptionControl::Toggle { .. } => toggle(&wanted.value).map(|on| OptionValue::Toggle { on }),
    };
    match value {
        Some(value) => Ok((option.id.clone(), value)),
        None => Err(Unmatched::NoChoice {
            name: option.name.clone(),
            value: shown(&wanted.value),
        }),
    }
}

/// Whether a starting value is already met though no choice matches it
/// (`agents-air-extensions`, decision 4): `default`, ignoring case, for an
/// option whose agent dropped its `default` row for a recommendation
/// ([`default_met`]).
pub(super) fn starting_value_met(options: &[SessionOption], wanted: &StartingOption) -> bool {
    let Some(option) = named(options, &wanted.option) else {
        return false;
    };
    match &wanted.value {
        StartingValue::Text { text } if same(text, "default") => default_met(
            option,
            &OptionValue::Choice {
                value: "default".to_owned(),
            },
        ),
        StartingValue::Text { .. } | StartingValue::Flag { .. } => false,
    }
}

/// Whether `value` is option `id`'s current value already.
pub(super) fn current(options: &[SessionOption], id: &str, value: &OptionValue) -> bool {
    options
        .iter()
        .find(|option| option.id == id)
        .is_some_and(|option| match (&option.kind, value) {
            (OptionControl::Select { current, .. }, OptionValue::Choice { value }) => current == value,
            (OptionControl::Toggle { on }, OptionValue::Toggle { on: wanted }) => on == wanted,
            (OptionControl::Select { .. }, OptionValue::Toggle { .. })
            | (OptionControl::Toggle { .. }, OptionValue::Choice { .. }) => false,
        })
}

/// Which of the values `left` is set next (decision 4): the first that
/// names a model option, since setting the model resets other options,
/// else the first. `None` with none left.
pub(super) fn next_starting(options: &[SessionOption], left: &[StartingOption]) -> Option<usize> {
    if left.is_empty() {
        return None;
    }
    let model = left.iter().position(|wanted| {
        named(options, &wanted.option).is_some_and(|option| option.category == OptionCategory::Model)
    });
    Some(model.unwrap_or(0))
}

impl Step<'_> {
    /// Sets the next of the session's starting values in conversation
    /// `session` (decision 12): each that can't be set is a notice and
    /// the next is tried, one already current sends nothing; the first that
    /// is sent puts the session in [`Phase::Applying`], checkpointed first.
    /// With none left, the agent is ready.
    pub(super) fn apply_starting(&mut self, session: String, greeting: Greeting) {
        while let Some(at) = next_starting(self.s.transcript.options(), &self.s.starting) {
            let wanted = self.s.starting.remove(at);
            if starting_value_met(self.s.transcript.options(), &wanted) {
                continue;
            }
            let (id, value) = match resolve(self.s.transcript.options(), &wanted) {
                Ok(found) => found,
                Err(why) => {
                    self.notice(NoticeLevel::Warning, NoticeWeight::Normal, why.to_string());
                    continue;
                }
            };
            if current(self.s.transcript.options(), &id, &value) {
                continue;
            }
            // Every held option has its key (`bounded_options`).
            let Some(key) = self.s.keys.get(&id).cloned() else {
                let why = Unmatched::NoOption { key: wanted.option };
                self.notice(NoticeLevel::Warning, NoticeWeight::Normal, why.to_string());
                continue;
            };
            let line = self.s.rpc.starting(&session, &key, &value);
            if !matches!(self.s.phase, Phase::Applying { .. }) {
                self.agent(AgentState::starting_in(StartStage::Applying));
            }
            self.s.phase = Phase::Applying {
                session,
                greeting,
                option: id,
                value,
                applied: Applied::Starting,
            };
            self.out.stdin.extend(line);
            self.mark(Moment::BeforeRequest);
            return;
        }
        self.become_ready(session, greeting);
    }

    /// The agent's answer to the value out: read as a client's set's is (a
    /// kept value set back is said, `agents-option-restore` decision 8),
    /// then the next is set.
    pub(super) fn applying_answered(&mut self, result: Answer<'_>) {
        let Some((session, greeting, option, value, applied)) = self.applying() else {
            return;
        };
        self.option_set(&option, &value, result);
        match applied {
            Applied::Starting => self.apply_starting(session, greeting),
            Applied::Restoring => {
                self.said_set_back(&option, &value);
                self.apply_restoring(session, greeting);
            }
            // A carried value set is no news (`agents-clear-rename`).
            applied @ Applied::Clearing { .. } => self.apply_values(session, greeting, applied),
        }
    }

    /// The answer to the value out was lost with the agent's output (a
    /// core restart that cut the holder's tail): said, and the next one
    /// set.
    pub(super) fn applying_lost(&mut self) {
        let Some((session, greeting, option, value, applied)) = self.applying() else {
            return;
        };
        self.not_changed(
            &option,
            &value,
            "its answer was lost while the terminal server restarted",
        );
        match applied {
            Applied::Starting => self.apply_starting(session, greeting),
            Applied::Restoring => self.apply_restoring(session, greeting),
            applied @ Applied::Clearing { .. } => self.apply_values(session, greeting, applied),
        }
    }

    /// The applying phase's conversation, greeting, set out and whose
    /// values it sets.
    fn applying(&self) -> Option<(String, Greeting, String, OptionValue, Applied)> {
        let Phase::Applying {
            session,
            greeting,
            option,
            value,
            applied,
        } = &self.s.phase
        else {
            return None;
        };
        Some((session.clone(), greeting.clone(), option.clone(), value.clone(), applied.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select(id: &str, name: &str, category: OptionCategory, current: &str, choices: &[(&str, &str)]) -> SessionOption {
        SessionOption {
            id: id.into(),
            name: name.into(),
            description: None,
            category,
            kind: OptionControl::Select {
                current: current.into(),
                choices: choices
                    .iter()
                    .map(|(value, name)| OptionChoice {
                        value: (*value).into(),
                        name: (*name).into(),
                        description: None,
                        group: None,
                        efforts: None,
                        mode: None,
                    })
                    .collect(),
            },
            default: None,
            recommended: None,
        }
    }

    fn other(name: &str) -> OptionCategory {
        OptionCategory::Other { name: name.into() }
    }

    /// claude-agent-acp 0.112's options (`claude-agent-acp-0.112.0-auto.log`),
    /// the model list cut short.
    fn claude() -> Vec<SessionOption> {
        vec![
            select("model", "Model", OptionCategory::Model, "opus", &[
                ("default", "Default (recommended)"),
                ("opus", "Opus 5.5"),
                ("sonnet", "Sonnet 5.5"),
                ("haiku", "Haiku 5.5"),
            ]),
            select("effort", "Effort", OptionCategory::ThoughtLevel, "medium", &[
                ("default", "Default"),
                ("low", "Low"),
                ("medium", "Medium"),
                ("high", "High"),
                ("max", "Max"),
            ]),
            select("fast", "Fast mode", other("speed"), "off", &[("off", "Off"), ("on", "On")]),
            select("mode", "Mode", OptionCategory::Mode, "auto", &[
                ("default", "Manual"),
                ("acceptEdits", "Accept edits"),
                ("plan", "Plan"),
                ("auto", "Auto"),
                ("bypassPermissions", "Bypass permissions"),
            ]),
        ]
    }

    /// codex-acp 2.12's (`codex-acp-2.12.0-auth-terminal.log`).
    fn codex() -> Vec<SessionOption> {
        vec![
            select("model", "Model", OptionCategory::Model, "gpt-6-luna", &[
                ("gpt-6-luna", "6 Luna"),
                ("gpt-5.6-terra", "5.6 Terra"),
            ]),
            select("reasoning_effort", "Reasoning effort", OptionCategory::ThoughtLevel, "medium", &[
                ("low", "Low"),
                ("medium", "Medium"),
                ("high", "High"),
            ]),
            select("mode", "Mode", OptionCategory::Mode, "agent", &[
                ("read-only", "Read-only"),
                ("workspace-write", "Workspace access"),
                ("agent", "Auto review"),
                ("agent-full-access", "Full access"),
            ]),
            select("collaboration_mode", "Collaboration mode", other("collaboration_mode"), "default", &[
                ("default", "Default"),
                ("plan", "Plan"),
            ]),
        ]
    }

    /// copilot 1.0.115's (`copilot-1.0.115-reject.log`): its modes are
    /// valued by URL.
    fn copilot() -> Vec<SessionOption> {
        const BASE: &str = "https://agentclientprotocol.com/protocol/session-modes#";
        let agent = format!("{BASE}agent");
        let plan = format!("{BASE}plan");
        let autopilot = format!("{BASE}autopilot");
        vec![
            select("mode", "Mode", OptionCategory::Mode, &agent, &[
                (&agent, "Agent"),
                (&plan, "Plan"),
                (&autopilot, "Autopilot"),
            ]),
            select("model", "Model", OptionCategory::Model, "auto", &[("auto", "Auto")]),
            select("allow_all", "Allow All", other("permissions"), "off", &[("on", "On"), ("off", "Off")]),
        ]
    }

    fn fast_toggle() -> SessionOption {
        SessionOption {
            id: "fast".into(),
            name: "Fast mode".into(),
            description: None,
            category: other("speed"),
            kind: OptionControl::Toggle { on: false },
            default: None,
            recommended: None,
        }
    }

    fn text(option: &str, text: &str) -> StartingOption {
        StartingOption {
            option: option.into(),
            value: StartingValue::Text { text: text.into() },
        }
    }

    fn flag(option: &str, on: bool) -> StartingOption {
        StartingOption {
            option: option.into(),
            value: StartingValue::Flag { on },
        }
    }

    fn choice_of(value: &str) -> OptionValue {
        OptionValue::Choice { value: value.into() }
    }

    #[test]
    fn a_category_word_names_the_option_of_that_category_whatever_its_id() {
        assert_eq!(resolve(&claude(), &text("thought_level", "high")), Ok(("effort".into(), choice_of("high"))));
        assert_eq!(
            resolve(&codex(), &text("Thought_Level", "high")),
            Ok(("reasoning_effort".into(), choice_of("high")))
        );
        assert_eq!(resolve(&codex(), &text("mode", "read-only")), Ok(("mode".into(), choice_of("read-only"))));
    }

    #[test]
    fn an_id_then_a_name_names_an_option() {
        assert_eq!(resolve(&claude(), &text("effort", "max")), Ok(("effort".into(), choice_of("max"))));
        assert_eq!(
            resolve(&codex(), &text("collaboration_mode", "plan")),
            Ok(("collaboration_mode".into(), choice_of("plan")))
        );
        assert_eq!(resolve(&claude(), &text("fast MODE", "on")), Ok(("fast".into(), choice_of("on"))));
    }

    #[test]
    fn a_value_matches_a_choice_by_value_then_by_name_then_by_value_ignoring_case() {
        // Copilot's modes are valued by URL: only the name reaches them.
        let plan = "https://agentclientprotocol.com/protocol/session-modes#plan";
        assert_eq!(resolve(&copilot(), &text("mode", "plan")), Ok(("mode".into(), choice_of(plan))));
        assert_eq!(resolve(&claude(), &text("model", "sonnet")), Ok(("model".into(), choice_of("sonnet"))));
        assert_eq!(resolve(&claude(), &text("mode", "Plan")), Ok(("mode".into(), choice_of("plan"))));
        // A name wins over a value ignoring case: Claude's "Manual" is
        // valued `default`.
        assert_eq!(resolve(&claude(), &text("mode", "manual")), Ok(("mode".into(), choice_of("default"))));
        assert_eq!(
            resolve(&claude(), &text("mode", "ACCEPTEDITS")),
            Ok(("mode".into(), choice_of("acceptEdits")))
        );
        assert_eq!(
            resolve(&codex(), &text("model", "GPT-5.6-TERRA")),
            Ok(("model".into(), choice_of("gpt-5.6-terra")))
        );
    }

    #[test]
    fn on_and_off_reach_an_on_off_select_and_a_toggle() {
        assert_eq!(resolve(&claude(), &flag("fast", true)), Ok(("fast".into(), choice_of("on"))));
        assert_eq!(resolve(&copilot(), &flag("allow_all", false)), Ok(("allow_all".into(), choice_of("off"))));
        let options = vec![fast_toggle()];
        assert_eq!(resolve(&options, &flag("fast", true)), Ok(("fast".into(), OptionValue::Toggle { on: true })));
        assert_eq!(
            resolve(&options, &text("Fast mode", "ON")),
            Ok(("fast".into(), OptionValue::Toggle { on: true }))
        );
        assert_eq!(
            resolve(&options, &text("fast", "false")),
            Ok(("fast".into(), OptionValue::Toggle { on: false }))
        );
    }

    #[test]
    fn misses_say_what_wasnt_found() {
        let missing = resolve(&claude(), &text("speed", "fast")).unwrap_err();
        assert_eq!(missing, Unmatched::NoOption { key: "speed".into() });
        assert_eq!(missing.to_string(), "the starting option \"speed\" isn't one the agent offers");
        let no_choice = resolve(&claude(), &text("model", "gpt")).unwrap_err();
        assert_eq!(
            no_choice.to_string(),
            "the starting value \"gpt\" for Model isn't one the agent offers"
        );
        // An on/off value for a select of other choices, a word for a
        // toggle.
        assert!(matches!(resolve(&claude(), &flag("model", true)), Err(Unmatched::NoChoice { .. })));
        assert!(matches!(resolve(&[fast_toggle()], &text("fast", "maybe")), Err(Unmatched::NoChoice { .. })));
        // A key with a control character is cleaned in the notice.
        let key = resolve(&claude(), &text("bad\u{1b}key", "x")).unwrap_err().to_string();
        assert!(!key.contains('\u{1b}'), "{key:?}");
        // A category word with no option of that category, nor that id or
        // name, misses too.
        assert!(matches!(
            resolve(&copilot(), &text("thought_level", "high")),
            Err(Unmatched::NoOption { .. })
        ));
    }

    #[test]
    fn the_current_value_is_told_apart() {
        assert!(current(&claude(), "model", &choice_of("opus")));
        assert!(!current(&claude(), "model", &choice_of("sonnet")));
        assert!(current(&[fast_toggle()], "fast", &OptionValue::Toggle { on: false }));
        assert!(!current(&claude(), "nope", &choice_of("opus")));
    }

    #[test]
    fn a_model_value_goes_first_then_the_rest_in_order() {
        let left = vec![text("mode", "plan"), text("effort", "high"), text("model", "sonnet")];
        assert_eq!(next_starting(&claude(), &left), Some(2));
        let left = vec![text("mode", "plan"), text("effort", "high")];
        assert_eq!(next_starting(&claude(), &left), Some(0));
        // A key that names the model by its id or name counts too.
        let left = vec![text("mode", "plan"), text("Model", "sonnet")];
        assert_eq!(next_starting(&claude(), &left), Some(1));
        // One naming no option is taken in turn, to be said.
        let left = vec![text("speed", "fast"), text("mode", "plan")];
        assert_eq!(next_starting(&claude(), &left), Some(0));
        assert_eq!(next_starting(&claude(), &[]), None);
    }
}

/// The start sequence with starting values (decision 12), through the
/// reducer's harness.
#[cfg(test)]
mod applying {
    use brindle_remote_protocol::serde_json::json;
    use brindle_remote_protocol::client::StartingValue;
    use brindle_transcript::{AgentState, Continuation, Event, OptionControl, Slot, StartStage};

    use super::super::harness::*;
    use super::super::*;

    fn text(option: &str, text: &str) -> StartingOption {
        StartingOption {
            option: option.into(),
            value: StartingValue::Text { text: text.into() },
        }
    }

    fn flag(option: &str, on: bool) -> StartingOption {
        StartingOption {
            option: option.into(),
            value: StartingValue::Flag { on },
        }
    }

    /// v1's modes in `mode`, Default and Plan.
    fn modes_in(mode: &str) -> Value {
        json!({"currentModeId": mode, "availableModes": [
            {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]})
    }

    /// A model select at `model` (Opus, Sonnet) and, unless `None`, a
    /// `fast` toggle.
    fn config(model: &str, fast: Option<bool>) -> Value {
        let mut options = vec![json!({"id": "model", "name": "Model", "category": "model",
            "type": "select", "currentValue": model,
            "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]})];
        if let Some(fast) = fast {
            options.push(json!({"id": "fast", "name": "Fast mode", "category": "speed",
                "type": "boolean", "currentValue": fast}));
        }
        Value::Array(options)
    }

    fn offering(session: &str) -> Value {
        json!({"sessionId": session, "modes": modes_in("default"), "configOptions": config("opus", Some(false))})
    }

    /// Initialized offering both continues, with `values` to set; its
    /// `session/new` (id 2) not yet answered.
    fn creating(values: Vec<StartingOption>) -> Agent {
        let mut agent = Agent::new();
        agent.s = AgentSession::new("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix).with_starting(values);
        agent.step(Input::Spawned);
        agent.feed(&initialized(1, both()));
        agent
    }

    fn current(agent: &Agent, id: &str) -> String {
        let option = agent.s.transcript.options().iter().find(|option| option.id == id).expect("an option");
        match &option.kind {
            OptionControl::Select { current, .. } => current.clone(),
            OptionControl::Toggle { on } => on.to_string(),
        }
    }

    fn applying(agent: &Agent) -> bool {
        matches!(agent.s.phase(), Phase::Applying { .. })
    }

    fn ready(agent: &Agent) -> bool {
        matches!(agent.agent_state(), AgentState::Ready { .. })
    }

    #[test]
    fn values_are_set_one_at_a_time_the_model_first_before_the_agent_is_ready() {
        let mut agent = creating(vec![text("mode", "plan"), text("model", "Sonnet"), flag("fast", true)]);
        let out = agent.feed(&result(2, offering("s1")));
        // The conversation and the options, but not ready.
        assert_eq!(shape(&out.events), ["conversation", "options 3", "agent starting"]);
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
        assert!(applying(&agent));
        assert_eq!(*agent.agent_state(), AgentState::starting_in(StartStage::Applying));
        let set = agent.last("session/set_config_option");
        assert_eq!((set["id"].clone(), set["params"]["configId"].clone()), (json!(3), json!("model")));
        assert_eq!(set["params"]["value"], json!("sonnet"));
        // A prompt is queued meanwhile (`agents-fast-start`), a client's set
        // isn't taken.
        assert_eq!(agent.prompt("hi").reply, Some(Ok(())));
        assert_eq!(agent.cmd(Command::Unqueue).reply, Some(Ok(())), "this test sends its own prompt");
        let set = Command::SetOption {
            option: "model".into(),
            value: OptionValue::Choice { value: "opus".into() },
        };
        assert_eq!(agent.cmd(set).reply, Some(Err(Refused::NotReady)));

        // The model's answer, then the mode, from the session modes.
        agent.feed(&result(3, json!({"configOptions": config("sonnet", Some(false))})));
        assert_eq!(current(&agent, "model"), "sonnet");
        assert_eq!(agent.last("session/set_mode")["params"]["modeId"], json!("plan"));
        let out = agent.feed(&result(4, json!({})));
        assert_eq!(current(&agent, "mode"), "plan");
        assert!(agent.notices().contains(&"Mode: Plan".to_owned()), "{:?}", agent.notices());
        assert!(!out.events.iter().any(|event| matches!(event, Event::Agent { .. })));

        // Then the toggle, whose answer makes the agent ready.
        let set = agent.last("session/set_config_option");
        assert_eq!(set["id"], json!(5));
        assert_eq!(set["params"]["configId"], json!("fast"));
        let out = agent.feed(&result(5, json!({"configOptions": config("sonnet", Some(true))})));
        assert_eq!(current(&agent, "fast"), "true");
        assert!(ready(&agent));
        assert_eq!(out.checkpoint, Some(Moment::Started));
        assert!(agent.s.starting.is_empty());
        assert_eq!(
            agent.sent_methods(),
            ["initialize", "session/new", "session/set_config_option", "session/set_mode", "session/set_config_option"]
        );
        assert_eq!(agent.turn("hi"), 6);
    }

    /// OpenSpec change `agents-fast-start`, decisions 2 and 3: a prompt
    /// queued while the agent starts goes out after the last starting
    /// value's answer, and the states go launching, opening, applying,
    /// ready.
    #[test]
    fn a_prompt_queued_at_the_start_goes_after_the_last_starting_value() {
        let mut agent = Agent::new();
        agent.s = AgentSession::new("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix)
            .with_starting(vec![text("mode", "plan"), text("model", "Sonnet")]);
        agent.step(Input::Spawned);
        assert_eq!(agent.prompt("early").reply, Some(Ok(())));
        assert_eq!(*agent.agent_state(), AgentState::starting());
        agent.feed(&initialized(1, both()));
        assert_eq!(*agent.agent_state(), AgentState::starting_in(StartStage::Opening));
        agent.feed(&result(2, offering("s1")));
        assert_eq!(*agent.agent_state(), AgentState::starting_in(StartStage::Applying));
        assert!(!agent.sent_methods().contains(&"session/prompt"), "{:?}", agent.sent_methods());
        agent.feed(&result(3, json!({"configOptions": config("sonnet", Some(false))})));
        assert!(!agent.sent_methods().contains(&"session/prompt"));
        let out = agent.feed(&result(4, json!({})));
        assert!(ready(&agent));
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
        assert_eq!(*agent.slot(), Slot::Empty);
        assert_eq!(agent.sent_methods().last(), Some(&"session/prompt"));
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], "early");
        let prompts = agent.sent_methods().iter().filter(|method| **method == "session/prompt").count();
        assert_eq!(prompts, 1, "sent once");
    }

    #[test]
    fn values_that_cant_be_set_are_notices_and_the_agent_becomes_ready() {
        let mut agent = creating(vec![text("model", "gpt"), text("speed", "fast"), text("mode", "plan")]);
        agent.feed(&result(2, offering("s1")));
        // The model's value and `speed` are said; the mode is asked for.
        assert_eq!(
            agent.notices(),
            [
                "the starting value \"gpt\" for Model isn't one the agent offers",
                "the starting option \"speed\" isn't one the agent offers",
            ]
        );
        assert_eq!(agent.last("session/set_mode")["params"]["modeId"], json!("plan"));
        agent.feed(&error(3, -32602, "not now"));
        assert_eq!(current(&agent, "mode"), "default");
        assert_eq!(agent.notices().last().map(String::as_str), Some("the agent didn't change Mode to Plan: not now"));
        assert!(ready(&agent));
        assert_eq!(agent.sent_methods(), ["initialize", "session/new", "session/set_mode"]);
    }

    /// `agents-bounds-no-silent-loss` task 2.1: a starting value's answer
    /// too long or unreadable is a notice, and the next is set.
    #[test]
    fn a_starting_value_answer_too_long_or_unreadable_is_a_notice_and_the_next_goes() {
        let mut agent = creating(vec![text("mode", "plan"), text("model", "sonnet")]);
        agent.feed(&result(2, offering("s1")));
        assert_eq!(agent.last("session/set_config_option")["params"]["value"], json!("sonnet"));
        agent.small_lines();
        agent.feed(&long_answer(3));
        assert_eq!(
            agent.notices().last().cloned(),
            Some(format!("the agent didn't change Model to Sonnet: its answer {}", long_cause(3)))
        );
        assert_eq!(agent.last("session/set_mode")["params"]["modeId"], json!("plan"));
        agent.feed(&bad_answer(4));
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("the agent didn't change Mode to Plan: its answer isn't one Brindle can read")
        );
        assert!(ready(&agent));
    }

    #[test]
    fn a_value_already_current_sends_nothing() {
        let mut agent = creating(vec![text("mode", "Default"), text("model", "opus"), flag("fast", false)]);
        let out = agent.feed(&result(2, offering("s1")));
        assert_eq!(shape(&out.events), ["conversation", "options 3", "agent ready"]);
        assert_eq!(agent.sent_methods(), ["initialize", "session/new"]);
        assert!(agent.notices().is_empty());
    }

    #[test]
    fn each_value_matches_the_options_the_last_answer_left() {
        // Claude drops `fast` for some models.
        let mut agent = creating(vec![flag("fast", true), text("model", "sonnet")]);
        agent.feed(&result(2, offering("s1")));
        assert_eq!(agent.last("session/set_config_option")["params"]["configId"], json!("model"));
        agent.feed(&result(3, json!({"configOptions": config("sonnet", None)})));
        assert_eq!(agent.notices(), ["the starting option \"fast\" isn't one the agent offers"]);
        assert!(ready(&agent));
    }

    #[test]
    fn a_continue_spends_the_values_unset() {
        let mut agent = Agent::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::Resume), "0.3.0".into(), PathStyle::Posix)
            .with_starting(vec![text("mode", "plan")]);
        agent.step(Input::Spawned);
        agent.feed(&initialized(1, resume_only()));
        assert_eq!(agent.last("session/resume")["id"], json!(2));
        agent.feed(&result(2, json!({"modes": modes_in("default")})));
        assert!(ready(&agent));
        assert!(agent.s.starting.is_empty());
        assert_eq!(agent.sent_methods(), ["initialize", "session/resume"]);
    }

    #[test]
    fn a_login_before_session_new_keeps_the_values_for_after_it() {
        let mut agent = Agent::needing_login();
        agent.s.starting = vec![text("mode", "plan")];
        agent.login("oauth-personal");
        agent.feed(&result(3, json!({})));
        assert_eq!(agent.last("session/new")["id"], json!(4));
        agent.feed(&result(4, offering("s1")));
        assert!(applying(&agent));
        assert_eq!(agent.last("session/set_mode")["id"], json!(5));
        agent.feed(&result(5, json!({})));
        assert!(ready(&agent));
    }

    #[test]
    fn a_choosing_sessions_new_conversation_sets_them() {
        let mut agent = Agent::new();
        agent.s = AgentSession::choosing("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix).with_starting(vec![text("mode", "plan")]);
        agent.step(Input::Spawned);
        agent.feed(&initialized(1, listing_offered()));
        agent.choose(None);
        agent.feed(&result(2, offering("s1")));
        assert!(applying(&agent));
        assert_eq!(agent.last("session/set_mode")["params"]["modeId"], json!("plan"));
    }

    #[test]
    fn output_lost_while_applying_says_so_and_sets_the_next() {
        let mut agent = creating(vec![text("model", "sonnet"), text("mode", "plan")]);
        agent.feed(&result(2, offering("s1")));
        agent.step(Input::OutputLost);
        assert!(
            agent.notices().contains(
                &"the agent didn't change Model to Sonnet: its answer was lost while the terminal server restarted"
                    .to_owned()
            ),
            "{:?}",
            agent.notices()
        );
        assert_eq!(agent.last("session/set_mode")["id"], json!(4));
        // The lost answer, should it come, answers nothing.
        agent.feed(&result(3, json!({"configOptions": config("sonnet", Some(false))})));
        assert_eq!(current(&agent, "model"), "opus");
        agent.feed(&result(4, json!({})));
        assert!(ready(&agent));
    }

    #[test]
    fn an_exit_while_applying_ends_it_with_nothing_out() {
        let mut agent = creating(vec![text("model", "sonnet")]);
        agent.feed(&result(2, offering("s1")));
        agent.exit();
        assert_eq!(*agent.s.phase(), Phase::Exited);
        assert!(agent.s.transcript.options().is_empty());
        assert!(agent.s.rpc.outgoing().is_empty());
        assert!(matches!(agent.agent_state(), AgentState::Exited { .. }));
    }
}
