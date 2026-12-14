//! Slash commands and session options (OpenSpec change `agents-commands`):
//! the completion list and its keys, and the option commands.

use crate::agent::commands::{
    self, ClearOffer, Completion, CompletionAction, CompletionKey, Local, OptionItem, Pick, Stage, ZoneOffers, ZoneRun,
};
use crate::agent::transcript::{AgentState, OptionCategory, OptionControl, SessionOption};
use crate::agent_options::RememberedValue;
use crate::config::OptionSetting;
use brindle_remote_protocol::client::OptionValue;

use super::ChatModel;
use super::phase::AgentPhase;

/// How far a clear sent from this zone has got (OpenSpec change
/// `agents-clear-rename`): while it is under way `/clear` isn't offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ClearProgress {
    None,
    /// Sent, not answered yet.
    Asked,
    /// The server took it: it ends with the cut, or when the agent next
    /// settles (ready, exited, failed or lost) without one.
    Accepted,
}

/// Whether the agent changing from `before` to `now` ends an accepted
/// clear that brought no cut: it settled again, or ended.
pub(super) fn settles_clear(before: &AgentPhase, now: &AgentState) -> bool {
    let settled = match now {
        AgentState::Ready { .. } | AgentState::Exited { .. } | AgentState::Failed { .. } | AgentState::Lost { .. } => true,
        AgentState::Starting { .. }
        | AgentState::LoginRequired { .. }
        | AgentState::LoggingIn { .. }
        | AgentState::Choosing { .. } => false,
    };
    settled && *before != AgentPhase::Live(now.clone())
}

/// What a key the completion list takes does (OpenSpec change
/// `agents-commands`, decision 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyOutcome {
    /// The list changed (its highlight, or it was dismissed): redraw it.
    Redraw,
    /// Put this text in the input, the cursor at this byte.
    Text(String, usize),
    /// Ask the server to set option `option` (named `name`) to `value`,
    /// the input emptied.
    Set { option: String, name: String, value: OptionValue },
    /// A file couldn't be attached (OpenSpec change `agents-file-mentions`):
    /// the notice line's words, the text kept.
    Refused(String),
    /// Run a zone command typed in full (OpenSpec change
    /// `agents-exit-command`): the input emptied.
    Zone(ZoneRun),
}

impl ChatModel {
    /// What submitting `text` does when it is an option command of this
    /// session's (`commands::local_command`).
    pub fn local(&self, text: &str) -> Option<Local> {
        commands::local_command(text, &self.options, &self.commands, self.zone_offers())
    }

    /// Which of `/clear` and `/rename` the zone offers now (OpenSpec
    /// change `agents-clear-rename`, decisions 6 and 7).
    pub fn zone_offers(&self) -> ZoneOffers {
        let clear = match (self.clears, self.clear) {
            (false, _) => ClearOffer::NotOnServer,
            (true, ClearProgress::Asked | ClearProgress::Accepted) => ClearOffer::UnderWay,
            (true, ClearProgress::None) => ClearOffer::Offered,
        };
        ZoneOffers {
            clear,
            rename: commands::rename_route(self.session.conversation(), &self.commands),
            goal: super::goal_on(self.goal()),
        }
    }

    /// Whether the session's core takes `AGENT_CLEAR`, as its link last
    /// said; the list follows.
    pub fn set_clears(&mut self, clears: bool) {
        if self.clears != clears {
            self.clears = clears;
            self.refresh_completion();
        }
    }

    /// A clear sent from here is under way.
    pub fn clearing(&self) -> bool {
        self.clear != ClearProgress::None
    }

    /// The session's options.
    pub fn options(&self) -> &[SessionOption] {
        &self.options
    }

    /// The options under the prompt input.
    pub fn option_items(&self) -> Vec<OptionItem> {
        commands::option_items(&self.options)
    }

    /// The set `agent_next_mode` asks for, if there is one.
    pub fn next_mode(&self) -> Option<(String, String, OptionValue)> {
        let (option, value) = commands::next_mode(&self.options)?;
        let name = self.option_name(&option);
        Some((option, name, value))
    }

    /// Whether the session offers options (`agent_options` is listed), and
    /// a mode option `agent_next_mode` can step.
    pub fn has_options(&self) -> (bool, bool) {
        (!self.options.is_empty(), commands::next_mode(&self.options).is_some())
    }

    /// Option `id`'s name, else the id.
    pub fn option_name(&self, id: &str) -> String {
        self.options.iter().find(|option| option.id == id).map_or_else(|| id.to_string(), |option| option.name.clone())
    }

    /// The set choosing `value` from select option `id`'s menu under the
    /// input asks for: the option's name and the value, when `value` is
    /// one of its choices.
    pub fn footer_choice(&self, id: &str, value: &str) -> Option<(String, OptionValue)> {
        // The menu's rule (OpenSpec change `agents-ui-reference-gaps`): the
        // checked choice asks nothing.
        let option = self.options.iter().find(|option| option.id == id)?;
        commands::chosen(option, value).map(|value| (option.name.clone(), value))
    }

    /// The set a press on option `id` under the input asks for, when it is
    /// a toggle: the other value. `None` for a select, whose choices show.
    pub fn footer_flip(&self, id: &str) -> Option<(String, OptionValue)> {
        let option = self.options.iter().find(|option| option.id == id)?;
        match &option.kind {
            OptionControl::Toggle { on } => Some((option.name.clone(), OptionValue::Toggle { on: !on })),
            OptionControl::Select { .. } => None,
        }
    }

    /// The prompt input's text and cursor (a byte) changed: the completion
    /// list follows, unless an input method composes (it is left as it
    /// is). True when the list changed.
    pub fn typed(&mut self, text: &str, cursor: usize, composing: bool) -> bool {
        if composing || (self.draft.0 == text && self.draft.1 == cursor) {
            return false;
        }
        self.draft = (text.to_string(), cursor.min(text.len()));
        let before = self.completion.clone();
        self.refresh_completion();
        before != self.completion
    }

    /// The list for the draft as it is: none while dismissed, the
    /// highlight kept on the same row while the list's stage and word stay.
    /// The slash list comes first; else an `@` word's files
    /// (`model/mention.rs`).
    pub(super) fn refresh_completion(&mut self) {
        let (text, cursor) = (&self.draft.0, self.draft.1);
        if !commands::in_command(text, cursor) {
            self.dismissed = false;
        }
        let offers = self.zone_offers();
        let slash = if self.dismissed { None } else { commands::completion(text, cursor, &self.commands, &self.options, offers) };
        let fresh = match slash {
            Some(slash) => {
                self.follow_mention(true);
                Some(slash)
            }
            None => self.follow_mention(self.dismissed),
        };
        self.completion = match (fresh, self.completion.take()) {
            (Some(mut fresh), Some(old)) if fresh.stage == old.stage && fresh.query == old.query => {
                if let Some(at) = old.items.get(old.highlighted).and_then(|kept| fresh.items.iter().position(|i| i == kept)) {
                    fresh.highlighted = at;
                }
                Some(fresh)
            }
            (fresh, _) => fresh,
        };
    }

    /// The completion list while it shows.
    pub fn completion(&self) -> Option<&Completion> {
        self.completion.as_ref()
    }

    /// A key the list takes while it shows; `None` with no list.
    pub fn completion_key(&mut self, key: CompletionKey) -> Option<KeyOutcome> {
        let completion = self.completion.as_ref()?;
        let (len, highlighted) = (completion.items.len(), completion.highlighted);
        let action = commands::completion_key(key, completion);
        match action {
            CompletionAction::Previous | CompletionAction::Next => {
                let moved = commands::moved(highlighted, len, action == CompletionAction::Next);
                if let Some(completion) = &mut self.completion {
                    completion.highlighted = moved;
                }
                Some(KeyOutcome::Redraw)
            }
            CompletionAction::Dismiss => {
                match completion.stage {
                    Stage::Files { .. } => {
                        let start = completion.range.start;
                        self.dismiss_mention(start);
                    }
                    Stage::Commands | Stage::Choices { .. } => {
                        self.dismissed = true;
                        self.completion = None;
                    }
                }
                Some(KeyOutcome::Redraw)
            }
            CompletionAction::Run => {
                let command = commands::typed_in_full(completion)?;
                self.completion = None;
                self.refusal = None;
                Some(KeyOutcome::Zone(command.run(None)))
            }
            CompletionAction::Accept | CompletionAction::Set => self.take(highlighted),
            CompletionAction::Write => self.write_choice(),
        }
    }

    /// Row `label` of the list was pressed: taken as enter takes the
    /// highlighted one. `None` when no row has it now.
    pub fn suggestion_pressed(&mut self, label: &str) -> Option<KeyOutcome> {
        let item = self.completion.as_ref()?.items.iter().position(|item| item.label == label)?;
        self.take(item)
    }

    /// Item `item` taken: a command's name written into the text, or a
    /// choice set.
    fn take(&mut self, item: usize) -> Option<KeyOutcome> {
        let completion = self.completion.as_ref()?;
        let suggestion = completion.items.get(item)?;
        match (&completion.stage, &suggestion.pick) {
            (Stage::Choices { option, .. }, Pick::Choice { value }) => {
                let (option, value) = (option.clone(), value.clone());
                let name = self.option_name(&option);
                self.completion = None;
                Some(KeyOutcome::Set { option, name, value })
            }
            (Stage::Commands, Pick::Command { .. }) => {
                let (text, cursor) = commands::accept(&self.draft.0, completion, item)?;
                self.typed(&text, cursor, false);
                Some(KeyOutcome::Text(text, cursor))
            }
            (Stage::Files { .. }, Pick::File { path }) => {
                let (path, range) = (path.clone(), completion.range.clone());
                Some(self.take_file(&path, range))
            }
            // Never built: each stage lists its own picks.
            (Stage::Commands, Pick::Choice { .. } | Pick::File { .. })
            | (Stage::Choices { .. }, Pick::Command { .. } | Pick::File { .. })
            | (Stage::Files { .. }, Pick::Command { .. } | Pick::Choice { .. }) => None,
        }
    }

    /// Tab in the second stage: the highlighted choice's name written in.
    pub fn write_choice(&mut self) -> Option<KeyOutcome> {
        let completion = self.completion.as_ref()?;
        let (text, cursor) = commands::accept(&self.draft.0, completion, completion.highlighted)?;
        self.typed(&text, cursor, false);
        Some(KeyOutcome::Text(text, cursor))
    }

    /// The person asked for option `option` to be set to `value` (OpenSpec
    /// change `agents-option-memory`, decision 2): pending until the
    /// agent's options show it current.
    pub fn choose_option(&mut self, option: &str, value: OptionValue) {
        self.chosen.choose(option, value);
    }

    /// The person's choices waiting for the agent, for the tests.
    #[cfg(test)]
    pub(super) fn chosen(&self) -> &Chosen {
        &self.chosen
    }

    /// What the change just folded means for the pending choices: while
    /// the agent is ready, each its options show current is remembered;
    /// once it stopped, they go.
    pub(super) fn settle_chosen(&mut self) -> Vec<RememberedValue> {
        match self.session.phase() {
            AgentPhase::Live(AgentState::Ready { .. }) => self.chosen.confirmed(&self.options),
            AgentPhase::Live(AgentState::Exited { .. } | AgentState::Failed { .. } | AgentState::Lost { .. })
            | AgentPhase::NotStarted(_)
            | AgentPhase::Lost { .. }
            | AgentPhase::Broken { .. } => {
                self.chosen.clear();
                Vec::new()
            }
            AgentPhase::Connecting
            | AgentPhase::Live(
                AgentState::Starting { .. }
                | AgentState::LoginRequired { .. }
                | AgentState::LoggingIn { .. }
                | AgentState::Choosing { .. },
            ) => Vec::new(),
        }
    }

    /// A new conversation began in the zone: no earlier choice waits.
    pub(super) fn drop_chosen(&mut self) {
        self.chosen.clear();
    }
}

/// The person's option choices waiting for the agent to show them current
/// (OpenSpec change `agents-option-memory`, decision 2): at most one per
/// option, a later choice replacing an earlier one, so a confirmed choice
/// can't also be pending.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chosen {
    /// `(option id, value sent)`, in the order chosen.
    pending: Vec<(String, OptionValue)>,
}

impl Chosen {
    /// Option `option` was asked to be `value`, over any earlier choice of
    /// it.
    pub fn choose(&mut self, option: &str, value: OptionValue) {
        self.pending.retain(|(id, _)| id != option);
        self.pending.push((option.to_string(), value));
    }

    /// The agent stopped, or a new conversation began.
    pub fn clear(&mut self) {
        self.pending.clear();
    }

    /// The choices waiting.
    #[cfg(test)]
    pub fn pending(&self) -> &[(String, OptionValue)] {
        &self.pending
    }

    /// The choices `options` (the agent's, as it holds them now) show
    /// current, as the values to remember, in the order chosen; each is no
    /// longer pending. A choice its options show otherwise stays: the
    /// agent may not have taken it yet, and the agent's own change never
    /// clears it.
    pub fn confirmed(&mut self, options: &[SessionOption]) -> Vec<RememberedValue> {
        let mut confirmed = Vec::new();
        self.pending.retain(|(id, value)| {
            let Some(option) = options.iter().find(|option| option.id == *id) else { return true };
            if !is_current(option, value) {
                return true;
            }
            confirmed.extend(RememberedValue::checked(remembered_key(options, option), remembered_setting(value)));
            false
        });
        confirmed
    }
}

/// Whether `option` shows `value` current.
fn is_current(option: &SessionOption, value: &OptionValue) -> bool {
    match (&option.kind, value) {
        (OptionControl::Select { current, .. }, OptionValue::Choice { value }) => current == value,
        (OptionControl::Toggle { on }, OptionValue::Toggle { on: sent }) => on == sent,
        (OptionControl::Select { .. }, OptionValue::Toggle { .. })
        | (OptionControl::Toggle { .. }, OptionValue::Choice { .. }) => false,
    }
}

/// The key a profile would write for `option`, one of `options` (OpenSpec
/// change `agents-option-memory`, decision 5): its category's word
/// (`mode`, `model`, `model_config`, `thought_level`) when it is the first
/// of that category, which the server's matching finds first, else its
/// id. So a remembered value merges with a profile's `mode = "plan"`, and
/// reaches the same option on an agent that renamed its id.
pub fn remembered_key(options: &[SessionOption], option: &SessionOption) -> String {
    let word = match &option.category {
        OptionCategory::Mode => Some("mode"),
        OptionCategory::Model => Some("model"),
        OptionCategory::ModelConfig => Some("model_config"),
        OptionCategory::ThoughtLevel => Some("thought_level"),
        OptionCategory::Other { .. } => None,
    };
    let first = options.iter().find(|other| other.category == option.category).is_some_and(|first| first.id == option.id);
    match word {
        Some(word) if first => word.to_string(),
        Some(_) | None => option.id.clone(),
    }
}

/// The value remembered for a set of `value` (decision 5): a select's
/// choice value exactly, which the server matches first, and a toggle's
/// on or off.
pub fn remembered_setting(value: &OptionValue) -> OptionSetting {
    match value {
        OptionValue::Choice { value } => OptionSetting::Text(value.clone()),
        OptionValue::Toggle { on } => OptionSetting::Flag(*on),
    }
}

#[cfg(test)]
mod tests {
    use crate::agent::transcript::Event;
    use super::super::prompt::Why;

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    /// `agents-commands` 6.1a: an option command is Brindle's, set at once
    /// during a turn too; a bare one asks for the choices; a choice the
    /// option lacks keeps the text with its reason; whitespace before a
    /// command the agent's goes without it.
    #[test]
    fn an_option_command_is_brindles_and_the_rest_go_to_the_agent() {
        let mut zone = with_lists();
        zone.feed(&[turn(TurnState::Working)]);
        let set = zone.model.submit("/model sonnet", false);
        assert_eq!(
            set,
            Submit::Set { option: "model".into(), name: "Model".into(), value: OptionValue::Choice { value: "sonnet".into() } }
        );
        assert_eq!(zone.model.submit("/mode", false), Submit::Choose { option: "mode".into() });
        assert_eq!(zone.model.submit("/model gpt", false), Submit::Nothing(Why::NoSuchChoice));
        assert_eq!(zone.model.refusal(), Some("Model has no choice \"gpt\""));
        assert_eq!(zone.model.submit("/model gpt", true), Submit::Nothing(Why::Composing), "composing");
        zone.feed(&[turn(TurnState::Idle)]);
        assert_eq!(zone.model.submit("  /compact now", false), Submit::Send("/compact now".into()));
        assert_eq!(zone.model.refusal(), None);
        assert_eq!(zone.model.submit("  plain", false), Submit::Send("  plain".into()), "not a command: as typed");
    }

    /// `agents-commands` 6.1: the list follows the text, its keys move,
    /// accept and dismiss, a press takes a row, composition leaves it
    /// alone, and a choice taken asks for the set.
    #[test]
    fn the_completion_list_follows_the_text_and_takes_its_keys() {
        let mut zone = with_lists();
        assert_eq!(zone.model.completion_key(CompletionKey::Down), None, "no list, no key");
        assert!(zone.model.typed("/", 1, false));
        assert_eq!(zone.model.completion().map(|c| c.items.len()), Some(6), "two commands, three options, /exit");
        assert!(!zone.model.typed("/c", 2, true), "composing leaves it");
        assert!(zone.model.typed("/co", 3, false));
        assert_eq!(zone.model.completion_key(CompletionKey::Down), Some(KeyOutcome::Redraw));
        assert_eq!(zone.model.completion().map(|c| c.highlighted), Some(1));
        assert_eq!(zone.model.completion_key(CompletionKey::Enter), Some(KeyOutcome::Text("/context ".into(), 9)));
        assert!(zone.model.completion().is_none(), "the command's words take no list");
        zone.model.typed("/co", 3, false);
        assert_eq!(zone.model.completion_key(CompletionKey::Escape), Some(KeyOutcome::Redraw));
        assert!(zone.model.completion().is_none());
        zone.model.typed("/com", 4, false);
        assert!(zone.model.completion().is_none(), "dismissed while the word is a command");
        zone.model.typed("", 0, false);
        zone.model.typed("/mo", 3, false);
        assert!(zone.model.completion().is_some(), "dismissal ends with the command word");
        assert_eq!(zone.model.suggestion_pressed("/model"), Some(KeyOutcome::Text("/model ".into(), 7)));
        let choices = zone.model.completion().expect("the model's choices");
        assert_eq!(choices.highlighted, 0, "on the current choice, opus");
        assert_eq!(zone.model.completion_key(CompletionKey::Tab), Some(KeyOutcome::Text("/model Opus".into(), 11)));
        zone.model.typed("/model ", 7, false);
        zone.model.completion_key(CompletionKey::Down);
        assert_eq!(
            zone.model.completion_key(CompletionKey::Enter),
            Some(KeyOutcome::Set {
                option: "model".into(),
                name: "Model".into(),
                value: OptionValue::Choice { value: "sonnet".into() }
            })
        );
        assert_eq!(zone.model.suggestion_pressed("/nothing"), None);
    }

    /// `agents-exit-command` 2.1, 2.2: `/exit` is Brindle's whatever the
    /// state of the turn, `/exit now` keeps its text with the reason, a
    /// composition takes enter first, a two-line text is a prompt, and the
    /// list's enter runs it typed in full while a press only writes it.
    #[test]
    fn exit_is_a_zone_command_in_the_submit_and_the_list() {
        let mut zone = with_lists();
        assert_eq!(zone.model.submit("/exit", false), Submit::Zone(ZoneRun::Exit));
        assert_eq!(zone.model.submit("  /brindle:exit ", false), Submit::Zone(ZoneRun::Exit));
        zone.feed(&[turn(TurnState::Working)]);
        assert_eq!(zone.model.submit("/exit", false), Submit::Zone(ZoneRun::Exit), "during a turn too");
        assert_eq!(zone.model.submit("/exit now", false), Submit::Nothing(Why::TakesNothing));
        assert_eq!(zone.model.refusal(), Some("/exit takes nothing after it"));
        assert_eq!(zone.model.submit("/exit", true), Submit::Nothing(Why::Composing));
        assert_eq!(zone.model.submit("/exit", false), Submit::Zone(ZoneRun::Exit));
        assert_eq!(zone.model.refusal(), None, "cleared");
        zone.feed(&[turn(TurnState::Idle)]);
        assert_eq!(zone.model.submit("/exit\nthen more", false), Submit::Send("/exit\nthen more".into()));

        assert!(zone.model.typed("/ex", 3, false));
        assert_eq!(zone.model.completion_key(CompletionKey::Enter), Some(KeyOutcome::Text("/exit ".into(), 6)), "partial: name");
        zone.model.typed("/exit", 5, false);
        assert_eq!(zone.model.completion_key(CompletionKey::Enter), Some(KeyOutcome::Zone(ZoneRun::Exit)));
        assert!(zone.model.completion().is_none());
        zone.model.typed("", 0, false); // The entity empties the draft.
        zone.model.typed("/exit", 5, false);
        assert_eq!(zone.model.completion_key(CompletionKey::Tab), Some(KeyOutcome::Text("/exit ".into(), 6)));
        zone.model.typed("/e", 2, false);
        assert_eq!(zone.model.suggestion_pressed("/exit"), Some(KeyOutcome::Text("/exit ".into(), 6)), "a press never runs");
    }

    fn rows(model: &ChatModel) -> Vec<String> {
        model.completion().map(|list| list.items.iter().map(|item| item.label.clone()).collect()).unwrap_or_default()
    }

    /// `agents-clear-rename` 4.2: `/clear` is offered with the server's
    /// `clear`, is Brindle's during a turn too (the entity asks first), and
    /// isn't while one is under way: from its sending to the cut, or to the
    /// agent settling without one.
    #[test]
    fn clear_follows_the_server_and_a_clear_under_way() {
        let mut zone = with_lists();
        assert_eq!(zone.model.submit("/clear", false), Submit::Nothing(Why::NoClear));
        assert_eq!(zone.model.refusal(), Some("this server can't clear a conversation"));
        zone.model.typed("/cl", 3, false);
        assert!(rows(&zone.model).is_empty(), "not listed");
        zone.model.set_clears(true);
        assert_eq!(rows(&zone.model), ["/clear"], "listed once the server takes it");
        assert_eq!(zone.model.completion_key(CompletionKey::Tab), Some(KeyOutcome::Text("/clear ".into(), 7)));
        zone.model.typed("/clear", 6, false);
        assert_eq!(zone.model.completion_key(CompletionKey::Enter), Some(KeyOutcome::Zone(ZoneRun::Clear)));
        assert_eq!(zone.model.submit("/clear", false), Submit::Zone(ZoneRun::Clear));
        assert_eq!(zone.model.refusal(), None);
        assert_eq!(zone.model.submit("/clear all", false), Submit::Nothing(Why::TakesNothing));
        zone.feed(&[turn(TurnState::Working)]);
        assert_eq!(zone.model.submit("/clear", false), Submit::Zone(ZoneRun::Clear), "during a turn");

        zone.model.typed("/cl", 3, false);
        zone.model.sent(5, Sent::Clear);
        assert!(zone.model.clearing());
        assert!(rows(&zone.model).is_empty(), "not listed while under way");
        assert_eq!(zone.model.submit("/clear", false), Submit::Nothing(Why::NoClear));
        assert_eq!(zone.model.refusal(), Some("a clear is under way"));
        assert_eq!(
            zone.model.replied(5, Err("session 2: a clear is under way".into())),
            Replied::ClearRefused("the conversation wasn't cleared: a clear is under way".into())
        );
        assert!(!zone.model.clearing());
        assert_eq!(rows(&zone.model), ["/clear"]);

        // Taken: under way until the cut.
        zone.feed(&[added(1, Entry::User { text: "hi".into(), attachments: Vec::new(), point: None })]);
        zone.model.sent(6, Sent::Clear);
        assert_eq!(zone.model.replied(6, Ok(())), Replied::Nothing);
        zone.feed(&[agent_state(AgentState::Starting { stage: crate::agent::transcript::StartStage::Opening })]);
        assert!(zone.model.clearing(), "the new conversation opens");
        zone.feed(&[Event::Cleared { through: EntryId(1), listed: false }, ready()]);
        assert!(!zone.model.clearing(), "the cut ends it");
        assert!(zone.model.list.entries().is_empty());

        // Taken, and the agent settles with no cut (a lost answer).
        zone.model.sent(7, Sent::Clear);
        zone.model.replied(7, Ok(()));
        zone.feed(&[agent_state(AgentState::Starting { stage: crate::agent::transcript::StartStage::Opening })]);
        zone.feed(&[ready()]);
        assert!(!zone.model.clearing(), "settled");
        // One that couldn't go ends at once.
        assert_eq!(
            zone.model.not_sent(Sent::Clear, NotSent::LinkDown),
            Replied::ClearRefused(format!("the conversation wasn't cleared: {LINK_DOWN}"))
        );
        assert!(!zone.model.clearing());
    }

    /// `agents-clear-rename` 4.2: `/rename TITLE` by the title when the
    /// conversation takes one, by the agent's own command (as a prompt is,
    /// so a full queue keeps it), else the agent's text; `/rename` alone
    /// asks for the title.
    #[test]
    fn rename_goes_by_title_by_the_agents_command_or_as_the_agents_text() {
        let mut zone = with_lists();
        assert_eq!(zone.model.submit("/rename Build", false), Submit::Send("/rename Build".into()), "neither: the agent's text");
        assert_eq!(zone.model.submit("/brindle:rename Build", false), Submit::Nothing(Why::NoRename));
        assert_eq!(zone.model.refusal(), Some("this agent can't rename its conversation"));
        zone.model.typed("/ren", 4, false);
        assert!(rows(&zone.model).is_empty());

        zone.feed(&[session_info(None, None, true)]);
        assert_eq!(rows(&zone.model), ["/rename"], "the list follows the conversation");
        assert_eq!(zone.model.completion_key(CompletionKey::Enter), Some(KeyOutcome::Text("/rename ".into(), 8)), "enter writes it");
        assert_eq!(zone.model.submit("/rename  Build fix", false), Submit::Zone(ZoneRun::Rename(Some("Build fix".into()))));
        assert_eq!(zone.model.submit("/rename", false), Submit::Zone(ZoneRun::Rename(None)));
        zone.feed(&[turn(TurnState::Working), queue(Slot::Waiting { text: "next".into(), attachments: Vec::new() })]);
        assert_eq!(
            zone.model.submit("/rename Build", false),
            Submit::Zone(ZoneRun::Rename(Some("Build".into()))),
            "a title takes no turn"
        );

        // By the agent's command: a prompt, which a full queue keeps.
        let rename = SlashCommand { name: "rename".into(), description: "Rename".into(), hint: Some("new name".into()), skill: None, sets: None, prefix: false };
        zone.feed(&[session_info(None, None, false), Event::Commands { commands: vec![rename] }]);
        assert_eq!(zone.model.zone_offers().rename, Some(crate::agent::commands::RenameRoute::AgentCommand));
        assert_eq!(zone.model.submit("/rename Build", false), Submit::Nothing(Why::AlreadyQueued));
        assert_eq!(zone.model.refusal(), Some(super::super::prompt::ALREADY_QUEUED));
        zone.feed(&[turn(TurnState::Idle), queue(Slot::Empty)]);
        assert_eq!(zone.model.submit("/rename Build", false), Submit::Zone(ZoneRun::Rename(Some("Build".into()))));
        zone.model.typed("/ren", 4, false);
        assert_eq!(rows(&zone.model), ["/rename"], "Brindle's, the agent's row hidden");
    }

    /// A set's answer: an OK changes nothing until the agent's options do;
    /// the server's refusal is the notice's text, an unsent set the
    /// input's.
    #[test]
    fn a_set_options_answer() {
        let mut zone = with_lists();
        zone.model.sent(3, Sent::SetOption { name: "Model".into() });
        assert_eq!(zone.model.replied(3, Ok(())), Replied::Nothing);
        zone.model.sent(4, Sent::SetOption { name: "Model".into() });
        assert_eq!(
            zone.model.replied(4, Err("session 2: an earlier change of an option hasn't been answered yet".into())),
            Replied::OptionRefused("Model wasn't changed: an earlier change of an option hasn't been answered yet".into())
        );
        assert_eq!(zone.model.refusal(), None, "not beside the input");
        assert_eq!(zone.model.not_sent(Sent::SetOption { name: "Model".into() }, NotSent::Gone), Replied::Nothing);
        assert_eq!(zone.model.refusal(), Some(UNSENT));
        assert_eq!(zone.model.footer_flip("fast"), Some(("Fast \"mode\"".into(), OptionValue::Toggle { on: true })));
        assert_eq!(zone.model.footer_flip("model"), None, "a select's choices show");
        assert_eq!(zone.model.has_options(), (true, true));
        assert_eq!(
            zone.model.next_mode(),
            Some(("mode".into(), "Mode".into(), OptionValue::Choice { value: "plan".into() }))
        );
        // The agent stopped: both lists go.
        zone.feed(&[Event::Commands { commands: vec![] }, Event::Options { options: vec![] }]);
        assert_eq!(zone.model.has_options(), (false, false));
        assert!(zone.model.option_items().is_empty());
    }

    fn option(id: &str, category: OptionCategory, kind: OptionControl) -> SessionOption {
        SessionOption { id: id.into(), name: id.into(), description: None, category, kind, default: None, recommended: None }
    }

    fn select(id: &str, category: OptionCategory, current: &str) -> SessionOption {
        option(id, category, OptionControl::Select { current: current.into(), choices: Vec::new() })
    }

    fn other(name: &str) -> OptionCategory {
        OptionCategory::Other { name: name.into() }
    }

    /// `agents-option-memory` 2.2, over the captured agents' options
    /// (`every_captured_session_holds_its_agents_options_and_commands` in
    /// the remote agent): the first of a category by its word, the rest
    /// and the agents' own by id.
    #[test]
    fn a_remembered_key_is_the_category_word_for_the_first_of_it_else_the_id() {
        let claude = [
            select("model", OptionCategory::Model, "opus"),
            select("effort", OptionCategory::ThoughtLevel, "high"),
            select("fast", other("speed"), "off"),
            select("mode", OptionCategory::Mode, "default"),
        ];
        let keys: Vec<String> = claude.iter().map(|option| remembered_key(&claude, option)).collect();
        assert_eq!(keys, ["model", "thought_level", "fast", "mode"]);
        let codex = [
            select("model", OptionCategory::Model, "gpt-5"),
            select("reasoning_effort", OptionCategory::ThoughtLevel, "medium"),
            select("mode", OptionCategory::Mode, "auto"),
            select("collaboration_mode", other("collaboration_mode"), "off"),
            select("context", OptionCategory::ModelConfig, "long"),
        ];
        let keys: Vec<String> = codex.iter().map(|option| remembered_key(&codex, option)).collect();
        assert_eq!(keys, ["model", "thought_level", "mode", "collaboration_mode", "model_config"]);
        let two_modes = [select("mode", OptionCategory::Mode, "a"), select("approval", OptionCategory::Mode, "b")];
        assert_eq!(remembered_key(&two_modes, &two_modes[1]), "approval", "a second of one category: its id");
        let allow_all = [option("allow_all", other("permissions"), OptionControl::Toggle { on: false })];
        assert_eq!(remembered_key(&allow_all, &allow_all[0]), "allow_all");
    }

    #[test]
    fn a_remembered_setting_is_the_choice_value_or_the_toggle() {
        assert_eq!(remembered_setting(&OptionValue::Choice { value: "claude-opus-4".into() }), OptionSetting::Text("claude-opus-4".into()));
        assert_eq!(remembered_setting(&OptionValue::Toggle { on: true }), OptionSetting::Flag(true));
    }

    /// The zone's options as `with_lists` sends them, the model `model`,
    /// and fast `fast`.
    fn options_now(zone: &Zone, model: &str, fast: bool) -> Event {
        let mut options = zone.model.options().to_vec();
        for option in &mut options {
            match &mut option.kind {
                OptionControl::Select { current, .. } if option.id == "model" => *current = model.into(),
                OptionControl::Toggle { on } => *on = fast,
                OptionControl::Select { .. } => {}
            }
        }
        Event::Options { options }
    }

    fn remembered(key: &str, value: OptionSetting) -> RememberedValue {
        RememberedValue { key: key.into(), value }
    }

    /// `agents-option-memory` 2.3: a choice is remembered once the
    /// agent's options show it current, and only then.
    #[test]
    fn a_choice_is_remembered_when_the_agents_options_show_it() {
        let mut zone = with_lists();
        zone.model.choose_option("model", OptionValue::Choice { value: "sonnet".into() });
        zone.model.choose_option("fast", OptionValue::Toggle { on: true });
        assert!(zone.feed(&[turn(TurnState::Working)]).remembered.is_empty(), "not shown yet");
        let absorbed = zone.feed(&[options_now(&zone, "sonnet", false)]);
        assert_eq!(absorbed.remembered, [remembered("model", OptionSetting::Text("sonnet".into()))]);
        assert_eq!(zone.model.chosen().pending(), [("fast".to_string(), OptionValue::Toggle { on: true })]);
        let absorbed = zone.feed(&[options_now(&zone, "sonnet", true)]);
        assert_eq!(absorbed.remembered, [remembered("fast", OptionSetting::Flag(true))]);
        assert!(zone.feed(&[options_now(&zone, "sonnet", true)]).remembered.is_empty(), "remembered once");
    }

    /// The agent's own change is never remembered, and never clears a
    /// choice; a later choice of the same option replaces the earlier.
    #[test]
    fn the_agents_own_change_is_not_a_choice() {
        let mut zone = with_lists();
        assert!(zone.feed(&[options_now(&zone, "sonnet", true)]).remembered.is_empty(), "nothing chosen");
        zone.model.choose_option("model", OptionValue::Choice { value: "opus".into() });
        assert!(zone.feed(&[options_now(&zone, "sonnet", true)]).remembered.is_empty(), "not taken yet");
        assert_eq!(zone.model.chosen().pending().len(), 1, "still waiting");
        zone.model.choose_option("model", OptionValue::Choice { value: "sonnet".into() });
        assert_eq!(zone.model.chosen().pending(), [("model".to_string(), OptionValue::Choice { value: "sonnet".into() })]);
        let absorbed = zone.feed(&[options_now(&zone, "opus", true)]);
        assert!(absorbed.remembered.is_empty(), "the earlier choice was replaced");
        let absorbed = zone.feed(&[options_now(&zone, "sonnet", true)]);
        assert_eq!(absorbed.remembered, [remembered("model", OptionSetting::Text("sonnet".into()))]);
    }

    /// The agent stopping and a new conversation each clear a choice;
    /// nothing is remembered while the agent isn't ready.
    #[test]
    fn a_stop_or_a_new_conversation_clears_a_choice() {
        let mut zone = with_lists();
        zone.model.choose_option("model", OptionValue::Choice { value: "sonnet".into() });
        let exited = agent_state(AgentState::Exited { code: Some(0), stderr: String::new() });
        zone.feed(&[exited]);
        assert!(zone.model.chosen().pending().is_empty(), "the agent stopped");

        let mut zone = with_lists();
        zone.model.choose_option("model", OptionValue::Choice { value: "sonnet".into() });
        zone.feed(&[agent_state(AgentState::Starting { stage: Default::default() })]);
        assert_eq!(zone.model.chosen().pending().len(), 1, "starting keeps it");
        assert!(zone.feed(&[options_now(&zone, "sonnet", false)]).remembered.is_empty(), "not while starting");
        zone.model.respawning();
        assert!(zone.model.chosen().pending().is_empty(), "a new conversation");
    }
}
