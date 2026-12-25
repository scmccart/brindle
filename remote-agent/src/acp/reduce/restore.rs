//! A conversation's kept option values, set back when the conversation is
//! continued (OpenSpec change `agents-option-restore`, design decisions 3
//! to 9): which values a conversation keeps, which kept value is set back
//! next, whether a kept value can be, and the notices. The start sequence
//! (`lifecycle.rs`) sets them back one at a time through
//! [`Phase::Applying`], before the agent is ready.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::fmt;

use brindle_remote_protocol::client::{MAX_KEPT_NAME, MAX_STARTING_OPTIONS, MAX_STARTING_TEXT, OptionValue};
use brindle_remote_protocol::serde_json::{self, Value, json};
use brindle_transcript::{AgentState, NoticeLevel, NoticeWeight, OptionCategory, OptionControl, SessionOption, StartStage};

use super::lifecycle::{Applied, Greeting, Phase};
use super::options::{Compare, default_met};
use super::{Moment, Step};

/// An option's value as last in effect in the conversation (decision 5):
/// the option's id and name, its value, and that value's name (a select's
/// choice name, else `on` or `off`). The protocol's [`KeptOption`], so the
/// values a client brings to a continue (OpenSpec change
/// `agents-option-restore-fresh`, decision 2), the checkpoint's and the
/// session's are one shape.
///
/// [`KeptOption`]: brindle_remote_protocol::client::KeptOption
pub use brindle_remote_protocol::client::KeptOption as KeptValue;

/// The checkpoint's form of a kept value: `{ "id", "name", "value",
/// "shown" }`.
pub fn kept_to_value(kept: &KeptValue) -> Value {
    json!({ "id": kept.id, "name": kept.name, "value": kept.value, "shown": kept.shown })
}

/// Read back from [`kept_to_value`]'s form; `None` for anything else.
pub fn kept_from_value(value: &Value) -> Option<KeptValue> {
    let text = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_owned);
    Some(KeptValue {
        id: text("id")?,
        name: text("name")?,
        value: serde_json::from_value(value.get("value")?.clone()).ok()?,
        shown: text("shown")?,
    })
}

/// Why values a client brought to a continue are refused
/// (`agents-option-restore-fresh`, decision 7), as the error's text; `None`
/// when they keep the protocol's bounds: at most [`MAX_STARTING_OPTIONS`],
/// each id not empty, ids and values at most [`MAX_STARTING_TEXT`] bytes,
/// names at most [`MAX_KEPT_NAME`], and no control character in any.
pub fn brought_refusal(kept: &[KeptValue]) -> Option<&'static str> {
    if kept.len() > MAX_STARTING_OPTIONS {
        return Some("a conversation brings at most 32 values");
    }
    let value_len = |kept: &KeptValue| match &kept.value {
        OptionValue::Choice { value } => value.len(),
        OptionValue::Toggle { .. } => 0,
    };
    let texts = || {
        kept.iter().flat_map(|kept| {
            let value = match &kept.value {
                OptionValue::Choice { value } => Some(value.as_str()),
                OptionValue::Toggle { .. } => None,
            };
            [kept.id.as_str(), kept.name.as_str(), kept.shown.as_str()].into_iter().chain(value)
        })
    };
    if kept.iter().any(|kept| kept.id.is_empty()) {
        Some("a brought value needs an option id")
    } else if kept.iter().any(|kept| kept.id.len() > MAX_STARTING_TEXT || value_len(kept) > MAX_STARTING_TEXT) {
        Some("a brought value's option id or value is over 1 KiB")
    } else if kept.iter().any(|kept| kept.name.len() > MAX_KEPT_NAME || kept.shown.len() > MAX_KEPT_NAME) {
        Some("a brought value's name is over 256 bytes")
    } else if texts().any(|text| text.chars().any(char::is_control)) {
        Some("a brought value holds a control character")
    } else {
        None
    }
}

/// Why a kept value can't be set back: its text is the notice the log gets
/// (decision 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Unkept {
    /// The agent no longer offers an option with the kept id.
    NoOption { name: String, shown: String },
    /// The option no longer offers the kept choice (or is of another kind).
    NoChoice { name: String, shown: String },
}

impl fmt::Display for Unkept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, shown, what) = match self {
            Self::NoOption { name, shown } => (name, shown, "option"),
            Self::NoChoice { name, shown } => (name, shown, "choice"),
        };
        write!(
            f,
            "the conversation's {name} was {shown}, but the agent no longer offers that {what}"
        )
    }
}

/// The notice for a kept value set back (decision 8).
pub(super) fn set_back(name: &str, shown: &str) -> String {
    format!("the agent didn't keep the conversation's {name}; it was set back to {shown}")
}

/// The notice for a value a client brought set back
/// (`agents-option-restore-fresh`, decision 4): true whether or not the
/// agent kept a newer one.
pub(super) fn brought_back(name: &str, shown: &str) -> String {
    format!("the conversation's {name} was set back to {shown}, as Brindle last had it")
}

/// The values `options` leave in effect (decision 5), in their order: each
/// select's current choice and each toggle's state. A select whose current
/// value is none of its choices (Copilot's transient `""`) keeps the
/// value `earlier` had for it, if any.
pub(super) fn kept_values(options: &[SessionOption], earlier: &[KeptValue]) -> Vec<KeptValue> {
    options
        .iter()
        .filter_map(|option| match &option.kind {
            OptionControl::Select { current, choices } => {
                match choices.iter().find(|choice| choice.value == *current) {
                    Some(choice) => Some(KeptValue {
                        id: option.id.clone(),
                        name: option.name.clone(),
                        value: OptionValue::Choice {
                            value: current.clone(),
                        },
                        shown: choice.name.clone(),
                    }),
                    None => earlier.iter().find(|kept| kept.id == option.id).cloned(),
                }
            }
            OptionControl::Toggle { on } => Some(KeptValue {
                id: option.id.clone(),
                name: option.name.clone(),
                value: OptionValue::Toggle { on: *on },
                shown: if *on { "on" } else { "off" }.to_owned(),
            }),
        })
        .collect()
}

/// Whether the kept value is `options`' current one (`Ok(true)`), can be
/// set back (`Ok(false)`), or why it can't (decision 7: by id and exact
/// value).
pub(super) fn resolve_kept(options: &[SessionOption], kept: &KeptValue) -> Result<bool, Unkept> {
    let Some(option) = options.iter().find(|option| option.id == kept.id) else {
        return Err(Unkept::NoOption {
            name: kept.name.clone(),
            shown: kept.shown.clone(),
        });
    };
    let no_choice = || Unkept::NoChoice {
        name: kept.name.clone(),
        shown: kept.shown.clone(),
    };
    match (&option.kind, &kept.value) {
        (OptionControl::Select { current, choices }, OptionValue::Choice { value }) => {
            if choices.iter().any(|choice| choice.value == *value) {
                Ok(current == value)
            } else if default_met(option, &kept.value) {
                // The agent dropped its `default` row for a recommendation
                // (`agents-air-extensions`, decision 4): already met.
                Ok(true)
            } else {
                Err(no_choice())
            }
        }
        (OptionControl::Toggle { on }, OptionValue::Toggle { on: wanted }) => Ok(on == wanted),
        (OptionControl::Select { .. }, OptionValue::Toggle { .. })
        | (OptionControl::Toggle { .. }, OptionValue::Choice { .. }) => Err(no_choice()),
    }
}

/// Which of the kept values `left` is set back next (decision 7): the
/// first whose option, as `options` hold it now, is a model option, else
/// the first. `None` with none left.
pub(super) fn next_restoring(options: &[SessionOption], left: &[KeptValue]) -> Option<usize> {
    if left.is_empty() {
        return None;
    }
    let model = left.iter().position(|kept| {
        options
            .iter()
            .any(|option| option.id == kept.id && option.category == OptionCategory::Model)
    });
    Some(model.unwrap_or(0))
}

impl Step<'_> {
    /// Whether a continue answered in ACP session `session` sets values
    /// back (decision 6): the transcript's conversation is that one, or a
    /// client brought that one's values to this session
    /// (`agents-option-restore-fresh`, decision 4), and it kept values.
    pub(super) fn restores(&self, session: &str) -> bool {
        !self.s.kept.is_empty()
            && (self.s.brought.as_deref() == Some(session)
                || self
                    .s
                    .transcript
                    .conversation()
                    .is_some_and(|conversation| conversation.id == session))
    }

    /// Sets back the next of the kept values not yet set back, in
    /// conversation `session` (decision 11): each that can't be is a
    /// notice and the next is tried, one already current sends nothing;
    /// the first that is sent puts the session in [`Phase::Applying`],
    /// checkpointed first. With none left, [`Self::restored`].
    pub(super) fn apply_restoring(&mut self, session: String, greeting: Greeting) {
        self.apply_values(session, greeting, Applied::Restoring);
    }

    /// [`Self::apply_restoring`] for `applied`'s values: a continue's kept
    /// ones, or a clear's carried ones (OpenSpec change
    /// `agents-clear-rename`), which end by [`Self::carried`].
    pub(super) fn apply_values(&mut self, session: String, greeting: Greeting, applied: Applied) {
        while let Some(at) = next_restoring(self.s.transcript.options(), &self.s.restoring) {
            let kept = self.s.restoring.remove(at);
            match resolve_kept(self.s.transcript.options(), &kept) {
                Ok(true) => continue,
                Ok(false) => {}
                Err(why) => {
                    self.notice(NoticeLevel::Warning, NoticeWeight::Normal, why.to_string());
                    continue;
                }
            }
            // Every held option has its key (`bounded_options`).
            let Some(key) = self.s.keys.get(&kept.id).cloned() else {
                let why = Unkept::NoOption {
                    name: kept.name,
                    shown: kept.shown,
                };
                self.notice(NoticeLevel::Warning, NoticeWeight::Normal, why.to_string());
                continue;
            };
            let line = self.s.rpc.starting(&session, &key, &kept.value);
            if !matches!(self.s.phase, Phase::Applying { .. }) {
                self.agent(AgentState::starting_in(StartStage::Applying));
            }
            self.s.phase = Phase::Applying {
                session,
                greeting,
                option: kept.id,
                value: kept.value,
                applied,
            };
            self.out.stdin.extend(line);
            self.mark(Moment::BeforeRequest);
            return;
        }
        match applied {
            Applied::Clearing { close } => self.carried(session, greeting, close),
            Applied::Starting | Applied::Restoring => self.restored(session, greeting),
        }
    }

    /// The answer to a kept value set back made option `id` `value`: said
    /// (decision 8).
    pub(super) fn said_set_back(&mut self, id: &str, value: &OptionValue) {
        let Some(option) = self.s.transcript.options().iter().find(|option| option.id == id) else {
            return;
        };
        let shown = match (&option.kind, value) {
            (OptionControl::Select { current, choices }, OptionValue::Choice { value }) if current == value => {
                choices
                    .iter()
                    .find(|choice| choice.value == *value)
                    .map(|choice| choice.name.clone())
            }
            (OptionControl::Toggle { on }, OptionValue::Toggle { on: wanted }) if on == wanted => {
                Some(if *on { "on" } else { "off" }.to_owned())
            }
            (OptionControl::Select { .. } | OptionControl::Toggle { .. }, _) => None,
        };
        if let Some(shown) = shown {
            let text = match self.s.brought {
                Some(_) => brought_back(&option.name, &shown),
                None => set_back(&option.name, &shown),
            };
            self.notice(NoticeLevel::Info, NoticeWeight::Normal, text);
        }
    }

    /// Every kept value is set back or said (decision 9): the options are
    /// held again comparing modes with the ones last in effect, so a mode
    /// that couldn't be set back is noticed and the values are kept; then
    /// the agent is ready.
    pub(super) fn restored(&mut self, session: String, greeting: Greeting) {
        let options = self.s.transcript.options().to_vec();
        let keys = self.s.keys.clone();
        self.replace_options(options, keys, Compare::Kept);
        self.become_ready(session, greeting);
    }
}

#[cfg(test)]
mod tests {
    use brindle_transcript::OptionChoice;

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

    fn toggle(id: &str, name: &str, on: bool) -> SessionOption {
        SessionOption {
            id: id.into(),
            name: name.into(),
            description: None,
            category: OptionCategory::Other { name: "speed".into() },
            kind: OptionControl::Toggle { on },
            default: None,
            recommended: None,
        }
    }

    fn mode(current: &str) -> SessionOption {
        select("mode", "Mode", OptionCategory::Mode, current, &[("default", "Default"), ("plan", "Plan")])
    }

    fn model(current: &str) -> SessionOption {
        select("model", "Model", OptionCategory::Model, current, &[("opus", "Opus"), ("sonnet", "Sonnet")])
    }

    fn choice(id: &str, name: &str, value: &str, shown: &str) -> KeptValue {
        KeptValue {
            id: id.into(),
            name: name.into(),
            value: OptionValue::Choice { value: value.into() },
            shown: shown.into(),
        }
    }

    #[test]
    fn each_option_keeps_its_current_value_with_its_names() {
        let kept = kept_values(&[mode("plan"), model("sonnet"), toggle("fast", "Fast mode", true)], &[]);
        assert_eq!(
            kept,
            [
                choice("mode", "Mode", "plan", "Plan"),
                choice("model", "Model", "sonnet", "Sonnet"),
                KeptValue {
                    id: "fast".into(),
                    name: "Fast mode".into(),
                    value: OptionValue::Toggle { on: true },
                    shown: "on".into(),
                },
            ]
        );
    }

    #[test]
    fn a_value_that_is_none_of_the_choices_keeps_the_earlier_one() {
        // Copilot's transient empty mode.
        let earlier = kept_values(&[mode("plan"), model("opus")], &[]);
        let kept = kept_values(&[mode(""), model("sonnet")], &earlier);
        assert_eq!(kept, [choice("mode", "Mode", "plan", "Plan"), choice("model", "Model", "sonnet", "Sonnet")]);
        // With nothing earlier, nothing is kept for it.
        assert_eq!(kept_values(&[mode("")], &[]), []);
        // An option gone from the list is gone from the kept values.
        assert_eq!(kept_values(&[model("opus")], &earlier), [choice("model", "Model", "opus", "Opus")]);
    }

    #[test]
    fn a_kept_value_is_current_settable_or_said() {
        let options = [mode("default"), model("sonnet"), toggle("fast", "Fast mode", false)];
        assert_eq!(resolve_kept(&options, &choice("model", "Model", "sonnet", "Sonnet")), Ok(true));
        assert_eq!(resolve_kept(&options, &choice("mode", "Mode", "plan", "Plan")), Ok(false));
        let on = KeptValue {
            id: "fast".into(),
            name: "Fast mode".into(),
            value: OptionValue::Toggle { on: true },
            shown: "on".into(),
        };
        assert_eq!(resolve_kept(&options, &on), Ok(false));

        let gone = resolve_kept(&options, &choice("effort", "Effort", "high", "High")).unwrap_err();
        assert_eq!(gone.to_string(), "the conversation's Effort was High, but the agent no longer offers that option");
        let unlisted = resolve_kept(&options, &choice("model", "Model", "haiku", "Haiku")).unwrap_err();
        assert_eq!(
            unlisted.to_string(),
            "the conversation's Model was Haiku, but the agent no longer offers that choice"
        );
        // An option of another kind now.
        let fast_select = [select("fast", "Fast mode", OptionCategory::Other { name: "speed".into() }, "off", &[
            ("off", "Off"),
            ("on", "On"),
        ])];
        assert!(matches!(resolve_kept(&fast_select, &on), Err(Unkept::NoChoice { .. })));
    }

    #[test]
    fn the_model_is_set_back_first_then_the_conversations_order() {
        let options = [mode("default"), model("opus")];
        let left = [choice("mode", "Mode", "plan", "Plan"), choice("model", "Model", "sonnet", "Sonnet")];
        assert_eq!(next_restoring(&options, &left), Some(1));
        assert_eq!(next_restoring(&options, &left[..1]), Some(0));
        assert_eq!(next_restoring(&options, &[]), None);
        // A kept model whose option is gone isn't first.
        assert_eq!(next_restoring(&[mode("default")], &left), Some(0));
    }

    #[test]
    fn the_set_back_notice_names_the_option_and_value() {
        assert_eq!(set_back("Model", "Sonnet"), "the agent didn't keep the conversation's Model; it was set back to Sonnet");
    }

    #[test]
    fn a_kept_value_reads_back_from_its_checkpoint_form() {
        let kept = choice("model", "Model", "sonnet", "Sonnet");
        assert_eq!(kept_from_value(&kept_to_value(&kept)), Some(kept.clone()));
        assert_eq!(
            kept_to_value(&kept),
            json!({"id": "model", "name": "Model", "value": {"kind": "choice", "value": "sonnet"}, "shown": "Sonnet"})
        );
        // The wire's form is the checkpoint's.
        assert_eq!(serde_json::to_value(&kept).unwrap(), kept_to_value(&kept));
        assert_eq!(kept_from_value(&json!({"id": "model"})), None);
        assert_eq!(kept_from_value(&json!("model")), None);
    }

    #[test]
    fn the_brought_back_notice_says_whose_value_it_is() {
        assert_eq!(brought_back("Model", "Sonnet"), "the conversation's Model was set back to Sonnet, as Brindle last had it");
    }

    /// `agents-option-restore-fresh` decision 7: the protocol's bounds.
    #[test]
    fn brought_values_keep_the_protocols_bounds() {
        let on = |id: &str| KeptValue {
            id: id.into(),
            name: "Fast mode".into(),
            value: OptionValue::Toggle { on: true },
            shown: "on".into(),
        };
        let at_limits = [
            choice(&"m".repeat(MAX_STARTING_TEXT), &"M".repeat(MAX_KEPT_NAME), &"v".repeat(MAX_STARTING_TEXT), &"S".repeat(MAX_KEPT_NAME)),
            on("fast"),
            choice("model", "Modèle", "sonnet", "Sonnet"),
        ];
        assert_eq!(brought_refusal(&at_limits), None);
        assert_eq!(brought_refusal(&[]), None);
        let many: Vec<KeptValue> = (0..=MAX_STARTING_OPTIONS).map(|n| on(&format!("o{n}"))).collect();
        assert_eq!(brought_refusal(&many[1..]), None);
        let long = "x".repeat(MAX_STARTING_TEXT + 1);
        let long_name = "x".repeat(MAX_KEPT_NAME + 1);
        let cases = [
            (many, "a conversation brings at most 32 values"),
            (vec![on("")], "a brought value needs an option id"),
            (vec![choice(&long, "Model", "sonnet", "Sonnet")], "a brought value's option id or value is over 1 KiB"),
            (vec![choice("model", "Model", &long, "Sonnet")], "a brought value's option id or value is over 1 KiB"),
            (vec![choice("model", &long_name, "sonnet", "Sonnet")], "a brought value's name is over 256 bytes"),
            (vec![choice("model", "Model", "sonnet", &long_name)], "a brought value's name is over 256 bytes"),
            (vec![choice("mo\ndel", "Model", "sonnet", "Sonnet")], "a brought value holds a control character"),
            (vec![choice("model", "Mo\u{1b}del", "sonnet", "Sonnet")], "a brought value holds a control character"),
            (vec![choice("model", "Model", "son\u{7f}net", "Sonnet")], "a brought value holds a control character"),
            (vec![choice("model", "Model", "sonnet", "Son\tnet")], "a brought value holds a control character"),
        ];
        for (kept, why) in cases {
            assert_eq!(brought_refusal(&kept), Some(why), "{kept:?}");
        }
    }
}

/// The restore step through the reducer (`agents-option-restore` tasks 2.2):
/// each scenario of the `agent-sessions` delta but the restarts, and the
/// three captured continues.
#[cfg(test)]
mod restoring {
    use brindle_remote_protocol::client::{StartingOption, StartingValue};
    use brindle_remote_protocol::serde_json::{self, Value, json};
    use brindle_transcript::{AgentState, AgentTurn, Continuation, HoldReason, OptionControl, StartStage};

    use super::super::harness::*;
    use super::super::*;
    use super::kept_to_value;

    /// v1's modes in `mode`, Default and Plan.
    fn modes_in(mode: &str) -> Value {
        json!({"currentModeId": mode, "availableModes": [
            {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]})
    }

    /// A model select at `model` (Opus, Sonnet) and a `fast` toggle off.
    fn config(model: &str) -> Value {
        json!([
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": model,
             "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]},
            {"id": "fast", "name": "Fast mode", "category": "speed", "type": "boolean", "currentValue": false}])
    }

    /// A start's answer in `mode` with the model at `model`.
    fn answer(mode: &str, model: &str) -> Value {
        json!({"modes": modes_in(mode), "configOptions": config(model)})
    }

    fn mode_update(mode: &str) -> String {
        update(json!({"sessionUpdate": "current_mode_update", "currentModeId": mode}))
    }

    fn config_update(options: Value) -> String {
        update(json!({"sessionUpdate": "config_option_update", "configOptions": options}))
    }

    /// Ready in `s1` offering `capabilities`, mode Default and Opus, then
    /// moved by the agent itself to Plan and `model`, one turn, then
    /// exited.
    fn exited_in(capabilities: Value, model: &str) -> Agent {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&initialized(1, capabilities));
        let mut start = answer("default", "opus");
        start["sessionId"] = json!("s1");
        agent.feed(&result(2, start));
        agent.feed(&mode_update("plan"));
        agent.feed(&config_update(config(model)));
        let id = agent.turn("first");
        agent.end(id, "end_turn");
        agent.exit();
        agent
    }

    /// Continues the exited `agent` with `AGENT_RESTART`, offering
    /// `capabilities`; gives the continue's id.
    fn continuing(agent: &mut Agent, capabilities: Value, method: &str) -> u64 {
        let id = agent.restart();
        agent.feed(&initialized(id, capabilities));
        agent.last(method)["id"].as_u64().expect("an id")
    }

    /// The sets sent from line `n` on, as `(option, value)`.
    fn sets_since(agent: &Agent, n: usize) -> Vec<(String, Value)> {
        agent
            .sent_since(n)
            .iter()
            .filter_map(|line| match line["method"].as_str()? {
                "session/set_config_option" => Some((
                    line["params"]["configId"].as_str()?.to_owned(),
                    line["params"]["value"].clone(),
                )),
                "session/set_mode" => Some(("mode".to_owned(), line["params"]["modeId"].clone())),
                _ => None,
            })
            .collect()
    }

    fn current(agent: &Agent, id: &str) -> String {
        let option = agent.s.transcript.options().iter().find(|option| option.id == id).expect("an option");
        match &option.kind {
            OptionControl::Select { current, .. } => current.clone(),
            OptionControl::Toggle { on } => on.to_string(),
        }
    }

    fn ready(agent: &Agent) -> bool {
        matches!(agent.agent_state(), AgentState::Ready { .. })
    }

    fn restoring(agent: &Agent) -> bool {
        matches!(agent.s.phase(), Phase::Applying { applied: Applied::Restoring, .. })
    }

    fn mode_notices(agent: &Agent) -> Vec<String> {
        agent.notices().into_iter().filter(|text| text.starts_with("Mode")).collect()
    }

    const SET_BACK_MODEL: &str = "the agent didn't keep the conversation's Model; it was set back to Sonnet";
    const SET_BACK_MODE: &str = "the agent didn't keep the conversation's Mode; it was set back to Plan";

    #[test]
    fn a_resume_that_forgets_the_model_and_mode_sets_both_back_model_first_before_ready() {
        let mut agent = exited_in(both(), "sonnet");
        assert_eq!(mode_notices(&agent), ["Mode: Plan"]);
        let sent = agent.sent.len();
        let resume = continuing(&mut agent, both(), "session/resume");
        let out = agent.feed(&result(resume, answer("default", "opus")));
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
        assert!(restoring(&agent));
        assert_eq!(*agent.agent_state(), AgentState::starting_in(StartStage::Applying));
        assert_eq!(sets_since(&agent, sent), [("model".to_owned(), json!("sonnet"))]);
        // A prompt is queued meanwhile (`agents-fast-start`), a client's
        // set isn't taken.
        assert_eq!(agent.prompt("hi").reply, Some(Ok(())));
        assert!(matches!(agent.slot(), Slot::Waiting { .. }));
        assert_eq!(agent.cmd(Command::Unqueue).reply, Some(Ok(())), "this test sends its own prompt");
        let set = Command::SetOption {
            option: "mode".into(),
            value: OptionValue::Choice { value: "default".into() },
        };
        assert_eq!(agent.cmd(set).reply, Some(Err(Refused::NotReady)));

        agent.feed(&result(resume + 1, json!({"configOptions": config("sonnet")})));
        assert_eq!(sets_since(&agent, sent)[1], ("mode".to_owned(), json!("plan")));
        assert!(!ready(&agent));
        let out = agent.feed(&result(resume + 2, json!({})));
        assert_eq!(out.checkpoint, Some(Moment::Started));
        assert!(ready(&agent));
        assert_eq!((current(&agent, "model"), current(&agent, "mode")), ("sonnet".into(), "plan".into()));
        assert_eq!(mode_notices(&agent), ["Mode: Plan"], "none for the mode set back");
        let notices = agent.notices();
        assert_eq!(notices[notices.len() - 2..], [SET_BACK_MODEL.to_owned(), SET_BACK_MODE.to_owned()]);
        assert!(agent.s.restoring.is_empty());
        assert_eq!(agent.turn("again"), resume + 3);
    }

    /// A turn of the agent's own, `state` its `turn` task's, as Claude's
    /// right after a resume.
    fn own_turn(state: &str) -> String {
        update(match state {
            "running" => json!({"sessionUpdate": "async_task_spawned", "asyncTaskId": "own", "name": "Claude is working",
                "taskType": "turn", "canStop": true}),
            state => json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": "own", "state": state}),
        })
    }

    /// Continued by resume, an option's set out that the agent may never
    /// answer, and its own turn running meanwhile; gives the set's id.
    fn restoring_with_an_own_turn() -> (Agent, u64) {
        let mut agent = exited_in(both(), "sonnet");
        let resume = continuing(&mut agent, both(), "session/resume");
        agent.feed(&result(resume, answer("plan", "opus")));
        assert!(restoring(&agent));
        agent.feed(&own_turn("running"));
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Running);
        (agent, resume + 1)
    }

    /// OpenSpec change `agents-stop-own-turn`, decision 3: the agent's own
    /// turn is stopped while the agent still starts, as once it is ready.
    #[test]
    fn a_stop_while_the_values_are_set_back_reaches_the_agents_own_turn() {
        let (mut agent, set) = restoring_with_an_own_turn();
        agent.prompt("next");
        let sent = agent.sent.len();
        agent.cmd(Command::Cancel);
        let lines = agent.sent_since(sent);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!((&lines[0]["method"], &lines[0]["params"]["sessionId"]), (&json!("session/cancel"), &json!("s1")));
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Stopping);
        assert_eq!(*agent.slot(), held("next", HoldReason::Cancelled));
        // A second one ends it, and the start goes on.
        agent.now += STOP_AGAIN_AFTER;
        agent.cmd(Command::Cancel);
        assert_eq!(agent.sent_since(sent).len(), 2);
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Idle);
        assert!(restoring(&agent));
        agent.feed(&result(set, json!({"configOptions": config("sonnet")})));
        assert!(ready(&agent));
        assert_eq!(*agent.slot(), held("next", HoldReason::Cancelled), "a held prompt stays held");
    }

    /// With no turn to stop, a stop leaves the start and its queued prompt.
    #[test]
    fn a_stop_while_the_agent_starts_with_no_turn_changes_nothing() {
        let mut agent = exited_in(both(), "sonnet");
        let resume = continuing(&mut agent, both(), "session/resume");
        agent.feed(&result(resume, answer("plan", "opus")));
        agent.prompt("next");
        let out = agent.cmd(Command::Cancel);
        assert!(out.stdin.is_empty() && out.events.is_empty());
        assert_eq!(*agent.slot(), waiting("next"));
    }

    /// Decision 4: a prompt queued during the start waits for the agent's
    /// own turn too. Sent beside it, that turn's end would count as the
    /// prompt's, and the zone read `Claude is working` for ever after.
    #[test]
    fn a_prompt_queued_during_the_start_waits_for_the_agents_own_turn() {
        let (mut agent, set) = restoring_with_an_own_turn();
        agent.prompt("next");
        let sent = agent.sent.len();
        agent.feed(&result(set, json!({"configOptions": config("sonnet")})));
        assert!(ready(&agent));
        assert_eq!(*agent.slot(), waiting("next"));
        assert!(agent.sent_since(sent).is_empty(), "nothing goes beside the agent's own turn");
        agent.feed(&own_turn("completed"));
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Idle);
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], json!("next"));
        let id = agent.prompt_id();
        agent.end(id, "end_turn");
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Idle);
    }

    #[test]
    fn a_load_that_keeps_them_sends_nothing() {
        let mut agent = exited_in(load_only(), "sonnet");
        let sent = agent.sent.len();
        let load = continuing(&mut agent, load_only(), "session/load");
        agent.feed(&result(load, answer("plan", "sonnet")));
        assert!(ready(&agent));
        assert_eq!(sets_since(&agent, sent), []);
        assert!(!agent.notices().iter().any(|text| text.contains("set back")));
    }

    #[test]
    fn only_what_was_lost_is_set_back() {
        let mut agent = exited_in(both(), "sonnet");
        let sent = agent.sent.len();
        let resume = continuing(&mut agent, both(), "session/resume");
        agent.feed(&result(resume, answer("plan", "opus")));
        assert_eq!(sets_since(&agent, sent), [("model".to_owned(), json!("sonnet"))]);
        agent.feed(&result(resume + 1, json!({"configOptions": config("sonnet")})));
        assert!(ready(&agent));
        assert_eq!(sets_since(&agent, sent).len(), 1);
    }

    #[test]
    fn a_value_the_models_answer_sets_back_isnt_sent() {
        let mut agent = exited_in(both(), "sonnet");
        let sent = agent.sent.len();
        let resume = continuing(&mut agent, both(), "session/resume");
        // The fast toggle was off; the answer has it on, and the model's
        // set turns it off again.
        let mut moved = answer("plan", "opus");
        moved["configOptions"][1]["currentValue"] = json!(true);
        agent.feed(&result(resume, moved));
        agent.feed(&result(resume + 1, json!({"configOptions": config("sonnet")})));
        assert!(ready(&agent));
        assert_eq!(sets_since(&agent, sent), [("model".to_owned(), json!("sonnet"))]);
    }

    #[test]
    fn kept_values_the_agent_no_longer_offers_are_said_and_the_agent_becomes_ready() {
        let mut agent = exited_in(both(), "sonnet");
        let sent = agent.sent.len();
        let resume = continuing(&mut agent, both(), "session/resume");
        // The model lists Opus and Haiku only, and `fast` is gone.
        let gone = json!({"modes": modes_in("plan"), "configOptions": [
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "opus",
             "options": [{"value": "opus", "name": "Opus"}, {"value": "haiku", "name": "Haiku"}]}]});
        agent.feed(&result(resume, gone));
        assert!(ready(&agent));
        assert_eq!(sets_since(&agent, sent), []);
        let notices = agent.notices();
        assert_eq!(
            notices[notices.len() - 2..],
            [
                "the conversation's Model was Sonnet, but the agent no longer offers that choice".to_owned(),
                "the conversation's Fast mode was off, but the agent no longer offers that option".to_owned(),
            ]
        );
    }

    #[test]
    fn a_refused_mode_is_said_and_noticed_once_the_rest_are_set_back() {
        let mut agent = exited_in(both(), "opus");
        let resume = continuing(&mut agent, both(), "session/resume");
        agent.feed(&result(resume, answer("default", "opus")));
        assert_eq!(agent.last("session/set_mode")["params"]["modeId"], json!("plan"));
        agent.feed(&error(resume + 1, -32602, "plan mode is off"));
        assert!(ready(&agent));
        assert_eq!(current(&agent, "mode"), "default");
        let notices = agent.notices();
        assert_eq!(
            notices[notices.len() - 2..],
            ["the agent didn't change Mode to Plan: plan mode is off".to_owned(), "Mode: Default".to_owned()]
        );
    }

    #[test]
    fn values_reported_in_passing_arent_kept() {
        // An empty mode while ready keeps Plan.
        let mut agent = exited_in(load_only(), "sonnet");
        assert_eq!(agent.s.kept.iter().find(|kept| kept.id == "mode").map(|kept| kept.shown.as_str()), Some("Plan"));
        let mut ready_agent = Agent::new();
        ready_agent.spawned();
        ready_agent.feed(&initialized(1, load_only()));
        let mut start = answer("plan", "opus");
        start["sessionId"] = json!("s1");
        ready_agent.feed(&result(2, start));
        ready_agent.feed(&mode_update(""));
        assert_eq!(current(&ready_agent, "mode"), "");
        let mode = ready_agent.s.kept.iter().find(|kept| kept.id == "mode").expect("kept");
        assert_eq!(mode.value, OptionValue::Choice { value: "plan".into() });

        // A load's replay: an empty mode, then Default, then the answer
        // keeps Plan; nothing is set or said.
        let sent = agent.sent.len();
        let notices = agent.notices().len();
        let load = continuing(&mut agent, load_only(), "session/load");
        agent.feed(&mode_update(""));
        agent.feed(&config_update(config("opus")));
        agent.feed(&result(load, answer("plan", "sonnet")));
        assert!(ready(&agent));
        assert_eq!(sets_since(&agent, sent), []);
        let after = &agent.notices()[notices..];
        assert!(
            after.iter().all(|text| !text.starts_with("Mode") && !text.contains("set back") && !text.contains("offers")),
            "{after:?}"
        );
    }

    #[test]
    fn a_refused_change_isnt_kept() {
        let mut agent = exited_in(both(), "opus");
        // Opus is kept; a client's Sonnet the agent refused isn't.
        let sent = agent.sent.len();
        let resume = continuing(&mut agent, both(), "session/resume");
        agent.feed(&result(resume, answer("plan", "opus")));
        assert!(ready(&agent));
        assert_eq!(sets_since(&agent, sent), []);
        let set = Command::SetOption {
            option: "model".into(),
            value: OptionValue::Choice { value: "sonnet".into() },
        };
        assert_eq!(agent.cmd(set).reply, Some(Ok(())));
        let id = agent.last("session/set_config_option")["id"].as_u64().expect("an id");
        agent.feed(&error(id, -32602, "not on this plan"));
        agent.exit();
        let sent = agent.sent.len();
        let resume = continuing(&mut agent, both(), "session/resume");
        agent.feed(&result(resume, answer("plan", "opus")));
        assert!(ready(&agent));
        assert_eq!(sets_since(&agent, sent), []);
    }

    #[test]
    fn a_continue_into_a_new_session_sets_nothing_back() {
        let mut agent = Agent::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::Resume), "0.3.0".into(), PathStyle::Posix);
        agent.spawned();
        agent.feed(&initialized(1, resume_only()));
        agent.feed(&result(2, answer("default", "opus")));
        assert!(ready(&agent));
        assert_eq!(agent.sent_methods(), ["initialize", "session/resume"]);
        // Its answer is the conversation's from here on.
        assert_eq!(agent.s.kept.len(), 3);
    }

    #[test]
    fn starting_values_dont_apply_to_a_continue_the_kept_ones_do() {
        let mut agent = exited_in(both(), "sonnet");
        agent.s.starting = vec![StartingOption {
            option: "model".into(),
            value: StartingValue::Text { text: "opus".into() },
        }];
        let sent = agent.sent.len();
        let resume = continuing(&mut agent, both(), "session/resume");
        agent.feed(&result(resume, answer("plan", "opus")));
        assert!(agent.s.starting.is_empty());
        assert_eq!(sets_since(&agent, sent), [("model".to_owned(), json!("sonnet"))]);
    }

    #[test]
    fn output_lost_while_setting_back_says_so_and_sets_the_next() {
        let mut agent = exited_in(both(), "sonnet");
        let resume = continuing(&mut agent, both(), "session/resume");
        agent.feed(&result(resume, answer("default", "opus")));
        agent.step(Input::OutputLost);
        assert!(agent.notices().contains(
            &"the agent didn't change Model to Sonnet: its answer was lost while the terminal server restarted".to_owned()
        ));
        assert_eq!(agent.last("session/set_mode")["id"], json!(resume + 2));
        // The lost answer, should it come, answers nothing.
        agent.feed(&result(resume + 1, json!({"configOptions": config("sonnet")})));
        agent.feed(&result(resume + 2, json!({})));
        assert!(ready(&agent), "{:?} {:?}", agent.s.phase(), agent.notices());
        assert_eq!(current(&agent, "model"), "opus");
        // Opus stands now: the kept values are the conversation's again.
        let model = agent.s.kept.iter().find(|kept| kept.id == "model").expect("kept");
        assert_eq!(model.shown, "Opus");
    }

    #[test]
    fn an_exit_mid_restore_is_restored_again_by_the_next_continue() {
        let mut agent = exited_in(both(), "sonnet");
        let resume = continuing(&mut agent, both(), "session/resume");
        agent.feed(&result(resume, answer("default", "opus")));
        assert!(restoring(&agent));
        agent.exit();
        assert!(agent.s.restoring.is_empty());
        assert!(agent.s.rpc.outgoing().is_empty());
        let sent = agent.sent.len();
        let resume = continuing(&mut agent, both(), "session/resume");
        agent.feed(&result(resume, answer("default", "opus")));
        agent.feed(&result(resume + 1, json!({"configOptions": config("sonnet")})));
        agent.feed(&result(resume + 2, json!({})));
        assert!(ready(&agent));
        assert_eq!(
            sets_since(&agent, sent),
            [("model".to_owned(), json!("sonnet")), ("mode".to_owned(), json!("plan"))]
        );
    }

    // --- the captured continues -----------------------------------------

    const CLAUDE: &[u8] =
        include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-continue-options.log");
    const CODEX: &[u8] = include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-continue-options.log");
    const COPILOT: &[u8] = include_bytes!("../../../tests/fixtures/acp/copilot-1.0.117-continue-options.log");

    /// The captured lines of each agent process, in order: a new one starts
    /// at each `initialize` the client sent.
    fn processes(log: &[u8]) -> Vec<Vec<(bool, Value)>> {
        let mut runs: Vec<Vec<(bool, Value)>> = Vec::new();
        for line in log.split(|b| *b == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let (ours, json) = match (line.strip_prefix(b"c>a\t"), line.strip_prefix(b"a>c\t")) {
                (Some(json), _) => (true, json),
                (None, Some(json)) => (false, json),
                (None, None) => continue,
            };
            let value: Value = serde_json::from_slice(json).expect("a JSON line");
            if ours && value["method"] == "initialize" {
                runs.push(Vec::new());
            }
            runs.last_mut().expect("initialize first").push((ours, value));
        }
        runs
    }

    /// Plays one process's lines: the client's sets and prompts sent as
    /// commands, the core's own requests matched by method, and the
    /// agent's answers renumbered to the core's ids (those to requests the
    /// core didn't send, such as the capture's continue's own sets, are
    /// left out).
    fn play(agent: &mut Agent, lines: &[(bool, Value)]) {
        let mut ids: Vec<(Value, u64)> = Vec::new();
        for (ours, line) in lines {
            if *ours {
                let method = line["method"].as_str().expect("a request");
                let own = match method {
                    "session/set_config_option" => {
                        let set = Command::SetOption {
                            option: line["params"]["configId"].as_str().expect("an id").into(),
                            value: OptionValue::Choice {
                                value: line["params"]["value"].as_str().expect("a value").into(),
                            },
                        };
                        assert_eq!(agent.cmd(set).reply, Some(Ok(())));
                        agent.last(method)["id"].as_u64()
                    }
                    "session/prompt" => {
                        let text = line["params"]["prompt"][0]["text"].as_str().expect("text");
                        assert_eq!(agent.prompt(text).reply, Some(Ok(())));
                        Some(agent.prompt_id())
                    }
                    // `initialize`, `session/new`, and the continue the core
                    // chose, which must be the capture's.
                    _ => {
                        let sent = agent.sent.last().expect("a line sent");
                        assert_eq!(sent["method"].as_str(), Some(method), "the core's request");
                        sent["id"].as_u64()
                    }
                };
                ids.push((line["id"].clone(), own.expect("an id")));
            } else {
                let mut message = line.clone();
                if message.get("method").is_none()
                    && let Some(id) = message.get("id").cloned()
                {
                    let Some((_, own)) = ids.iter().find(|(captured, _)| *captured == id) else {
                        continue;
                    };
                    message["id"] = Value::from(*own);
                }
                agent.feed(&message.to_string());
            }
        }
    }

    /// The first process played, its exit, `AGENT_RESTART` and the second
    /// played; gives the agent and the line count before the restart.
    fn continued(log: &[u8]) -> (Agent, usize) {
        let runs = processes(log);
        assert_eq!(runs.len(), 2);
        let mut agent = Agent::in_dir("/home/user/scratch");
        agent.spawned();
        play(&mut agent, &runs[0]);
        assert!(ready(&agent));
        agent.exit();
        let sent = agent.sent.len();
        assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
        agent.spawned();
        play(&mut agent, &runs[1]);
        (agent, sent)
    }

    /// The `configOptions` of the first process's answer to its `n`th set.
    fn first_runs_answer(log: &[u8], n: usize) -> Value {
        let runs = processes(log);
        let set = runs[0]
            .iter()
            .filter(|(ours, line)| *ours && line["method"] == "session/set_config_option")
            .nth(n)
            .expect("a set")
            .1["id"]
            .clone();
        let answer = runs[0].iter().find(|(ours, line)| !*ours && line["id"] == set).expect("its answer");
        json!({"configOptions": answer.1["result"]["configOptions"].clone()})
    }

    #[test]
    fn claudes_resume_gets_its_model_set_back_alone() {
        let (mut agent, sent) = continued(CLAUDE);
        assert!(restoring(&agent));
        assert_eq!(sets_since(&agent, sent), [("model".to_owned(), json!("default"))]);
        // Answered as the first run's last set was: the model and mode as
        // the conversation had them.
        let id = agent.last("session/set_config_option")["id"].as_u64().expect("an id");
        agent.feed(&result(id, first_runs_answer(CLAUDE, 1)));
        assert!(ready(&agent));
        assert_eq!(sets_since(&agent, sent).len(), 1, "effort moved back with the model");
        assert_eq!((current(&agent, "model"), current(&agent, "mode")), ("default".into(), "default".into()));
        assert!(agent.notices().iter().any(|text| text.starts_with("the agent didn't keep the conversation's Model")));
        assert_eq!(mode_notices(&agent).len(), 1, "the first run's own: {:?}", agent.notices());
    }

    #[test]
    fn codexs_resume_gets_its_model_then_its_mode_set_back() {
        let (mut agent, sent) = continued(CODEX);
        assert!(restoring(&agent));
        assert_eq!(sets_since(&agent, sent), [("model".to_owned(), json!("gpt-5.6-terra"))]);
        let id = agent.last("session/set_config_option")["id"].as_u64().expect("an id");
        agent.feed(&result(id, first_runs_answer(CODEX, 0)));
        assert_eq!(
            sets_since(&agent, sent),
            [("model".to_owned(), json!("gpt-5.6-terra")), ("mode".to_owned(), json!("read-only"))]
        );
        agent.feed(&result(id + 1, first_runs_answer(CODEX, 1)));
        assert!(ready(&agent));
        assert_eq!((current(&agent, "model"), current(&agent, "mode")), ("gpt-5.6-terra".into(), "read-only".into()));
        assert_eq!(mode_notices(&agent).len(), 1, "the first run's own: {:?}", agent.notices());
    }

    #[test]
    fn copilots_load_keeps_both_and_its_empty_mode_triggers_nothing() {
        let (agent, sent) = continued(COPILOT);
        assert!(ready(&agent));
        assert_eq!(sets_since(&agent, sent), []);
        assert!(current(&agent, "mode").ends_with("#plan"));
        assert_eq!(current(&agent, "allow_all"), "auto");
        assert!(
            !agent.notices().iter().any(|text| text.contains("set back") || text.contains("no longer offers")),
            "{:?}",
            agent.notices()
        );
        assert_eq!(mode_notices(&agent).len(), 1, "the first run's own: {:?}", agent.notices());
    }

    // --- the set-back captures (`origin/capture/option-restore`) ---------
    //
    // Each conversation was set, its agent stopped and a new one resumed
    // it, and the capture's client set the values back itself, then sent a
    // turn: so the agents' answers to the very sets the core sends back
    // are in the logs.

    const CLAUDE_SET_BACK: &[u8] =
        include_bytes!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-option-restore.log");
    const CODEX_SET_BACK: &[u8] = include_bytes!("../../../tests/fixtures/acp/codex-acp-2.12.1-option-restore.log");
    const ANTIGRAVITY_SET_BACK: &[u8] =
        include_bytes!("../../../tests/fixtures/acp/antigravity-1.5.17-option-restore.log");
    const COPILOT_WHILE_READY: &[u8] =
        include_bytes!("../../../tests/fixtures/acp/copilot-1.0.117-option-restore.log");

    /// A process's lines as exchanges: each client line with the agent's
    /// lines up to the client's next.
    fn exchanges(lines: &[(bool, Value)]) -> Vec<Vec<(bool, Value)>> {
        let mut out: Vec<Vec<(bool, Value)>> = Vec::new();
        for line in lines {
            if line.0 {
                out.push(Vec::new());
            }
            out.last_mut().expect("a client line first").push(line.clone());
        }
        out
    }

    /// The request's method and params, its session aside.
    fn request_of(line: &Value) -> (Value, Value) {
        let mut params = line["params"].clone();
        if let Some(params) = params.as_object_mut() {
            params.remove("sessionId");
        }
        (line["method"].clone(), params)
    }

    /// Feeds an exchange's agent lines, its answer renumbered to `own`.
    fn feed_exchange(agent: &mut Agent, exchange: &[(bool, Value)], own: u64) {
        let asked = exchange[0].1["id"].clone();
        for (_, line) in &exchange[1..] {
            let mut message = line.clone();
            if message.get("method").is_none() && message["id"] == asked {
                message["id"] = Value::from(own);
            }
            agent.feed(&message.to_string());
        }
    }

    /// Plays a continue's process as the agent would answer the core: its
    /// start requests answered as captured, each set the core sends
    /// answered with the capture's exchange for the same set (its updates
    /// included), and a turn once the agent is ready. The capture's sets
    /// the core doesn't send are left out, answers and updates with them.
    /// Gives the core's sets as `(method, params)`.
    fn respond(agent: &mut Agent, lines: &[(bool, Value)]) -> Vec<(Value, Value)> {
        let base = agent.sent.len();
        let mut sets: Vec<Vec<(bool, Value)>> = Vec::new();
        let mut answered: Vec<u64> = Vec::new();
        let mut drain = |agent: &mut Agent, sets: &mut Vec<Vec<(bool, Value)>>| {
            while let Some(set) = agent
                .sent_since(base)
                .iter()
                .find(|line| {
                    let method = line["method"].as_str().unwrap_or_default();
                    method.starts_with("session/set_")
                        && !answered.contains(&line["id"].as_u64().unwrap_or_default())
                })
                .cloned()
            {
                let own = set["id"].as_u64().expect("an id");
                let at = sets
                    .iter()
                    .position(|exchange| request_of(&exchange[0].1) == request_of(&set))
                    .unwrap_or_else(|| panic!("the core sent a set the capture has no answer for: {set}"));
                let exchange = sets.remove(at);
                answered.push(own);
                feed_exchange(agent, &exchange, own);
            }
        };
        for exchange in exchanges(lines) {
            let method = exchange[0].1["method"].as_str().expect("a request").to_owned();
            match method.as_str() {
                "session/set_config_option" | "session/set_mode" => sets.push(exchange),
                "session/prompt" => {
                    drain(agent, &mut sets);
                    assert!(ready(agent), "ready before the turn: {:?}", agent.s.phase());
                    let text = exchange[0].1["params"]["prompt"][0]["text"].as_str().expect("text");
                    assert_eq!(agent.prompt(text).reply, Some(Ok(())));
                    let own = agent.prompt_id();
                    feed_exchange(agent, &exchange, own);
                }
                // `initialize` and the continue the core chose, which must be
                // the capture's.
                _ => {
                    let sent = agent.sent.last().expect("a line sent").clone();
                    assert_eq!(sent["method"].as_str(), Some(method.as_str()), "the core's request");
                    feed_exchange(agent, &exchange, sent["id"].as_u64().expect("an id"));
                }
            }
        }
        drain(agent, &mut sets);
        agent
            .sent_since(base)
            .iter()
            .filter(|line| line["method"].as_str().is_some_and(|method| method.starts_with("session/set_")))
            .map(request_of)
            .collect()
    }

    /// The first process played, its exit, `AGENT_RESTART` and the second
    /// answered by `respond`; gives the agent, the core's sets and the
    /// notices the continue added.
    fn set_back(log: &[u8]) -> (Agent, Vec<(Value, Value)>, Vec<String>) {
        let runs = processes(log);
        assert_eq!(runs.len(), 2);
        let mut agent = Agent::in_dir("/home/user/scratch");
        agent.spawned();
        play(&mut agent, &runs[0]);
        assert!(ready(&agent));
        agent.exit();
        let notices = agent.notices().len();
        assert_eq!(agent.step(Input::Restart).reply, Some(Ok(())));
        agent.spawned();
        let sets = respond(&mut agent, &runs[1]);
        let said = agent.notices()[notices..].to_vec();
        (agent, sets, said)
    }

    fn config_set(id: &str, value: &str) -> (Value, Value) {
        (json!("session/set_config_option"), json!({"configId": id, "value": value}))
    }

    fn kept(agent: &Agent, id: &str) -> Option<Value> {
        agent.s.kept.iter().find(|kept| kept.id == id).map(|kept| kept_to_value(kept)["value"]["value"].clone())
    }

    #[test]
    fn claudes_resume_gets_haiku_set_back_and_takes_its_turn() {
        let (agent, sets, said) = set_back(CLAUDE_SET_BACK);
        assert_eq!(sets, [config_set("model", "haiku")]);
        assert!(ready(&agent));
        assert_eq!((current(&agent, "model"), current(&agent, "mode")), ("haiku".into(), "auto".into()));
        assert!(said.iter().any(|text| text.starts_with("the agent didn't keep the conversation's Model;")), "{said:?}");
        assert!(!said.iter().any(|text| text.starts_with("Mode") || text.contains("no longer offers")), "{said:?}");
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][0]["text"], "Reply with just OK.");
    }

    #[test]
    fn codexs_resume_gets_its_model_and_mode_set_back_as_config_options() {
        let (agent, sets, said) = set_back(CODEX_SET_BACK);
        // Its mode is a config option, so the mode goes back through
        // `session/set_config_option` (answered with the options), never
        // `session/set_mode` (answered `{}` and no update).
        assert_eq!(sets, [config_set("model", "gpt-5.6-terra"), config_set("mode", "read-only")]);
        assert!(ready(&agent), "nothing left waiting: {:?}", agent.s.phase());
        assert_eq!((current(&agent, "model"), current(&agent, "mode")), ("gpt-5.6-terra".into(), "read-only".into()));
        assert_eq!(said.iter().filter(|text| text.starts_with("the agent didn't keep the conversation's")).count(), 2);
        assert!(!said.iter().any(|text| text.starts_with("Mode")), "{said:?}");
        assert_eq!((kept(&agent, "model"), kept(&agent, "mode")), (Some(json!("gpt-5.6-terra")), Some(json!("read-only"))));
    }

    #[test]
    fn antigravitys_resume_gets_its_model_set_back_and_its_answer_brings_the_mode() {
        let (agent, sets, said) = set_back(ANTIGRAVITY_SET_BACK);
        // The model first. The capture set the mode first, so its answer to
        // the model's set already holds Plan, and the mode needs no set.
        assert_eq!(sets, [config_set("model", "gemini-3.8-flash")]);
        assert!(ready(&agent));
        assert_eq!((current(&agent, "model"), current(&agent, "mode")), ("gemini-3.8-flash".into(), "plan".into()));
        assert!(said.iter().any(|text| text.starts_with("the agent didn't keep the conversation's Model;")), "{said:?}");
        assert!(!said.iter().any(|text| text.starts_with("Mode") || text.contains("no longer offers")), "{said:?}");
        assert_eq!((kept(&agent, "model"), kept(&agent, "mode")), (Some(json!("gemini-3.8-flash")), Some(json!("plan"))));
    }

    #[test]
    fn copilots_sets_while_ready_are_kept_as_they_take_and_its_start_empty_mode_isnt() {
        const AGENT: &str = "https://agentclientprotocol.com/protocol/session-modes#agent";
        const PLAN: &str = "https://agentclientprotocol.com/protocol/session-modes#plan";
        let runs = processes(COPILOT_WHILE_READY);
        assert_eq!(runs.len(), 1);
        let mut agent = Agent::in_dir("/home/user/scratch");
        agent.spawned();
        let mut after = Vec::new();
        for exchange in exchanges(&runs[0]) {
            play(&mut agent, &exchange);
            let method = exchange[0].1["method"].as_str().expect("a request").to_owned();
            let shown = if agent.s.transcript.options().is_empty() { String::new() } else { current(&agent, "mode") };
            after.push((method, kept(&agent, "mode"), kept(&agent, "allow_all"), shown));
        }
        let at = |n: usize| after[n].clone();
        // `session/new`: the empty mode before its answer is never kept.
        assert_eq!(at(1), ("session/new".into(), Some(json!(AGENT)), Some(json!("off")), AGENT.into()));
        assert_eq!(at(2), ("session/set_config_option".into(), Some(json!(PLAN)), Some(json!("off")), PLAN.into()));
        assert_eq!(at(4), ("session/set_config_option".into(), Some(json!(PLAN)), Some(json!("auto")), PLAN.into()));
        assert_eq!(at(6), ("session/set_config_option".into(), Some(json!(AGENT)), Some(json!("auto")), AGENT.into()));
        assert!(ready(&agent));
        let notices = agent.notices();
        assert_eq!(mode_notices(&agent), ["Mode: Plan", "Mode: Agent"], "{notices:?}");
        assert!(!notices.iter().any(|text| text.contains("set back") || text.contains("no longer offers")), "{notices:?}");
    }
}

/// Values a client brings to a continue into a new session (OpenSpec change
/// `agents-option-restore-fresh`, tasks 3.1 and 3.2): the `agent-sessions`
/// delta's scenarios but the restart, through the reducer.
#[cfg(test)]
mod bringing {
    use brindle_remote_protocol::client::{StartingOption, StartingValue};
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{AgentState, Continuation, OptionControl, StartStage};

    use super::super::harness::*;
    use super::super::*;

    fn modes_in(mode: &str) -> Value {
        json!({"currentModeId": mode, "availableModes": [
            {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]})
    }

    fn config(model: &str) -> Value {
        json!([
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": model,
             "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]}])
    }

    fn answer(mode: &str, model: &str) -> Value {
        json!({"modes": modes_in(mode), "configOptions": config(model)})
    }

    fn kept(id: &str, name: &str, value: &str, shown: &str) -> KeptValue {
        KeptValue {
            id: id.into(),
            name: name.into(),
            value: OptionValue::Choice { value: value.into() },
            shown: shown.into(),
        }
    }

    fn plan() -> KeptValue {
        kept("mode", "Mode", "plan", "Plan")
    }

    fn sonnet() -> KeptValue {
        kept("model", "Model", "sonnet", "Sonnet")
    }

    /// The sets sent, as `(option, value)`.
    fn sets(agent: &Agent) -> Vec<(String, Value)> {
        agent
            .sent
            .iter()
            .filter_map(|line| match line["method"].as_str()? {
                "session/set_config_option" => Some((
                    line["params"]["configId"].as_str()?.to_owned(),
                    line["params"]["value"].clone(),
                )),
                "session/set_mode" => Some(("mode".to_owned(), line["params"]["modeId"].clone())),
                _ => None,
            })
            .collect()
    }

    fn current(agent: &Agent, id: &str) -> String {
        let option = agent.s.transcript.options().iter().find(|option| option.id == id).expect("an option");
        match &option.kind {
            OptionControl::Select { current, .. } => current.clone(),
            OptionControl::Toggle { on } => on.to_string(),
        }
    }

    fn ready(agent: &Agent) -> bool {
        matches!(agent.agent_state(), AgentState::Ready { .. })
    }

    const BROUGHT_MODEL: &str = "the conversation's Model was set back to Sonnet, as Brindle last had it";
    const BROUGHT_MODE: &str = "the conversation's Mode was set back to Plan, as Brindle last had it";

    /// A `SPAWN_AGENT` continuing `s1` in a new session, bringing `kept`,
    /// its agent offering resume alone: gives the `session/resume` id.
    fn spawned_bringing(kept: Vec<KeptValue>) -> (Agent, u64) {
        let mut agent = Agent::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::Resume), "0.3.0".into(), PathStyle::Posix)
            .bringing("s1", kept);
        agent.spawned();
        agent.feed(&initialized(1, resume_only()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        (agent, resume)
    }

    /// A choosing session's choice of `s1`, bringing `kept`, its agent
    /// offering load: gives the `session/load` id.
    fn chosen_bringing(agent: &mut Agent, kept: Vec<KeptValue>) -> u64 {
        assert_eq!(agent.choose_bringing(Some("s1"), kept).reply, Some(Ok(())));
        agent.last("session/load")["id"].as_u64().expect("an id")
    }

    #[test]
    fn a_resume_into_a_new_session_forgetting_both_sets_them_back_model_first_before_ready() {
        let (mut agent, resume) = spawned_bringing(vec![plan(), sonnet()]);
        agent.feed(&result(resume, answer("default", "opus")));
        assert_eq!(*agent.agent_state(), AgentState::starting_in(StartStage::Applying));
        assert_eq!(sets(&agent), [("model".to_owned(), json!("sonnet"))]);
        agent.feed(&result(resume + 1, json!({"configOptions": config("sonnet")})));
        assert_eq!(sets(&agent)[1], ("mode".to_owned(), json!("plan")));
        assert!(!ready(&agent));
        agent.feed(&result(resume + 2, json!({})));
        assert!(ready(&agent));
        assert_eq!((current(&agent, "model"), current(&agent, "mode")), ("sonnet".into(), "plan".into()));
        let notices = agent.notices();
        assert_eq!(notices[notices.len() - 2..], [BROUGHT_MODEL.to_owned(), BROUGHT_MODE.to_owned()]);
        assert!(!notices.iter().any(|text| text.starts_with("Mode")), "no mode notice: {notices:?}");
        // From here on the values are the conversation's as the server
        // takes it, said as its own when a later continue sets them back.
        assert_eq!(agent.s.brought, None);
        assert_eq!(agent.s.kept, [sonnet(), plan()], "in the agent's order");
        agent.exit();
        let id = agent.restart();
        agent.feed(&initialized(id, resume_only()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, answer("plan", "opus")));
        agent.feed(&result(resume + 1, json!({"configOptions": config("sonnet")})));
        assert!(ready(&agent));
        assert!(agent.notices().contains(&"the agent didn't keep the conversation's Model; it was set back to Sonnet".to_owned()));
    }

    #[test]
    fn a_choosing_sessions_choice_brings_its_values_to_the_load() {
        let mut agent = Agent::choosing_offering(load_only());
        let load = chosen_bringing(&mut agent, vec![sonnet()]);
        assert_eq!(agent.s.brought.as_deref(), Some("s1"));
        agent.feed(&result(load, answer("default", "opus")));
        assert_eq!(sets(&agent), [("model".to_owned(), json!("sonnet"))]);
        assert!(!ready(&agent));
        agent.feed(&result(load + 1, json!({"configOptions": config("sonnet")})));
        assert!(ready(&agent));
        assert_eq!(agent.notices().last().map(String::as_str), Some(BROUGHT_MODEL));
    }

    #[test]
    fn a_value_the_agent_kept_sends_nothing() {
        let mut agent = Agent::choosing_offering(load_only());
        let load = chosen_bringing(&mut agent, vec![plan()]);
        agent.feed(&result(load, answer("plan", "opus")));
        assert!(ready(&agent));
        assert_eq!(sets(&agent), []);
        assert!(!agent.notices().iter().any(|text| text.contains("set back")));
    }

    #[test]
    fn a_brought_value_the_agent_no_longer_offers_is_said_as_a_kept_ones() {
        let (mut agent, resume) = spawned_bringing(vec![kept("model", "Model", "haiku", "Haiku")]);
        agent.feed(&result(resume, answer("default", "opus")));
        assert!(ready(&agent));
        assert_eq!(sets(&agent), []);
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("the conversation's Model was Haiku, but the agent no longer offers that choice")
        );
    }

    #[test]
    fn starting_values_still_dont_apply_to_a_continue_the_brought_ones_do() {
        let mut agent = Agent::new();
        agent.s = AgentSession::choosing("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix).with_starting(vec![
            StartingOption {
                option: "mode".into(),
                value: StartingValue::Text { text: "plan".into() },
            },
        ]);
        agent.spawned();
        agent.feed(&initialized(1, load_only()));
        let load = chosen_bringing(&mut agent, vec![sonnet()]);
        agent.feed(&result(load, answer("default", "opus")));
        assert!(agent.s.starting.is_empty());
        agent.feed(&result(load + 1, json!({"configOptions": config("sonnet")})));
        assert!(ready(&agent));
        assert_eq!(sets(&agent), [("model".to_owned(), json!("sonnet"))]);
    }

    #[test]
    fn a_continue_bringing_nothing_sets_nothing_back() {
        let (mut agent, resume) = spawned_bringing(Vec::new());
        assert_eq!(agent.s.brought, None);
        agent.feed(&result(resume, answer("default", "opus")));
        assert!(ready(&agent));
        assert_eq!(agent.sent_methods(), ["initialize", "session/resume"]);
    }

    #[test]
    fn a_choice_bringing_values_without_a_conversation_or_past_the_bounds_is_refused_and_keeps_choosing() {
        let mut agent = Agent::choosing_offering(load_only());
        assert_eq!(agent.choose_bringing(None, vec![sonnet()]).reply, Some(Err(Refused::KeptWithoutConversation)));
        assert_eq!(
            Refused::KeptWithoutConversation.to_string(),
            "values belong to a continued conversation, and a new one was chosen"
        );
        let many: Vec<KeptValue> = (0..=32).map(|n| kept(&format!("o{n}"), "O", "v", "V")).collect();
        let refused = agent.choose_bringing(Some("s1"), many).reply;
        assert_eq!(refused, Some(Err(Refused::KeptTooLarge { why: "a conversation brings at most 32 values" })));
        assert_eq!(
            agent.choose_bringing(Some("s1"), vec![kept("", "Model", "sonnet", "Sonnet")]).reply,
            Some(Err(Refused::KeptTooLarge { why: "a brought value needs an option id" }))
        );
        assert!(matches!(agent.s.phase(), Phase::Choosing { .. }));
        assert!(agent.s.kept.is_empty() && agent.s.brought.is_none());
        assert_eq!(agent.sent_methods(), ["initialize"]);
        // A new conversation chosen without values starts.
        assert_eq!(agent.choose(None).reply, Some(Ok(())));
        assert_eq!(agent.sent_methods(), ["initialize", "session/new"]);
    }
}
