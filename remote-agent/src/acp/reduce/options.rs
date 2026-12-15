use std::collections::BTreeMap;

use brindle_remote_protocol::client::OptionValue;
use brindle_remote_protocol::serde_json;
use brindle_transcript::{
    ChoiceEfforts, Event, MAX_CHOICES, MAX_COMMANDS, MAX_OPTIONS, NoticeLevel, NoticeWeight, OptionCategory,
    OptionChoice, OptionControl, OptionDefault, SessionOption, SkillMark, SlashCommand, TEXT_CHUNK, clean,
};

use crate::acp::forms::{Offered, OfferedOption, OptionKey};
use crate::acp::limits::FIELD_LIMIT;

use super::lifecycle::{Applied, Phase};
use super::restore::kept_values;
use super::text::{cut_at, path_text};
use super::{Answer, Moment, Refused, Step};

/// The longest option id or choice value kept (`agents-commands` flag 6):
/// a set names it, so a longer one leaves its item out rather than be cut.
pub const MAX_OPTION_ID: usize = 1024;

/// Option, choice, category and group names, command names and hints are
/// at most this many bytes (as a title is); a longer command name leaves
/// its command out.
pub const MAX_OPTION_NAME: usize = 256;

/// Descriptions are cut at this many bytes.
pub const MAX_OPTION_DESCRIPTION: usize = 1024;

/// Room kept in a [`TEXT_CHUNK`] for an event's own fields around its list.
const LIST_EVENT_ROOM: usize = 64;

/// What a mode option's value is compared with for its notice (decision
/// 5 and 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Compare {
    /// Nothing: a load's replay, or a start not yet answered.
    None,
    /// The held option's value, else the one last in effect.
    Held,
    /// The value last in effect: a run's first list.
    Kept,
}

/// Whether a command's name can be typed as `/NAME` and isn't Brindle's
/// own (`brindle:`).
pub(super) fn typeable(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_OPTION_NAME
        && !name.starts_with("brindle:")
        && !name
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '/')
}

/// A text cleaned and cut to `limit` bytes.
pub(super) fn trimmed(text: &str, limit: usize) -> String {
    cut_at(clean(text), limit).0
}

/// How many bytes an encoding took; one that failed takes them all.
fn encoded_len(encoded: Result<Vec<u8>, serde_json::Error>) -> usize {
    encoded.map_or(usize::MAX, |bytes| bytes.len())
}

/// The commands kept of those offered (decision 2): typeable ones, at most
/// [`MAX_COMMANDS`], their texts cleaned and cut, within one event.
fn bounded_commands(offered: Vec<SlashCommand>) -> Vec<SlashCommand> {
    let mut commands = Vec::new();
    let mut len = LIST_EVENT_ROOM;
    for command in offered {
        if commands.len() == MAX_COMMANDS {
            break;
        }
        if !typeable(&command.name) {
            continue;
        }
        let command = SlashCommand {
            name: command.name,
            description: trimmed(&command.description, MAX_OPTION_DESCRIPTION),
            hint: command.hint.map(|hint| trimmed(&hint, MAX_OPTION_NAME)),
            // A skill's mark, its path bounded (`agents-air-extensions`,
            // decision 9).
            skill: command.skill.map(|skill| SkillMark {
                path: path_text(&skill.path),
            }),
            // The option it sets, kept whole within an option id's and a
            // choice value's bounds, else left out as unreadable
            // (`agents-air-codex`, decision 5).
            sets: command.sets.filter(|sets| {
                settable(&sets.option) && settable(&sets.value) && sets.reset.as_deref().is_none_or(settable)
            }),
            // The start of a prompt (`agents-air-background-work`, decision
            // 12): a flag, nothing to bound.
            prefix: command.prefix,
        };
        let grown = len.saturating_add(encoded_len(serde_json::to_vec(&command)).saturating_add(1));
        if grown > TEXT_CHUNK {
            continue;
        }
        len = grown;
        commands.push(command);
    }
    commands
}

/// Whether an option id or choice value can be kept whole.
fn settable(value: &str) -> bool {
    value.len() <= MAX_OPTION_ID && !value.chars().any(char::is_control)
}

/// The options kept of those offered and their keys by id (decision 2):
/// at most [`MAX_OPTIONS`] with unique, settable ids, each with at most
/// [`MAX_CHOICES`] settable choices, their texts cleaned and cut, within
/// one event.
fn bounded_options(offered: Vec<OfferedOption>) -> (Vec<SessionOption>, BTreeMap<String, OptionKey>) {
    let mut options: Vec<SessionOption> = Vec::new();
    let mut keys = BTreeMap::new();
    let mut len = LIST_EVENT_ROOM;
    for OfferedOption { option, key } in offered {
        if options.len() == MAX_OPTIONS {
            break;
        }
        if !settable(&option.id) || keys.contains_key(&option.id) {
            continue;
        }
        let kind = match option.kind {
            OptionControl::Select { current, choices } => {
                if !settable(&current) {
                    continue;
                }
                let choices = choices
                    .into_iter()
                    .filter(|choice| settable(&choice.value))
                    .take(MAX_CHOICES)
                    .map(|choice| OptionChoice {
                        value: choice.value,
                        name: trimmed(&choice.name, MAX_OPTION_NAME),
                        description: choice
                            .description
                            .map(|text| trimmed(&text, MAX_OPTION_DESCRIPTION)),
                        group: choice.group.map(|group| trimmed(&group, MAX_OPTION_NAME)),
                        efforts: choice.efforts.and_then(bounded_efforts),
                        mode: choice.mode,
                    })
                    .collect();
                OptionControl::Select { current, choices }
            }
            OptionControl::Toggle { on } => OptionControl::Toggle { on },
        };
        // Kept only when it names a kept choice (`agents-air-extensions`,
        // decision 4).
        let recommended = option.recommended.filter(|recommended| match &kind {
            OptionControl::Select { choices, .. } => choices.iter().any(|choice| choice.value == *recommended),
            OptionControl::Toggle { .. } => false,
        });
        let category = match option.category {
            OptionCategory::Other { name } => OptionCategory::Other {
                name: trimmed(&name, MAX_OPTION_NAME),
            },
            category @ (OptionCategory::Mode
            | OptionCategory::Model
            | OptionCategory::ModelConfig
            | OptionCategory::ThoughtLevel) => category,
        };
        let option = SessionOption {
            id: option.id,
            name: trimmed(&option.name, MAX_OPTION_NAME),
            description: option
                .description
                .map(|text| trimmed(&text, MAX_OPTION_DESCRIPTION)),
            category,
            kind,
            default: None,
            recommended,
        };
        // One that doesn't fit is left out; a smaller one after it may.
        let grown = len.saturating_add(encoded_len(serde_json::to_vec(&option)).saturating_add(1));
        if grown > TEXT_CHUNK {
            continue;
        }
        len = grown;
        keys.insert(option.id.clone(), key);
        options.push(option);
    }
    (options, keys)
}

/// A choice's efforts, kept only when its recommendation is one of its
/// values (`agents-air-extensions`, decision 4): at most [`MAX_CHOICES`]
/// values, each cleaned and cut at [`FIELD_LIMIT`].
fn bounded_efforts(efforts: ChoiceEfforts) -> Option<ChoiceEfforts> {
    let values: Vec<String> = efforts
        .values
        .iter()
        .take(MAX_CHOICES)
        .map(|value| trimmed(value, FIELD_LIMIT))
        .collect();
    let recommended = trimmed(&efforts.recommended, FIELD_LIMIT);
    values.contains(&recommended).then_some(ChoiceEfforts { values, recommended })
}

/// The value a choice that stands for the agent's default has.
const DEFAULT_CHOICE: &str = "default";

/// `options` with the thought level's `default` filled
/// (`agents-air-extensions`, decision 4): when a thought-level option
/// still lists a choice `default`, and the current model choice's
/// recommended effort is one of that option's choices, its `default` is
/// that choice resolving to the recommendation. Every other option's is
/// left unset.
pub(super) fn resolve_defaults(mut options: Vec<SessionOption>) -> Vec<SessionOption> {
    let recommended = options.iter().find_map(|option| match (&option.category, &option.kind) {
        (OptionCategory::Model, OptionControl::Select { current, choices }) => choices
            .iter()
            .find(|choice| choice.value == *current)
            .and_then(|choice| choice.efforts.as_ref())
            .map(|efforts| efforts.recommended.clone()),
        (
            OptionCategory::Mode
            | OptionCategory::Model
            | OptionCategory::ModelConfig
            | OptionCategory::ThoughtLevel
            | OptionCategory::Other { .. },
            OptionControl::Select { .. } | OptionControl::Toggle { .. },
        ) => None,
    });
    for option in &mut options {
        option.default = match (&option.category, &option.kind, &recommended) {
            (OptionCategory::ThoughtLevel, OptionControl::Select { choices, .. }, Some(recommended))
                if choices.iter().any(|choice| choice.value == DEFAULT_CHOICE)
                    && choices.iter().any(|choice| choice.value == *recommended) =>
            {
                Some(OptionDefault {
                    choice: DEFAULT_CHOICE.to_owned(),
                    resolves_to: recommended.clone(),
                })
            }
            (
                OptionCategory::Mode
                | OptionCategory::Model
                | OptionCategory::ModelConfig
                | OptionCategory::ThoughtLevel
                | OptionCategory::Other { .. },
                OptionControl::Select { .. } | OptionControl::Toggle { .. },
                Some(_) | None,
            ) => None,
        };
    }
    options
}

/// Whether a starting or kept `value` for `option` is already met though
/// the agent no longer lists it (`agents-air-extensions`, decision 4): a
/// `default` when the option has a recommendation and no `default` choice,
/// since the agent dropped that row for its recommendation. Nothing is set
/// and nothing is said.
pub(super) fn default_met(option: &SessionOption, value: &OptionValue) -> bool {
    let OptionValue::Choice { value } = value else {
        return false;
    };
    let OptionControl::Select { choices, .. } = &option.kind else {
        return false;
    };
    value == DEFAULT_CHOICE
        && option.recommended.is_some()
        && !choices.iter().any(|choice| choice.value == DEFAULT_CHOICE)
}

/// The current value of each mode option, by id.
fn mode_values(options: &[SessionOption]) -> BTreeMap<String, String> {
    options
        .iter()
        .filter_map(|option| match (&option.category, &option.kind) {
            (OptionCategory::Mode, OptionControl::Select { current, .. }) => {
                Some((option.id.clone(), current.clone()))
            }
            (
                OptionCategory::Mode
                | OptionCategory::Model
                | OptionCategory::ModelConfig
                | OptionCategory::ThoughtLevel
                | OptionCategory::Other { .. },
                OptionControl::Select { .. } | OptionControl::Toggle { .. },
            ) => None,
        })
        .collect()
}

/// The modes last in effect after a list whose mode options hold `held`:
/// those, and the ones `earlier` holds for other ids, within
/// [`MAX_OPTIONS`] ids (OpenSpec change `agents-bounds-no-silent-loss`,
/// decision 9), so an agent renaming its mode option at each list doesn't
/// grow them without end. The held list is within `MAX_OPTIONS` itself;
/// past the bound the earlier ids go, in id order, since the map keeps no
/// age.
fn bounded_modes(earlier: &BTreeMap<String, String>, held: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let room = MAX_OPTIONS.saturating_sub(held.len());
    let others: Vec<(String, String)> = earlier
        .iter()
        .filter(|(id, _)| !held.contains_key(*id))
        .take(room)
        .map(|(id, value)| (id.clone(), value.clone()))
        .collect();
    let mut modes = held;
    modes.extend(others);
    modes
}

/// The name of the choice `value`, else the value itself.
fn choice_name<'a>(choices: &'a [OptionChoice], value: &'a str) -> &'a str {
    choices
        .iter()
        .find(|choice| choice.value == value)
        .map_or(value, |choice| choice.name.as_str())
}

/// A value as a refusal names it.
fn value_text(value: &OptionValue) -> &str {
    match value {
        OptionValue::Choice { value } => value,
        OptionValue::Toggle { on: true } => "true",
        OptionValue::Toggle { on: false } => "false",
    }
}

/// A value as a notice shows it: a choice's name, or on and off.
fn shown_value(option: &SessionOption, value: &OptionValue) -> String {
    match (&option.kind, value) {
        (OptionControl::Select { choices, .. }, OptionValue::Choice { value }) => {
            choice_name(choices, value).to_owned()
        }
        (OptionControl::Toggle { .. } | OptionControl::Select { .. }, OptionValue::Toggle { on }) => {
            if *on { "on" } else { "off" }.to_owned()
        }
        (OptionControl::Toggle { .. }, OptionValue::Choice { value }) => value.clone(),
    }
}

impl Step<'_> {
    /// The agent stopped (OpenSpec change `agents-commands`, decision 12):
    /// both lists are emptied, with an event each only when it held
    /// anything, and the keys, any set out and the kept values not yet set
    /// back are dropped. The kept mode values and the conversation's kept
    /// values stay (`agents-option-restore` decision 11).
    pub(super) fn clear_lists(&mut self) {
        if !self.s.transcript.commands().is_empty() {
            self.emit(Event::Commands {
                commands: Vec::new(),
            });
        }
        if !self.s.transcript.options().is_empty() {
            self.emit(Event::Options {
                options: Vec::new(),
            });
        }
        self.s.keys.clear();
        self.s.rpc.forget_sets();
        self.s.restoring.clear();
    }

    // --- commands and options (`agents-commands`) -----------------------

    /// The held options with their keys.
    pub(super) fn held_options(&self) -> Vec<OfferedOption> {
        self.s
            .transcript
            .options()
            .iter()
            .filter_map(|option| {
                let key = self.s.keys.get(&option.id)?.clone();
                Some(OfferedOption {
                    option: option.clone(),
                    key,
                })
            })
            .collect()
    }

    /// How an update's mode is compared: with the held one once the agent
    /// is ready, never before (a load's replay, a start not yet answered).
    pub(super) fn comparing(&self) -> Compare {
        match self.s.phase {
            // A starting mode is a change on the record (`agents-option-defaults`
            // decision 4); a kept one set back is compared once the last is
            // (`agents-option-restore` decision 9).
            Phase::Ready { .. }
            | Phase::Applying {
                applied: Applied::Starting,
                ..
            } => Compare::Held,
            Phase::Applying {
                applied: Applied::Restoring | Applied::Clearing { .. },
                ..
            } => Compare::None,
            Phase::Spawning { .. }
            | Phase::Initializing { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Loading { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. }
            | Phase::Restarting { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => Compare::None,
        }
    }

    /// The agent's commands, bounded and cleaned (decision 2): an event
    /// when they differ from the held ones, with one notice for what was
    /// left out.
    pub(super) fn offer_commands(&mut self, offered: Vec<SlashCommand>, unreadable: usize) {
        let total = offered.len().saturating_add(unreadable);
        let commands = bounded_commands(offered);
        if commands.as_slice() == self.s.transcript.commands() {
            return;
        }
        let kept = commands.len();
        self.emit(Event::Commands { commands });
        if kept < total {
            self.notice(
                NoticeLevel::Warning, NoticeWeight::Detail,
                format!("the agent offered {total} commands; {kept} are kept"),
            );
        }
    }

    /// The agent's options with their keys, bounded and cleaned (decision
    /// 2): an event when they differ from the held ones, with one notice
    /// for what was left out, and a notice for each mode option whose
    /// value differs from the one `compare` names (decision 5).
    pub(super) fn offer_options(&mut self, offered: Offered, compare: Compare) {
        let total = offered.options.len().saturating_add(offered.unreadable);
        let (options, keys) = bounded_options(offered.options);
        let kept = options.len();
        self.replace_options(options, keys, compare);
        if kept < total {
            self.notice(
                NoticeLevel::Warning, NoticeWeight::Detail,
                format!("the agent offered {total} options; {kept} are kept"),
            );
        }
    }

    /// Holds `options` and their `keys`: an event when the list differs,
    /// then the mode notices; and, as the conversation's values are in
    /// effect, they are kept (`agents-option-restore` decision 5).
    pub(super) fn replace_options(
        &mut self,
        options: Vec<SessionOption>,
        keys: BTreeMap<String, OptionKey>,
        compare: Compare,
    ) {
        // Each time, so a model switch resolves the effort's default anew.
        let options = resolve_defaults(options);
        let before: BTreeMap<String, String> = mode_values(self.s.transcript.options());
        self.s.keys = keys;
        if options.as_slice() != self.s.transcript.options() {
            self.emit(Event::Options {
                options: options.clone(),
            });
        }
        if compare == Compare::None {
            return;
        }
        for option in &options {
            let (OptionCategory::Mode, OptionControl::Select { current, choices }) =
                (&option.category, &option.kind)
            else {
                continue;
            };
            let earlier = match compare {
                Compare::Held => before.get(&option.id).or_else(|| self.s.modes.get(&option.id)),
                Compare::Kept | Compare::None => self.s.modes.get(&option.id),
            };
            if earlier.is_some_and(|earlier| earlier != current) {
                let name = choice_name(choices, current);
                self.notice(NoticeLevel::Info, NoticeWeight::Normal, format!("Mode: {name}"));
            }
        }
        self.s.modes = bounded_modes(&self.s.modes, mode_values(&options));
        self.s.kept = kept_values(&options, &self.s.kept);
    }

    /// The current value of the option set by `key` changed (v1's
    /// `current_mode_update`): applied to the held option whose key equals
    /// it; with none, or a toggle, nothing changes.
    pub(super) fn set_current(&mut self, key: &OptionKey, value: String) {
        let Some(id) = self
            .s
            .keys
            .iter()
            .find_map(|(id, held)| (held == key).then(|| id.clone()))
        else {
            return;
        };
        self.set_value(&id, &OptionValue::Choice { value });
    }

    /// The held option `id` takes `value`, when it is of that kind.
    fn set_value(&mut self, id: &str, value: &OptionValue) {
        let mut options = self.s.transcript.options().to_vec();
        let Some(option) = options.iter_mut().find(|option| option.id == id) else {
            return;
        };
        match (&mut option.kind, value) {
            (OptionControl::Select { current, .. }, OptionValue::Choice { value }) => {
                current.clone_from(value);
            }
            (OptionControl::Toggle { on }, OptionValue::Toggle { on: value }) => *on = *value,
            (OptionControl::Select { .. }, OptionValue::Toggle { .. })
            | (OptionControl::Toggle { .. }, OptionValue::Choice { .. }) => return,
        }
        let keys = self.s.keys.clone();
        let compare = self.comparing();
        self.replace_options(options, keys, compare);
    }

    /// `AGENT_SET_OPTION` (decision 4): checked against the held options,
    /// then sent with its key, checkpointed first; the current value is
    /// `OK` with nothing sent.
    pub(super) fn set_option(&mut self, id: String, value: OptionValue) -> Result<(), Refused> {
        let Phase::Ready { session } = &self.s.phase else {
            return Err(Refused::NotReady);
        };
        let session = session.clone();
        let Some(option) = self.s.transcript.options().iter().find(|option| option.id == id) else {
            return Err(Refused::NoSuchSessionOption { id });
        };
        let Some(key) = self.s.keys.get(&id) else {
            return Err(Refused::NoSuchSessionOption { id });
        };
        let current = match (&option.kind, &value) {
            (OptionControl::Select { current, choices }, OptionValue::Choice { value: chosen }) => {
                if !choices.iter().any(|choice| choice.value == *chosen) {
                    return Err(Refused::ChoiceNotOffered {
                        id,
                        value: chosen.clone(),
                    });
                }
                current == chosen
            }
            (OptionControl::Toggle { on }, OptionValue::Toggle { on: wanted }) => on == wanted,
            (OptionControl::Select { .. }, OptionValue::Toggle { .. })
            | (OptionControl::Toggle { .. }, OptionValue::Choice { .. }) => {
                return Err(Refused::ChoiceNotOffered {
                    id,
                    value: value_text(&value).to_owned(),
                });
            }
        };
        if current {
            return Ok(());
        }
        if self.s.rpc.setting() {
            return Err(Refused::OptionBusy);
        }
        let key = key.clone();
        let line = self.s.rpc.set_option(&session, &id, &key, &value);
        self.out.stdin.extend(line);
        self.mark(Moment::BeforeRequest);
        Ok(())
    }

    /// The answer to a set of option `id` to `value`: the agent's list, or
    /// for an empty answer by design the value set; the agent's error, or
    /// an answer Brindle can't read, is a notice and changes nothing.
    pub(super) fn option_set(&mut self, id: &str, value: &OptionValue, result: Answer<'_>) {
        // The options went with the agent that was asked.
        let Some(key) = self.s.keys.get(id).cloned() else {
            return;
        };
        let why = match result {
            Answer::Result(result) => match self.s.rpc.dialect().set_option_result(&key, &result) {
                Ok(Some(offered)) => {
                    let merged = self.s.rpc.dialect().merge_options(&self.held_options(), offered);
                    return self.offer_options(merged, self.comparing());
                }
                Ok(None) => return self.set_value(id, value),
                Err(_) => "its answer isn't one Brindle can read".to_owned(),
            },
            Answer::Error(error) => clean(&error.message),
            Answer::Unread(unread) => format!("its answer {}", unread.cause()),
        };
        self.not_changed(id, value, &why);
    }

    /// The notice for a set of option `id` to `value` that didn't take,
    /// because of `why`.
    pub(super) fn not_changed(&mut self, id: &str, value: &OptionValue, why: &str) {
        let (name, shown) = match self.s.transcript.options().iter().find(|option| option.id == id) {
            Some(option) => (option.name.clone(), shown_value(option, value)),
            None => (id.to_owned(), value_text(value).to_owned()),
        };
        self.notice(
            NoticeLevel::Warning, NoticeWeight::Normal,
            format!("the agent didn't change {name} to {shown}: {why}"),
        );
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{self, json};
    use brindle_transcript::{Continuation, MAX_PATH, SetsOption};


    use super::super::harness::*;
    use super::super::*;
    use super::*;

    // --- commands and options (agents-commands) -------------------------

    /// v1's `modes` in mode `current` of `default` and `plan`.
    fn modes_in(current: &str) -> Value {
        json!({"currentModeId": current, "availableModes": [
            {"id": "default", "name": "Default"},
            {"id": "plan", "name": "Plan", "description": "Plans first"}]})
    }

    /// The config options: a model select and a `fast` toggle.
    fn config_options(model: &str, fast: bool) -> Value {
        json!([
            {"id": "model", "name": "Model", "category": "model", "type": "select",
             "currentValue": model, "options": [
                {"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]},
            {"id": "fast", "name": "Fast", "category": "speed", "type": "boolean",
             "currentValue": fast}])
    }

    /// A start's answer for session `session` in mode `mode`, with the
    /// model `opus` and `fast` off.
    fn offering(session: &str, mode: &str) -> Value {
        json!({"sessionId": session, "modes": modes_in(mode),
               "configOptions": config_options("opus", false)})
    }

    fn commands_update(names: &[&str]) -> String {
        let commands: Vec<Value> = names
            .iter()
            .map(|name| json!({"name": name, "description": format!("Runs {name}"), "input": null}))
            .collect();
        update(json!({"sessionUpdate": "available_commands_update", "availableCommands": commands}))
    }

    fn choice(value: &str) -> OptionValue {
        OptionValue::Choice {
            value: value.into(),
        }
    }

    fn option_ids(agent: &Agent) -> Vec<&str> {
        agent
            .s
            .transcript
            .options()
            .iter()
            .map(|option| option.id.as_str())
            .collect()
    }

    fn current_of<'a>(agent: &'a Agent, id: &str) -> &'a OptionControl {
        &agent
            .s
            .transcript
            .options()
            .iter()
            .find(|option| option.id == id)
            .unwrap_or_else(|| panic!("no option {id}"))
            .kind
    }

    fn selected(value: &str) -> String {
        value.to_owned()
    }

    fn current_value(agent: &Agent, id: &str) -> String {
        match current_of(agent, id) {
            OptionControl::Select { current, .. } => current.clone(),
            OptionControl::Toggle { on } => on.to_string(),
        }
    }

    impl Agent {
        /// Ready in ACP session `s1` offering both continues, its
        /// `session/new` answered with [`offering`] in mode `mode`.
        fn with_options(mode: &str) -> Self {
            let mut agent = Self::new();
            agent.step(Input::Spawned);
            agent.feed(&initialized(1, both()));
            agent.feed(&result(2, offering("s1", mode)));
            agent
        }

        fn set(&mut self, option: &str, value: OptionValue) -> Output {
            self.cmd(Command::SetOption {
                option: option.into(),
                value,
            })
        }
    }

    #[test]
    fn a_starts_options_come_between_the_conversation_and_ready_with_no_notice() {
        let mut agent = Agent::new();
        agent.step(Input::Spawned);
        agent.feed(&initialized(1, both()));
        let out = agent.feed(&result(2, offering("s1", "default")));
        assert_eq!(shape(&out.events), ["conversation", "options 3", "agent ready"]);
        // The config options first, then the one made from the modes.
        assert_eq!(option_ids(&agent), ["model", "fast", "mode"]);
        // The mode's key is the dialect's own, which the reducer never names.
        assert!(!matches!(agent.s.keys["mode"], OptionKey::Config { .. }));
        assert_eq!(agent.s.keys["model"], OptionKey::Config { id: "model".into() });
        assert!(agent.notices().is_empty());
        assert_eq!(agent.s.modes, BTreeMap::from([("mode".into(), "default".into())]));
    }

    #[test]
    fn commands_sent_before_the_starts_answer_are_kept_and_an_equal_list_sends_nothing() {
        let mut agent = Agent::new();
        agent.step(Input::Spawned);
        agent.feed(&initialized(1, both()));
        // Copilot's, in `Phase::Creating`.
        let out = agent.feed(&commands_update(&["compact", "review"]));
        assert_eq!(shape(&out.events), ["commands 2"]);
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        assert_eq!(agent.s.transcript.commands().len(), 2);
        assert_eq!(agent.feed(&commands_update(&["compact", "review"])).events, []);
        let out = agent.feed(&commands_update(&["compact"]));
        assert_eq!(shape(&out.events), ["commands 1"]);
        assert!(agent.notices().is_empty());
    }

    #[test]
    fn untypeable_commands_and_those_past_the_bound_are_left_out_with_one_notice() {
        let mut agent = Agent::ready();
        let mut names: Vec<String> = ["", "two words", "a/b", "brindle:mode", "tab\tbed"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        names.push("n".repeat(MAX_OPTION_NAME + 1));
        names.extend((0..MAX_COMMANDS + 4).map(|n| format!("c{n}")));
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        agent.feed(&commands_update(&refs));
        let commands = agent.s.transcript.commands();
        assert_eq!(commands.len(), MAX_COMMANDS);
        assert_eq!(commands[0].name, "c0");
        assert_eq!(
            agent.notices(),
            [format!("the agent offered {} commands; {MAX_COMMANDS} are kept", refs.len())]
        );
        // An unreadable entry counts, a hint is cut and cleaned, and a
        // description is cut.
        let mut agent = Agent::ready();
        agent.feed(&update(json!({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": "plan", "description": "d".repeat(MAX_OPTION_DESCRIPTION + 9),
             "input": {"hint": format!("\u{7}{}", "h".repeat(MAX_OPTION_NAME))}},
            {"description": "no name"}]})));
        let command = &agent.s.transcript.commands()[0];
        assert_eq!(command.description.len(), MAX_OPTION_DESCRIPTION);
        let hint = command.hint.as_deref().unwrap_or_default();
        assert!(hint.starts_with('\u{FFFD}') && hint.len() <= MAX_OPTION_NAME, "{hint}");
        assert_eq!(agent.notices(), ["the agent offered 2 commands; 1 are kept"]);
    }

    /// `agents-transcript-verbosity` 2.1: the commands bound's notice is
    /// `detail` and a dropped line's is `normal`.
    #[test]
    fn the_commands_bound_is_a_detail_notice_and_a_dropped_line_is_normal() {
        let weights = |agent: &Agent| -> Vec<NoticeWeight> {
            agent
                .entries()
                .into_iter()
                .filter_map(|entry| match entry {
                    Entry::Notice { weight, .. } => Some(weight),
                    Entry::User { .. }
                    | Entry::Agent { .. }
                    | Entry::Thought { .. } | Entry::Relayed { .. }
                    | Entry::Tool { .. }
                    | Entry::Permission { .. }
                    | Entry::Question { .. }
                    | Entry::Failure(_)
                    | Entry::Compaction { .. } => None,
                })
                .collect()
        };
        let mut agent = Agent::ready();
        let names: Vec<String> = (0..MAX_COMMANDS + 4).map(|n| format!("c{n}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        agent.feed(&commands_update(&refs));
        assert_eq!(weights(&agent), [NoticeWeight::Detail]);
        agent.feed("hello world");
        agent.feed(&said("hi"));
        assert_eq!(weights(&agent), [NoticeWeight::Detail, NoticeWeight::Normal]);
    }

    #[test]
    fn options_past_their_bounds_are_left_out_and_their_texts_cut() {
        let mut agent = Agent::ready();
        let mut options: Vec<Value> = (0..MAX_OPTIONS + 2)
            .map(|n| json!({"id": format!("o{n}"), "name": format!("O{n}"), "type": "boolean", "currentValue": true}))
            .collect();
        options.insert(
            0,
            json!({"id": "x".repeat(MAX_OPTION_ID + 1), "name": "Long", "type": "boolean", "currentValue": true}),
        );
        let choices: Vec<Value> = (0..MAX_CHOICES + 3)
            .map(|n| {
                let name = if n == 0 { "n".repeat(MAX_OPTION_NAME * 2) } else { format!("C{n}") };
                json!({"value": format!("v{n}"), "name": name})
            })
            .collect();
        options.insert(
            1,
            json!({"id": "many", "name": "Many", "type": "select", "currentValue": "v0",
                   "description": "d".repeat(MAX_OPTION_DESCRIPTION * 2), "options": choices}),
        );
        agent.feed(&update(json!({"sessionUpdate": "config_option_update", "configOptions": options})));
        let held = agent.s.transcript.options();
        assert_eq!(held.len(), MAX_OPTIONS);
        assert_eq!(held[0].id, "many");
        assert_eq!(held[0].description.as_deref().map(str::len), Some(MAX_OPTION_DESCRIPTION));
        let OptionControl::Select { choices, .. } = &held[0].kind else {
            panic!("{:?}", held[0].kind);
        };
        assert_eq!(choices.len(), MAX_CHOICES);
        assert_eq!(choices[0].name.len(), MAX_OPTION_NAME);
        assert_eq!(agent.s.keys.len(), MAX_OPTIONS);
        assert_eq!(
            agent.notices(),
            [format!("the agent offered {} options; {MAX_OPTIONS} are kept", MAX_OPTIONS + 4)]
        );
        // A list too big for one event keeps what fits.
        let mut agent = Agent::ready();
        let huge: Vec<Value> = (0..MAX_OPTIONS)
            .map(|n| {
                let choices: Vec<Value> = (0..MAX_CHOICES)
                    .map(|c| json!({"value": format!("v{c}"), "name": "n".repeat(MAX_OPTION_NAME)}))
                    .collect();
                json!({"id": format!("o{n}"), "name": "O", "type": "select", "currentValue": "v0", "options": choices})
            })
            .chain([json!({"id": "small", "name": "S", "type": "boolean", "currentValue": true})])
            .collect();
        agent.feed(&update(json!({"sessionUpdate": "config_option_update", "configOptions": huge})));
        assert_eq!(option_ids(&agent), ["small"]);
        let encoded = serde_json::to_vec(&Event::Options {
            options: agent.s.transcript.options().to_vec(),
        })
        .unwrap_or_default();
        assert!(encoded.len() <= TEXT_CHUNK, "{}", encoded.len());
    }

    #[test]
    fn a_set_is_refused_with_its_reason_before_anything_is_sent() {
        let mut agent = Agent::new();
        agent.step(Input::Spawned);
        assert_eq!(agent.set("mode", choice("plan")).reply, Some(Err(Refused::NotReady)));
        let mut agent = Agent::with_options("default");
        let sent = agent.sent.len();
        let refusals = [
            ("speed", choice("x"), "the agent offers no option \"speed\""),
            ("model", choice("gpt-5"), "option \"model\" offers no choice \"gpt-5\""),
            ("fast", choice("on"), "option \"fast\" offers no choice \"on\""),
            ("mode", OptionValue::Toggle { on: true }, "option \"mode\" offers no choice \"true\""),
        ];
        for (option, value, text) in refusals {
            let out = agent.set(option, value);
            let Some(Err(refused)) = out.reply else {
                panic!("{option}: {:?}", out.reply);
            };
            assert_eq!(refused.to_string(), text);
            assert!(out.events.is_empty() && out.stdin.is_empty() && out.checkpoint.is_none());
        }
        // The current value is asked for: nothing is sent.
        let out = agent.set("model", choice("opus"));
        assert_eq!(out.reply, Some(Ok(())));
        assert!(out.stdin.is_empty());
        assert_eq!(agent.set("fast", OptionValue::Toggle { on: false }).reply, Some(Ok(())));
        assert_eq!(agent.sent.len(), sent);
        // One set out at a time.
        assert_eq!(agent.set("model", choice("sonnet")).reply, Some(Ok(())));
        let busy = agent.set("mode", choice("plan")).reply;
        assert_eq!(busy, Some(Err(Refused::OptionBusy)));
        assert_eq!(
            Refused::OptionBusy.to_string(),
            "an earlier change of an option hasn't been answered yet"
        );
    }

    #[test]
    fn a_config_options_set_sends_its_key_and_takes_the_agents_list_keeping_the_modes() {
        let mut agent = Agent::with_options("default");
        let out = agent.set("model", choice("sonnet"));
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
        let line = agent.last("session/set_config_option").clone();
        assert_eq!(
            line["params"],
            json!({"sessionId": "s1", "configId": "model", "value": "sonnet"})
        );
        // Nothing changes until the agent answers.
        assert_eq!(current_value(&agent, "model"), "opus");
        let id = line["id"].as_u64().expect("an id");
        let out = agent.feed(&result(id, json!({"configOptions": config_options("sonnet", false)})));
        assert_eq!(shape(&out.events), ["options 3"]);
        assert_eq!(current_value(&agent, "model"), selected("sonnet"));
        assert_eq!(option_ids(&agent), ["model", "fast", "mode"]);
        assert!(agent.notices().is_empty(), "a model change adds no notice");
        // A toggle's set names its type.
        agent.set("fast", OptionValue::Toggle { on: true });
        assert_eq!(
            agent.last("session/set_config_option")["params"],
            json!({"sessionId": "s1", "configId": "fast", "type": "boolean", "value": true})
        );
    }

    #[test]
    fn a_modes_set_takes_its_empty_answer_as_the_value_and_says_so() {
        let mut agent = Agent::with_options("default");
        agent.set("mode", choice("plan"));
        let line = agent.last("session/set_mode").clone();
        assert_eq!(line["params"], json!({"sessionId": "s1", "modeId": "plan"}));
        let out = agent.feed(&result(line["id"].as_u64().expect("an id"), json!({})));
        assert_eq!(shape(&out.events), ["options 3", "added notice"]);
        assert_eq!(current_value(&agent, "mode"), "plan");
        assert_eq!(agent.notices(), ["Mode: Plan"]);
        assert_eq!(agent.s.modes["mode"], "plan");
        // And so does the agent's own change of mode.
        let out = agent.feed(&update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "default"})));
        assert_eq!(shape(&out.events), ["options 3", "added notice"]);
        assert_eq!(agent.notices(), ["Mode: Plan", "Mode: Default"]);
        // A mode none of the choices names shows as itself.
        agent.feed(&update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "yolo"})));
        assert_eq!(agent.notices().last().map(String::as_str), Some("Mode: yolo"));
    }

    /// `agents-commands` task 1.5, over the captures of claude-code-acp
    /// 0.16.2's `session/set_model` (`claude-code-acp-0.16.2-set-model.log`
    /// and `-set-model-unlisted.log`, origin/capture/set-model 298eedb). The
    /// agent answers `{}` for a listed model and an unlisted one alike and
    /// sends no model update after; the unlisted one fails only at the next
    /// prompt, with `-32603`. Brindle sends the listed set as the capture did
    /// and takes the empty answer as the value; the unlisted one it refuses
    /// before anything is sent, so that failure never comes.
    #[test]
    fn claude_code_acps_empty_set_model_answer_sets_a_listed_model() {
        const LISTED: &str =
            include_str!("../../../tests/fixtures/acp/claude-code-acp-0.16.2-set-model.log");
        const UNLISTED: &str =
            include_str!("../../../tests/fixtures/acp/claude-code-acp-0.16.2-set-model-unlisted.log");
        for (capture, listed) in [(LISTED, true), (UNLISTED, false)] {
            let lines: Vec<(&str, Value)> = capture
                .lines()
                .map(|line| {
                    let (way, json) = line.split_once('\t').unwrap_or_else(|| panic!("{line}"));
                    (way, serde_json::from_str(json).unwrap_or_else(|e| panic!("{e}")))
                })
                .collect();
            let sent = |method: &str| {
                lines
                    .iter()
                    .find(|(way, line)| *way == "c>a" && line["method"] == method)
                    .map(|(_, line)| line.clone())
                    .unwrap_or_else(|| panic!("no {method}"))
            };
            let answer = |method: &str| {
                let id = sent(method)["id"].clone();
                lines
                    .iter()
                    .find(|(way, line)| *way == "a>c" && line["id"] == id && line.get("method").is_none())
                    .map(|(_, line)| line.clone())
                    .unwrap_or_else(|| panic!("no answer to {method}"))
            };
            let mut agent = Agent::new();
            agent.step(Input::Spawned);
            for method in ["initialize", "session/new"] {
                let id = agent.last(method)["id"].as_u64().expect("an id");
                agent.feed(&result(id, answer(method)["result"].clone()));
            }
            assert_eq!(current_value(&agent, "model"), "sonnet");
            // What the agent did: `{}` for the set, and no model update
            // between it and the prompt.
            assert_eq!(answer("session/set_model")["result"], json!({}));
            assert!(!lines.iter().any(|(_, line)| {
                let update = &line["params"]["update"]["sessionUpdate"];
                *update == "config_option_update" || *update == "current_model_update"
            }));
            let set = sent("session/set_model");
            let model = set["params"]["modelId"].as_str().expect("a model");
            let out = agent.set("model", choice(model));
            if listed {
                assert_eq!(out.reply, Some(Ok(())));
                let line = agent.last("session/set_model").clone();
                assert_eq!(line["params"], set["params"]);
                let id = line["id"].as_u64().expect("an id");
                agent.feed(&result(id, answer("session/set_model")["result"].clone()));
                assert_eq!(current_value(&agent, "model"), model);
                assert_eq!(answer("session/prompt")["result"]["stopReason"], "end_turn");
            } else {
                let Some(Err(refused)) = out.reply else {
                    panic!("{:?}", out.reply);
                };
                assert_eq!(refused.to_string(), format!("option \"model\" offers no choice \"{model}\""));
                assert!(out.stdin.is_empty());
                assert_eq!(current_value(&agent, "model"), "sonnet");
                assert_eq!(answer("session/prompt")["error"]["code"], -32603);
            }
        }
    }

    #[test]
    fn a_mode_update_changes_nothing_when_a_config_option_is_the_mode() {
        let mut agent = Agent::new();
        agent.step(Input::Spawned);
        agent.feed(&initialized(1, both()));
        agent.feed(&result(2, json!({"sessionId": "s1", "modes": modes_in("default"), "configOptions": [
            {"id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "default",
             "options": [{"value": "default", "name": "Default"}, {"value": "plan", "name": "Plan"}]}]})));
        assert_eq!(option_ids(&agent), ["mode"]);
        assert_eq!(agent.s.keys["mode"], OptionKey::Config { id: "mode".into() });
        let out = agent.feed(&update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"})));
        assert_eq!(out.events, []);
        // Its own update says the mode changed.
        let out = agent.feed(&update(json!({"sessionUpdate": "config_option_update", "configOptions": [
            {"id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "plan",
             "options": [{"value": "default", "name": "Default"}, {"value": "plan", "name": "Plan"}]}]})));
        assert_eq!(shape(&out.events), ["options 1", "added notice"]);
        assert_eq!(agent.notices(), ["Mode: Plan"]);
    }

    /// `agents-bounds-no-silent-loss` task 3.6: the modes last in effect
    /// stay within `MAX_OPTIONS` ids however often the agent renames its
    /// mode option, the current one always among them.
    #[test]
    fn a_mode_option_renamed_at_each_of_40_lists_keeps_the_modes_within_their_bound() {
        let mut agent = Agent::ready();
        for n in 0..40 {
            let id = format!("mode{n:02}");
            agent.feed(&update(json!({"sessionUpdate": "config_option_update", "configOptions": [
                {"id": id, "name": "Mode", "category": "mode", "type": "select", "currentValue": "plan",
                 "options": [{"value": "default", "name": "Default"}, {"value": "plan", "name": "Plan"}]}]})));
            assert!(agent.s.modes.len() <= MAX_OPTIONS, "list {n}: {}", agent.s.modes.len());
            assert_eq!(agent.s.modes.get(&id).map(String::as_str), Some("plan"), "list {n}");
        }
        assert_eq!(agent.s.modes.len(), MAX_OPTIONS);
    }

    #[test]
    fn the_agents_refusal_of_a_set_is_a_notice_and_the_options_stay() {
        let mut agent = Agent::with_options("default");
        agent.set("model", choice("sonnet"));
        let id = agent.last("session/set_config_option")["id"].as_u64().expect("an id");
        let before = agent.s.transcript.options().to_vec();
        let out = agent.feed(&error(id, -32602, "model unavailable"));
        assert_eq!(shape(&out.events), ["added notice"]);
        assert_eq!(agent.s.transcript.options(), before.as_slice());
        assert_eq!(agent.notices(), ["the agent didn't change Model to Sonnet: model unavailable"]);
        // The next set goes out.
        assert_eq!(agent.set("fast", OptionValue::Toggle { on: true }).reply, Some(Ok(())));
        let id = agent.last("session/set_config_option")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"nope": 1})));
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("the agent didn't change Fast to on: its answer isn't one Brindle can read")
        );
    }

    /// `agents-bounds-no-silent-loss` task 2.1.
    #[test]
    fn a_set_answer_too_long_or_unreadable_is_a_notice_saying_so() {
        let mut agent = Agent::with_options("default");
        agent.small_lines();
        let before = agent.s.transcript.options().to_vec();
        agent.set("model", choice("sonnet"));
        let id = agent.last("session/set_config_option")["id"].as_u64().expect("an id");
        agent.feed(&long_answer(id));
        assert_eq!(
            agent.notices(),
            [format!("the agent didn't change Model to Sonnet: its answer {}", long_cause(id))]
        );
        agent.set("fast", OptionValue::Toggle { on: true });
        let id = agent.last("session/set_config_option")["id"].as_u64().expect("an id");
        agent.feed(&bad_answer(id));
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("the agent didn't change Fast to on: its answer isn't one Brindle can read")
        );
        assert_eq!(agent.s.transcript.options(), before.as_slice());
    }

    #[test]
    fn every_stop_empties_both_lists_and_drops_a_set_out() {
        let stops: [fn(&mut Agent); 3] = [
            |agent| {
                agent.exit();
            },
            |agent| {
                agent.step(Input::Lost { message: "gone" });
            },
            |agent| {
                agent.step(Input::Fault {
                    reason: "bug".into(),
                });
            },
        ];
        for stop in stops {
            let mut agent = Agent::with_options("default");
            agent.feed(&commands_update(&["compact"]));
            agent.set("model", choice("sonnet"));
            let before = agent.events.len();
            stop(&mut agent);
            let emptied: Vec<String> = shape(&agent.events[before..])
                .into_iter()
                .filter(|kind| kind.starts_with("commands") || kind.starts_with("options"))
                .collect();
            assert_eq!(emptied, ["commands 0", "options 0"]);
            assert!(agent.s.keys.is_empty() && !agent.s.rpc.setting());
            // The mode last in effect is kept.
            assert_eq!(agent.s.modes["mode"], "default");
            assert_eq!(agent.set("model", choice("sonnet")).reply, Some(Err(Refused::NotReady)));
        }
        // A list held by nothing sends no event.
        let mut agent = Agent::ready();
        let before = agent.events.len();
        agent.exit();
        assert!(!shape(&agent.events[before..]).iter().any(|kind| kind.starts_with("options")));
    }

    #[test]
    fn a_refused_start_and_a_login_restart_empty_the_lists_and_a_login_keeps_them() {
        // A refused start: the commands sent while creating go.
        let mut agent = Agent::new();
        agent.step(Input::Spawned);
        agent.feed(&initialized(1, both()));
        agent.feed(&commands_update(&["compact"]));
        agent.feed(&error(2, -32603, "no"));
        assert!(agent.s.transcript.commands().is_empty());
        // A login demanded mid-conversation keeps them, refusing sets.
        let mut agent = Agent::new();
        agent.step(Input::Spawned);
        agent.feed(&initialized_with_methods(1, both()));
        agent.feed(&result(2, offering("s1", "default")));
        let id = agent.turn("one");
        agent.feed(&error(id, AUTH_REQUIRED, "expired"));
        assert!(matches!(agent.s.phase(), Phase::LoginRequired(_)));
        assert_eq!(agent.s.transcript.options().len(), 3);
        assert_eq!(agent.set("mode", choice("plan")).reply, Some(Err(Refused::NotReady)));
        // Its restart for a terminal login hangs the agent up: they go.
        let out = agent.step(Input::Restart);
        assert!(out.hang_up);
        assert!(agent.s.transcript.options().is_empty() && agent.s.keys.is_empty());
    }

    /// `agents-option-restore` decision 9: a mode the continued agent
    /// changed is set back, with no `Mode:` notice.
    #[test]
    fn a_continue_takes_its_answers_options_and_sets_back_a_mode_that_differs() {
        for (mode, set_back) in [("default", false), ("plan", true)] {
            let mut agent = Agent::with_options("default");
            let id = agent.turn("first");
            agent.end(id, "end_turn");
            agent.exit();
            let id = agent.restart();
            agent.feed(&initialized(id, resume_only()));
            let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
            let before = agent.events.len();
            let mut answer = offering("s1", mode);
            answer.as_object_mut().map(|answer| answer.remove("sessionId"));
            agent.feed(&result(resume, answer));
            let kinds = shape(&agent.events[before..]);
            assert_eq!(kinds[..2], ["conversation".to_owned(), "options 3".to_owned()], "{kinds:?}");
            assert_eq!(option_ids(&agent), ["model", "fast", "mode"]);
            if set_back {
                let set = agent.last("session/set_mode").clone();
                assert_eq!(set["params"]["modeId"], json!("default"));
                agent.feed(&result(set["id"].as_u64().expect("an id"), json!({})));
                assert!(agent.notices().contains(
                    &"the agent didn't keep the conversation's Mode; it was set back to Default".to_owned()
                ));
            }
            assert_eq!(current_value(&agent, "mode"), "default", "{mode}");
            assert!(matches!(agent.agent_state(), AgentState::Ready { .. }), "{mode}");
            assert!(agent.notices().iter().all(|text| !text.starts_with("Mode")), "{mode}");
        }
    }

    #[test]
    fn a_muted_loads_lists_apply_uncounted_with_no_mode_notice_and_its_answer_stands() {
        let mut agent = Agent::with_options("default");
        let id = agent.turn("first");
        agent.feed(&said("Done."));
        agent.end(id, "end_turn");
        agent.exit();
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        for line in [
            chunk("user_message_chunk", "first"),
            commands_update(&["compact"]),
            update(json!({"sessionUpdate": "config_option_update", "configOptions": config_options("sonnet", true)})),
            update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"})),
            update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "default"})),
            said("Done."),
        ] {
            agent.feed(&line);
        }
        assert_eq!(agent.s.transcript.commands().len(), 1);
        // The replay's config options, with no mode option yet to change.
        assert_eq!(option_ids(&agent), ["model", "fast"]);
        let mut answer = offering("s1", "plan");
        answer.as_object_mut().map(|answer| answer.remove("sessionId"));
        agent.feed(&result(id + 1, answer));
        assert_eq!(current_value(&agent, "model"), "opus");
        assert_eq!(current_value(&agent, "mode"), "plan");
        // The conversation's mode is set back (`agents-option-restore`).
        assert_eq!(agent.last("session/set_mode")["params"]["modeId"], json!("default"));
        agent.feed(&result(id + 2, json!({})));
        assert_eq!(
            agent.notices(),
            [
                "the agent was started again to continue the conversation".to_owned(),
                "conversation continued; the agent's replay of 2 updates wasn't shown".to_owned(),
                "the agent didn't keep the conversation's Mode; it was set back to Default".to_owned(),
            ]
        );
        assert_eq!(current_value(&agent, "mode"), "default");
    }

    #[test]
    fn a_shown_loads_mode_updates_add_no_notice() {
        let mut agent = Agent::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::Load), "0.3.0".into(), PathStyle::Posix);
        agent.step(Input::Spawned);
        agent.feed(&initialized(1, both()));
        agent.feed(&result(2, json!(null)));
        assert!(agent.notices().iter().all(|text| !text.starts_with("Mode")));
    }

    // --- AIR's recommendations (`agents-air-extensions` decision 4) -------

    fn choice_of(value: &str) -> OptionChoice {
        OptionChoice {
            value: value.into(),
            name: value.to_uppercase(),
            description: None,
            group: None,
            efforts: None,
            mode: None,
        }
    }

    fn select(id: &str, category: OptionCategory, current: &str, choices: Vec<OptionChoice>) -> SessionOption {
        SessionOption {
            id: id.into(),
            name: id.into(),
            description: None,
            category,
            kind: OptionControl::Select {
                current: current.into(),
                choices,
            },
            default: None,
            recommended: None,
        }
    }

    fn efforts(values: &[&str], recommended: &str) -> ChoiceEfforts {
        ChoiceEfforts {
            values: values.iter().map(|value| (*value).to_owned()).collect(),
            recommended: recommended.into(),
        }
    }

    fn offered(option: SessionOption) -> OfferedOption {
        OfferedOption {
            key: OptionKey::Config { id: option.id.clone() },
            option,
        }
    }

    #[test]
    fn a_recommendation_is_kept_only_when_it_names_a_kept_choice() {
        let mut model = select("model", OptionCategory::Model, "opus", vec![choice_of("opus"), choice_of("sonnet")]);
        model.recommended = Some("opus".into());
        let mut gone = model.clone();
        gone.id = "other".into();
        gone.recommended = Some("haiku".into());
        let (options, _) = bounded_options(vec![offered(model), offered(gone)]);
        assert_eq!(options[0].recommended.as_deref(), Some("opus"));
        assert_eq!(options[1].recommended, None);
    }

    #[test]
    fn efforts_are_kept_only_when_their_recommendation_is_one_of_them() {
        assert_eq!(bounded_efforts(efforts(&["low", "high"], "high")), Some(efforts(&["low", "high"], "high")));
        assert_eq!(bounded_efforts(efforts(&["low", "high"], "max")), None);
        let many: Vec<String> = (0..MAX_CHOICES + 5).map(|n| format!("e{n}")).collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        let kept = bounded_efforts(efforts(&refs, "e0")).expect("kept");
        assert_eq!(kept.values.len(), MAX_CHOICES);
        // Cut and cleaned alike, the recommendation still matches.
        let long = format!("\u{1b}{}", "x".repeat(FIELD_LIMIT));
        let kept = bounded_efforts(efforts(&[&long], &long)).expect("kept");
        assert!(kept.recommended.len() <= FIELD_LIMIT && kept.values == [kept.recommended.clone()]);
    }

    #[test]
    fn the_thought_levels_default_resolves_to_the_current_models_recommended_effort() {
        let mut opus = choice_of("opus");
        opus.efforts = Some(efforts(&["low", "medium", "high"], "high"));
        let mut haiku = choice_of("haiku");
        haiku.efforts = Some(efforts(&["low"], "low"));
        let model = select("model", OptionCategory::Model, "opus", vec![opus, haiku]);
        let effort = select(
            "effort",
            OptionCategory::ThoughtLevel,
            "default",
            vec![choice_of("default"), choice_of("low"), choice_of("high")],
        );
        let resolved = resolve_defaults(vec![model.clone(), effort.clone()]);
        assert_eq!(resolved[0].default, None);
        assert_eq!(
            resolved[1].default,
            Some(OptionDefault {
                choice: "default".into(),
                resolves_to: "high".into()
            })
        );
        // No `default` choice: unset.
        let mut plain = effort.clone();
        plain.kind = OptionControl::Select {
            current: "low".into(),
            choices: vec![choice_of("low"), choice_of("high")],
        };
        assert_eq!(resolve_defaults(vec![model.clone(), plain])[1].default, None);
        // A recommendation the option doesn't list: unset.
        let mut other = model.clone();
        other.kind = OptionControl::Select {
            current: "haiku".into(),
            choices: vec![{
                let mut haiku = choice_of("haiku");
                haiku.efforts = Some(efforts(&["minimal"], "minimal"));
                haiku
            }],
        };
        assert_eq!(resolve_defaults(vec![other, effort.clone()])[1].default, None);
        // No model with efforts: unset.
        assert_eq!(resolve_defaults(vec![effort])[0].default, None);
    }

    #[test]
    fn default_is_met_when_the_agent_dropped_its_row_for_a_recommendation() {
        let mut model = select("model", OptionCategory::Model, "opus", vec![choice_of("opus"), choice_of("sonnet")]);
        let default = choice("default");
        assert!(!default_met(&model, &default), "no recommendation");
        model.recommended = Some("opus".into());
        assert!(default_met(&model, &default));
        assert!(!default_met(&model, &choice("haiku")));
        assert!(!default_met(&model, &OptionValue::Toggle { on: true }));
        // The agent still lists `default`: an ordinary choice.
        let mut listed = model.clone();
        listed.kind = OptionControl::Select {
            current: "opus".into(),
            choices: vec![choice_of("default"), choice_of("opus")],
        };
        assert!(!default_met(&listed, &default));
    }

    /// The starting value `model = "default"` against an agent that
    /// dropped the row for its recommendation: met, nothing set or said.
    #[test]
    fn a_starting_default_model_is_met_by_the_recommendation() {
        let mut agent = Agent::new();
        agent.s = AgentSession::new("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix).with_starting(vec![
            brindle_remote_protocol::client::StartingOption {
                option: "model".into(),
                value: brindle_remote_protocol::client::StartingValue::Text { text: "default".into() },
            },
        ]);
        agent.step(Input::Spawned);
        agent.feed(&initialized(1, both()));
        agent.feed(&result(2, json!({"sessionId": "s1", "configOptions": [
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "opus",
             "_meta": {"jetbrains": {"air": {"version": 1, "recommendedValue": "opus"}}},
             "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]}]})));
        assert!(matches!(agent.s.phase(), Phase::Ready { .. }), "{:?}", agent.s.phase());
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
        assert!(!agent.sent_methods().contains(&"session/set_config_option"));
        // Without the recommendation, it is reported as before.
        let mut agent = Agent::new();
        agent.s = AgentSession::new("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix).with_starting(vec![
            brindle_remote_protocol::client::StartingOption {
                option: "model".into(),
                value: brindle_remote_protocol::client::StartingValue::Text { text: "default".into() },
            },
        ]);
        agent.step(Input::Spawned);
        agent.feed(&initialized(1, both()));
        agent.feed(&result(2, json!({"sessionId": "s1", "configOptions": config_options("opus", false)})));
        assert_eq!(agent.notices().len(), 1, "{:?}", agent.notices());
    }

    /// A kept `default` is met the same way (`resolve_kept`).
    #[test]
    fn a_kept_default_is_met_by_the_recommendation() {
        let mut model = select("model", OptionCategory::Model, "opus", vec![choice_of("opus")]);
        model.recommended = Some("opus".into());
        let kept = KeptValue {
            id: "model".into(),
            name: "Model".into(),
            value: choice("default"),
            shown: "Default".into(),
        };
        assert_eq!(super::super::restore::resolve_kept(&[model.clone()], &kept), Ok(true));
        model.recommended = None;
        assert!(super::super::restore::resolve_kept(&[model], &kept).is_err());
    }

    #[test]
    fn a_skill_marks_path_is_bounded() {
        let commands = bounded_commands(vec![SlashCommand {
            name: "pdf".into(),
            description: "Reads PDFs".into(),
            hint: None,
            skill: Some(SkillMark { path: format!("/s/\u{1b}{}", "p".repeat(MAX_PATH)) }),
            sets: None,
            prefix: false,
        }]);
        let path = &commands[0].skill.as_ref().expect("a mark").path;
        assert!(path.len() <= MAX_PATH && path.contains('\u{fffd}'), "{}", path.len());
    }

    /// A command's option is kept within an option id's and a choice
    /// value's bounds; past them it is left out and the command kept
    /// (`agents-air-codex`, decision 5).
    #[test]
    fn a_commands_option_is_kept_within_the_option_bounds() {
        let plan = |option: String, value: &str, reset: Option<&str>| SlashCommand {
            name: "plan".into(),
            description: "Turn plan mode on.".into(),
            hint: None,
            skill: None,
            sets: Some(SetsOption {
                option,
                value: value.into(),
                reset: reset.map(str::to_owned),
            }),
            prefix: false,
        };
        let kept = bounded_commands(vec![plan("collaboration_mode".into(), "plan", Some("default"))]);
        assert_eq!(kept[0].sets.as_ref().map(|sets| sets.option.as_str()), Some("collaboration_mode"));
        for command in [
            plan("x".repeat(MAX_OPTION_ID + 1), "plan", None),
            plan("c".into(), "pl\u{7}an", None),
            plan("c".into(), "plan", Some(&"d".repeat(MAX_OPTION_ID + 1))),
        ] {
            let kept = bounded_commands(vec![command]);
            assert_eq!(kept.len(), 1, "the command is kept");
            assert_eq!(kept[0].sets, None);
        }
    }

    #[test]
    fn a_set_out_at_an_exit_is_forgotten_and_its_late_answer_changes_nothing() {
        let mut agent = Agent::with_options("default");
        agent.set("mode", choice("plan"));
        let id = agent.last("session/set_mode")["id"].as_u64().expect("an id");
        agent.exit();
        assert_eq!(agent.feed(&result(id, json!({}))), Output::default());
        assert!(agent.s.transcript.options().is_empty());
    }
}
