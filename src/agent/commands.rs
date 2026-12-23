//! An agent zone's slash commands and session options (OpenSpec change
//! `agents-commands`, design decision 6): what a prompt beginning with `/`
//! is ([`command_text`]), the commands of Brindle's own that set an option
//! ([`option_commands`]), the list shown above the prompt input while a
//! command word is typed ([`completion`]) and its keys
//! ([`completion_key`]), what a submit does before anything is sent
//! ([`local_command`]), the options under the input ([`option_items`]),
//! the next mode ([`next_mode`]) and the options palette's rows
//! ([`options_palette`]).
//!
//! Pure: values in, values out. The session's lists come from the server
//! as the transcript's `Commands` and `Options` events; nothing here is
//! shown as changed until the server says it is.

use std::ops::Range;

use brindle_ui::filter::fuzzy_match;

use crate::agent::transcript::{
    Conversation, ModeKind, OptionCategory, OptionChoice, OptionControl, SessionOption, SetsOption, SlashCommand,
};
use crate::palette_rows::{PaletteGroup, PaletteRow};
use brindle_remote_protocol::client::OptionValue;

/// What every option command's long name starts with: `/brindle:model` is
/// always Brindle's, whatever the agent offers (the server leaves out an
/// agent's command whose name starts with it).
pub const LONG_PREFIX: &str = "brindle:";

/// A command of Brindle's own that acts on the zone (OpenSpec changes
/// `agents-exit-command` and `agents-clear-rename`), typed as `/NAME` or
/// `/brindle:NAME`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneCommand {
    /// Closes the zone and ends its agent, as Close Zone does.
    Exit,
    /// Starts a new conversation with the running agent.
    Clear,
    /// Renames the conversation, in the agent's own list too.
    Rename,
}

/// What a zone command takes after its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    Nothing,
    /// The rest of its line, trimmed.
    Line,
}

/// A zone command to carry out, with what it took: only a rename carries a
/// title (`types R6`), none when `/rename` came alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZoneRun {
    Exit,
    Clear,
    Rename(Option<String>),
}

/// How `/rename` renames the agent's conversation (decision 7): by
/// `AGENT_SET_TITLE` when the conversation takes a title, else by sending
/// the agent its own `rename` command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameRoute {
    Title,
    AgentCommand,
}

/// The way `/rename` renames the conversation, when it can: by title when
/// the conversation takes one (`retitle`), else by the agent's own command
/// named `rename`; `None` with neither.
pub fn rename_route(conversation: Option<&Conversation>, agent: &[SlashCommand]) -> Option<RenameRoute> {
    if conversation.is_some_and(|conversation| conversation.retitle) {
        Some(RenameRoute::Title)
    } else if agent.iter().any(|command| command.name == ZoneCommand::Rename.name()) {
        Some(RenameRoute::AgentCommand)
    } else {
        None
    }
}

/// What a prompt or `/clear` is refused with while a message given to the
/// running turn waits for the agent's answer (OpenSpec change
/// `agents-prompt-ghost-text-send-now`).
pub const WITH_AGENT: &str = "the queued message is with the agent, which hasn't said whether it took it";

/// Whether `/clear` is offered (decision 6): yes, or why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClearOffer {
    Offered,
    /// The core's `WELCOME` had no `clear`.
    NotOnServer,
    /// A clear is under way.
    UnderWay,
    /// A message given to the running turn waits for the agent's answer,
    /// which the core refuses a clear until (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`).
    MessageWithAgent,
}

/// Which of the zone commands that may not be offered are offered now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoneOffers {
    pub clear: ClearOffer,
    pub rename: Option<RenameRoute>,
    /// The agent holds a goal that isn't complete: its `/goal` reads `On`
    /// (OpenSpec change `agents-air-background-work`, decision 12).
    pub goal: bool,
}

impl ZoneOffers {
    /// Neither `/clear` nor `/rename`: a server that can't clear, and a
    /// conversation that can't be renamed; no goal.
    pub const NONE: ZoneOffers = ZoneOffers { clear: ClearOffer::NotOnServer, rename: None, goal: false };

    /// Whether `command` is offered: listed, and run when typed.
    pub fn offers(self, command: ZoneCommand) -> bool {
        match command {
            ZoneCommand::Exit => true,
            ZoneCommand::Clear => self.clear == ClearOffer::Offered,
            ZoneCommand::Rename => self.rename.is_some(),
        }
    }

    /// Why `command`, which isn't offered, can't run.
    fn unoffered(self, command: ZoneCommand) -> Option<Unoffered> {
        match command {
            ZoneCommand::Exit => None,
            ZoneCommand::Clear => match self.clear {
                ClearOffer::Offered => None,
                ClearOffer::NotOnServer => Some(Unoffered::NoServerClear),
                ClearOffer::UnderWay => Some(Unoffered::ClearUnderWay),
                ClearOffer::MessageWithAgent => Some(Unoffered::MessageWithAgent),
            },
            ZoneCommand::Rename => self.rename.is_none().then_some(Unoffered::NoRename),
        }
    }
}

/// Why a zone command typed isn't run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unoffered {
    NoServerClear,
    ClearUnderWay,
    MessageWithAgent,
    NoRename,
}

impl Unoffered {
    pub fn reason(self) -> &'static str {
        match self {
            Self::NoServerClear => "this server can't clear a conversation",
            Self::ClearUnderWay => "a clear is under way",
            Self::MessageWithAgent => WITH_AGENT,
            Self::NoRename => "this agent can't rename its conversation",
        }
    }
}

impl ZoneCommand {
    pub const ALL: [ZoneCommand; 3] = [ZoneCommand::Exit, ZoneCommand::Clear, ZoneCommand::Rename];

    /// The short name, after the `/`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Exit => "exit",
            Self::Clear => "clear",
            Self::Rename => "rename",
        }
    }

    /// The long name, which is always Brindle's.
    pub fn long(self) -> &'static str {
        match self {
            Self::Exit => "brindle:exit",
            Self::Clear => "brindle:clear",
            Self::Rename => "brindle:rename",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Exit => "Close this zone and end its agent",
            Self::Clear => "Start a new conversation with this agent",
            Self::Rename => "Rename this conversation",
        }
    }

    /// The input hint its row shows.
    pub fn hint(self) -> Option<&'static str> {
        match self {
            Self::Exit | Self::Clear => None,
            Self::Rename => Some("<title>"),
        }
    }

    pub fn takes(self) -> Takes {
        match self {
            Self::Exit | Self::Clear => Takes::Nothing,
            Self::Rename => Takes::Line,
        }
    }

    /// What it runs as with `line` after it (one that takes nothing is
    /// never given one).
    pub fn run(self, line: Option<&str>) -> ZoneRun {
        match self {
            Self::Exit => ZoneRun::Exit,
            Self::Clear => ZoneRun::Clear,
            Self::Rename => ZoneRun::Rename(line.map(str::to_string)),
        }
    }

    /// Whether `word` (what follows the `/`) names this command.
    fn named(self, word: &str) -> bool {
        word == self.name() || word == self.long()
    }
}

/// Whose command a completion row names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandBy {
    Agent,
    /// One of the agent's skills (OpenSpec change `agents-air-extensions`,
    /// decision 9): an agent command listed under `Skills`.
    Skill,
    /// Brindle's own option command.
    Option,
    /// Brindle's own zone command.
    Zone(ZoneCommand),
}

impl CommandBy {
    /// Whether the command is Brindle's, which a row marks.
    pub fn is_brindle(self) -> bool {
        match self {
            Self::Agent | Self::Skill => false,
            Self::Option | Self::Zone(_) => true,
        }
    }

    fn is_skill(self) -> bool {
        match self {
            Self::Skill => true,
            Self::Agent | Self::Option | Self::Zone(_) => false,
        }
    }
}

/// The text a prompt's command starts at: from its first character that
/// isn't whitespace, when that is `/`; `None` for any other prompt, which
/// is sent exactly as typed (the user, 2026-11-25: an accidental space
/// mustn't change behaviour).
pub fn command_text(text: &str) -> Option<&str> {
    let trimmed = text.trim_start();
    trimmed.starts_with('/').then_some(trimmed)
}

/// One option's command of Brindle's own: the option whose id is `option`,
/// typed as `/NAME` or `/brindle:NAME` (`long`). `shadowed`: the agent
/// offers a command named `name`, so only the long name reaches this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionCommand {
    pub option: String,
    pub name: String,
    pub long: String,
    pub shadowed: bool,
}

impl OptionCommand {
    /// Whether `word` (what follows the `/`) names this command: its long
    /// name always, its short name unless the agent's command holds it.
    fn named(&self, word: &str) -> bool {
        word == self.long || (!self.shadowed && word == self.name)
    }
}

/// An option's command name: its name in lower case, each run of
/// characters other than ASCII letters and digits one `-`, trimmed
/// (`Reasoning effort` → `reasoning-effort`).
pub fn command_name(option_name: &str) -> String {
    let mut name = String::new();
    for c in option_name.chars() {
        if c.is_ascii_alphanumeric() {
            name.push(c.to_ascii_lowercase());
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    while name.ends_with('-') {
        name.pop();
    }
    name
}

/// One command per option, in the options' order: an option whose name
/// gives an empty command name is skipped, a second of the same name gets
/// `-2` (a third `-3`), and one whose name an agent's command holds is
/// shadowed. A zone command's name counts as taken.
pub fn option_commands(options: &[SessionOption], agent: &[SlashCommand]) -> Vec<OptionCommand> {
    let mut out: Vec<OptionCommand> = Vec::new();
    for option in options {
        let base = command_name(&option.name);
        if base.is_empty() {
            continue;
        }
        let mut name = base.clone();
        let mut n = 2;
        while out.iter().any(|command| command.name == name) || ZoneCommand::ALL.iter().any(|zone| zone.name() == name) {
            name = format!("{base}-{n}");
            n += 1;
        }
        let shadowed = agent.iter().any(|command| command.name == name);
        out.push(OptionCommand { option: option.id.clone(), long: format!("{LONG_PREFIX}{name}"), name, shadowed });
    }
    out
}

/// The shown value of `option`: its current choice's name (the value
/// itself when no choice has it), or `on`/`off`.
pub fn current_label(option: &SessionOption) -> String {
    match &option.kind {
        OptionControl::Select { current, choices } => {
            choices.iter().find(|choice| choice.value == *current).map_or_else(|| current.clone(), |c| c.name.clone())
        }
        OptionControl::Toggle { on } => on_off(*on).to_string(),
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// An option as its button and its menu show it (OpenSpec change
/// `agents-ui-reference-gaps`, decisions 6 to 8): its name as the label, its
/// shown value, and its menu's rows, the shown choice checked. A toggle's
/// menu is `On` and `Off`, valued `on` and `off`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownOption {
    pub label: String,
    pub value: String,
    pub menu: Vec<MenuRow>,
    /// How the value is drawn (OpenSpec change `agents-air-extensions`,
    /// G22).
    pub tone: ValueTone,
}

/// How an option button's value is drawn: as usual, or in the destructive
/// colour while the current mode's kind is full access (OpenSpec change
/// `agents-air-extensions`, decision 9, approved gap G22).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ValueTone {
    #[default]
    Plain,
    Destructive,
}

/// The tone of a select's value whose current choice is `current` among
/// `choices`: destructive while that choice is a full access mode.
fn value_tone(choices: &[OptionChoice], current: &str) -> ValueTone {
    match choices.iter().find(|choice| choice.value == current).and_then(|choice| choice.mode) {
        Some(ModeKind::FullAccess) => ValueTone::Destructive,
        Some(ModeKind::Standard | ModeKind::Plan | ModeKind::AutoReview) | None => ValueTone::Plain,
    }
}

/// A select's resolved default (decision 7): the choice standing for the
/// agent's default and the one it resolves to, when the agent says and the
/// second is one of its choices.
fn resolved<'a>(option: &'a SessionOption, choices: &[OptionChoice]) -> Option<(&'a str, &'a str)> {
    let default = option.default.as_ref()?;
    choices
        .iter()
        .any(|choice| choice.value == default.resolves_to)
        .then_some((default.choice.as_str(), default.resolves_to.as_str()))
}

/// What `option`'s button and menu show: with a resolved default, the menu
/// leaves the stand-in out and, while it is current, the button reads the
/// choice it resolves to, checked; otherwise as the agent lists them. An
/// on/off option reads `On` or `Off`.
pub fn shown_option(option: &SessionOption) -> ShownOption {
    let mut tone = ValueTone::Plain;
    let (value, mut menu) = match &option.kind {
        OptionControl::Select { current, choices } => {
            let resolved = resolved(option, choices);
            let checked = match resolved {
                Some((stand_in, to)) if stand_in == current => to,
                Some(_) | None => current.as_str(),
            };
            let kept: Vec<OptionChoice> = choices
                .iter()
                .filter(|choice| resolved.is_none_or(|(stand_in, _)| choice.value != stand_in))
                .cloned()
                .collect();
            let value = choices.iter().find(|choice| choice.value == checked).map_or_else(|| checked.to_string(), |c| c.name.clone());
            tone = value_tone(choices, checked);
            (value, menu_rows(&kept, checked))
        }
        OptionControl::Toggle { on } => {
            let row = |state: bool| MenuRow::Choice {
                value: on_off(state).to_string(),
                name: if state { "On" } else { "Off" }.to_string(),
                description: None,
                current: state == *on,
                recommended: false,
            };
            (if *on { "On" } else { "Off" }.to_string(), vec![row(true), row(false)])
        }
    };
    // The agent's recommendation marks its item (G21).
    if let Some(recommended) = &option.recommended {
        for row in &mut menu {
            match row {
                MenuRow::Choice { value, recommended: mark, .. } => *mark = value == recommended,
                MenuRow::Group(_) => {}
            }
        }
    }
    ShownOption { label: option.name.clone(), value, menu, tone }
}

/// The set a choice of `option`'s menu asks for (`on` or `off` for an
/// on/off option): none for the checked one, or one the menu doesn't hold.
pub fn chosen(option: &SessionOption, value: &str) -> Option<OptionValue> {
    let shown = shown_option(option);
    let row = shown.menu.iter().find_map(|row| match row {
        MenuRow::Choice { value: own, current, .. } if own == value => Some(*current),
        MenuRow::Choice { .. } | MenuRow::Group(_) => None,
    })?;
    if row {
        return None;
    }
    Some(match &option.kind {
        OptionControl::Select { .. } => OptionValue::Choice { value: value.to_string() },
        OptionControl::Toggle { .. } => OptionValue::Toggle { on: value == on_off(true) },
    })
}

/// What the completion list shows: an agent's or an option's command
/// names, or one option's choices after its command and a space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    Commands,
    /// The choices of option `option`, typed as `/command`.
    Choices { command: String, option: String },
    /// The files in the session's directory an `@` word names (OpenSpec
    /// change `agents-file-mentions`); `partial` when the search that
    /// found them was stopped by a bound.
    Files { partial: bool },
}

/// What a row of the list stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// A command, as its row names it (`brindle:model` included), and whose
    /// it is.
    Command { name: String, by: CommandBy },
    /// One of the option's choices.
    Choice { value: OptionValue },
    /// A file, relative to the session's directory with `/`.
    File { path: String },
}

/// A row of the completion list: its label, the command's input hint and
/// its description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub label: String,
    pub hint: Option<String>,
    pub description: Option<String>,
    pub pick: Pick,
    /// An agent command that sets an option the option holds now (OpenSpec
    /// change `agents-air-codex`, decision 5): drawn with `On`.
    pub on: bool,
}

/// The option agent command `command` sets and the action, when the
/// session has it (OpenSpec change `agents-air-codex`, decision 5): a
/// select whose choices hold the value, and the reset value when one is
/// given. `None` for any other command.
fn sets_option<'a>(command: &'a SlashCommand, options: &'a [SessionOption]) -> Option<(&'a SessionOption, &'a SetsOption)> {
    let sets = command.sets.as_ref()?;
    let option = options.iter().find(|option| option.id == sets.option)?;
    let OptionControl::Select { choices, .. } = &option.kind else { return None };
    let offered = |value: &str| choices.iter().any(|choice| choice.value == value);
    (offered(&sets.value) && sets.reset.as_deref().is_none_or(offered)).then_some((option, sets))
}

/// Whether agent command `command` sets an option the session has, which
/// holds the command's value now.
fn sets_on(command: &SlashCommand, options: &[SessionOption]) -> bool {
    sets_option(command, options)
        .is_some_and(|(option, sets)| matches!(&option.kind, OptionControl::Select { current, .. } if *current == sets.value))
}

/// Whether agent command `command` reads `On` for the goal (OpenSpec
/// change `agents-air-background-work`, decision 12): it is `/goal`, the
/// start of a prompt (AIR's `prefixPrompt`), and the agent holds a goal
/// that isn't complete.
fn goal_on(command: &SlashCommand, offers: ZoneOffers) -> bool {
    command.prefix && command.name == GOAL_COMMAND && offers.goal
}

/// The agent command that sets the goal, `/goal`.
const GOAL_COMMAND: &str = "goal";

/// How many of `commands` set an option the session has: the dump's
/// `sets=`.
pub fn setting_commands(commands: &[SlashCommand], options: &[SessionOption]) -> usize {
    commands.iter().filter(|command| sets_option(command, options).is_some()).count()
}

/// The completion list: its stage, the word or the rest of the line typed
/// (`query`), the text's bytes a choice replaces, its rows (never empty)
/// and the highlighted one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub stage: Stage,
    pub query: String,
    pub range: Range<usize>,
    pub items: Vec<Suggestion>,
    pub highlighted: usize,
    /// The headings its rows are grouped under.
    pub groups: Groups,
}

/// The headings of the completion list's rows (OpenSpec change
/// `agents-air-extensions`, decision 9): none, or, when the commands
/// shown hold both commands and the agent's skills, the commands under
/// `Commands` and the skills, from row `skills` on, under `Skills`. The
/// highlight moves across them as across one list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Groups {
    #[default]
    None,
    CommandsAndSkills { skills: usize },
}

impl Groups {
    /// The headings and the row each starts at, in order.
    pub fn headings(self) -> Vec<(&'static str, usize)> {
        match self {
            Self::None => Vec::new(),
            Self::CommandsAndSkills { skills } => vec![("Commands", 0), ("Skills", skills)],
        }
    }
}

/// `items` grouped (decision 9): when both commands and skills are among
/// them, the commands first and then the skills, each in the order given,
/// with their headings; otherwise as given, with none.
fn grouped(items: Vec<Suggestion>) -> (Vec<Suggestion>, Groups) {
    let skill = |item: &Suggestion| matches!(item.pick, Pick::Command { by, .. } if by.is_skill());
    let (skills, commands): (Vec<Suggestion>, Vec<Suggestion>) = items.into_iter().partition(skill);
    if skills.is_empty() || commands.is_empty() {
        let mut items = commands;
        items.extend(skills);
        return (items, Groups::None);
    }
    let at = commands.len();
    let mut items = commands;
    items.extend(skills);
    (items, Groups::CommandsAndSkills { skills: at })
}

impl Completion {
    /// The dump's `--- completion` line and one row per item, as palette
    /// rows print (`label  hint  description`).
    pub fn lines(&self) -> String {
        let mut out = String::from("--- completion");
        match &self.stage {
            Stage::Commands => {}
            Stage::Choices { command, .. } => out.push_str(&format!(" command={command:?}")),
            Stage::Files { .. } => out.push_str(" files"),
        }
        out.push_str(&format!(" query={:?} highlighted={}", self.query, self.highlighted));
        if let Stage::Files { partial: true } = self.stage {
            out.push_str(" partial");
        }
        out.push('\n');
        for item in &self.items {
            let mark = match &item.pick {
                Pick::Command { by, .. } if by.is_brindle() => "  (Brindle)",
                // A command whose option holds its value (`agents-air-codex`).
                Pick::Command { .. } if item.on => "  (On)",
                Pick::Command { .. } | Pick::Choice { .. } | Pick::File { .. } => "",
            };
            let row = format!(
                "{}  {}  {}{mark}",
                item.label,
                item.hint.as_deref().unwrap_or(""),
                item.description.as_deref().unwrap_or("")
            );
            out.push_str(row.trim_end());
            out.push('\n');
        }
        out
    }
}

/// Where a prompt's command line is in `text`: the `/`'s byte, the end of
/// the command word and the end of the line.
fn command_line(text: &str) -> Option<(usize, usize, usize)> {
    let slash = text.len() - command_text(text)?.len();
    let line_end = text[slash..].find('\n').map_or(text.len(), |at| slash + at);
    let word_end = text[slash..line_end].find(char::is_whitespace).map_or(line_end, |at| slash + at);
    Some((slash, word_end, line_end))
}

/// Whether the cursor at byte `cursor` is in a command word or the rest of
/// its line: where a dismissed list stays dismissed.
pub fn in_command(text: &str, cursor: usize) -> bool {
    command_line(text).is_some_and(|(slash, _, line_end)| cursor > slash && cursor <= line_end)
}

/// How well `query` matches any of `names`: 0 for a prefix (ignoring
/// case), 1 for a fuzzy match, `None` for none.
fn rank<'a>(query: &str, names: impl IntoIterator<Item = &'a str> + Clone) -> Option<u8> {
    let lower = query.trim().to_lowercase();
    if names.clone().into_iter().any(|name| name.to_lowercase().starts_with(&lower)) {
        Some(0)
    } else if names.into_iter().any(|name| fuzzy_match(query, name)) {
        Some(1)
    } else {
        None
    }
}

/// The items in rank order, prefix matches first, each group in the order
/// given.
fn ranked<T>(items: impl IntoIterator<Item = (Option<u8>, T)>) -> Vec<T> {
    let mut kept: Vec<(u8, T)> = items.into_iter().filter_map(|(rank, item)| rank.map(|rank| (rank, item))).collect();
    kept.sort_by_key(|(rank, _)| *rank);
    kept.into_iter().map(|(_, item)| item).collect()
}

/// The option of `options` that the command word `word` names, with its
/// command.
fn named_option<'a>(
    word: &str,
    options: &'a [SessionOption],
    agent: &[SlashCommand],
) -> Option<(OptionCommand, &'a SessionOption)> {
    let command = option_commands(options, agent).into_iter().find(|command| command.named(word))?;
    let option = options.iter().find(|option| option.id == command.option)?;
    Some((command, option))
}

/// The choices of `option` matching `query` (by name or value, ignoring
/// case; prefix matches first), each with its value; a toggle's are `on`
/// and `off`.
fn choices(option: &SessionOption, query: &str) -> Vec<(String, Option<String>, OptionValue)> {
    let all: Vec<(String, Option<String>, OptionValue)> = match &option.kind {
        OptionControl::Select { choices, .. } => choices
            .iter()
            .map(|c| (c.name.clone(), c.description.clone(), OptionValue::Choice { value: c.value.clone() }))
            .collect(),
        OptionControl::Toggle { .. } => [true, false]
            .into_iter()
            .map(|on| (on_off(on).to_string(), None, OptionValue::Toggle { on }))
            .collect(),
    };
    if query.trim().is_empty() {
        return all;
    }
    ranked(all.into_iter().map(|choice| {
        let value = match &choice.2 {
            OptionValue::Choice { value } => value.clone(),
            OptionValue::Toggle { on } => on_off(*on).to_string(),
        };
        (rank(query, [choice.0.as_str(), value.as_str()]), choice)
    }))
}

/// The value `option` holds now, as a set would name it.
fn current_value(option: &SessionOption) -> OptionValue {
    match &option.kind {
        OptionControl::Select { current, .. } => OptionValue::Choice { value: current.clone() },
        OptionControl::Toggle { on } => OptionValue::Toggle { on: *on },
    }
}

/// The completion list for `text` with the cursor at byte `cursor`, the
/// agent's `commands` and the session's `options`: with the cursor in the
/// command word, the commands matching it (the agent's, then the option
/// commands, then Brindle's zone commands that `offers` has, prefix
/// matches first); after an option command and a space on
/// a one-line text, that option's choices matching the rest of the line,
/// the current one highlighted while nothing is typed. `None` when no row
/// matches, or the text isn't a command.
pub fn completion(
    text: &str,
    cursor: usize,
    commands: &[SlashCommand],
    options: &[SessionOption],
    offers: ZoneOffers,
) -> Option<Completion> {
    let (slash, word_end, line_end) = command_line(text)?;
    let word = &text[slash + 1..word_end];
    if cursor > slash && cursor <= word_end {
        let long_typed = word.starts_with(LONG_PREFIX);
        // Brindle's zone commands win: an agent command of the same name
        // can't be run by typing it, so it isn't listed. (An agent's
        // `rename` makes Brindle's offered, and a typed `/clear` is always
        // Brindle's.)
        let agent = commands.iter().filter(|command| !ZoneCommand::ALL.iter().any(|zone| zone.name() == command.name)).map(|command| {
            let item = Suggestion {
                label: format!("/{}", command.name),
                hint: command.hint.clone(),
                description: Some(command.description.clone()).filter(|d| !d.is_empty()),
                pick: Pick::Command {
                    name: command.name.clone(),
                    by: if command.skill.is_some() { CommandBy::Skill } else { CommandBy::Agent },
                },
                on: sets_on(command, options) || goal_on(command, offers),
            };
            (rank(word, [command.name.as_str()]), item)
        });
        let own = option_commands(options, commands).into_iter().filter_map(|command| {
            let option = options.iter().find(|option| option.id == command.option)?;
            let shown = if command.shadowed || long_typed { &command.long } else { &command.name };
            // By the name the word is typed as: the long one after
            // `brindle:`, else the short one (shown long when shadowed), so
            // the prefix's letters match nothing by themselves.
            let names = if long_typed { [command.long.as_str()] } else { [command.name.as_str()] };
            let hint = match &option.kind {
                OptionControl::Select { .. } => "<choice>",
                OptionControl::Toggle { .. } => "on|off",
            };
            let item = Suggestion {
                label: format!("/{shown}"),
                hint: Some(hint.to_string()),
                description: Some(format!("{}: {}", option.name, current_label(option))),
                pick: Pick::Command { name: shown.clone(), by: CommandBy::Option },
                on: false,
            };
            Some((rank(word, names), item))
        });
        let zone = ZoneCommand::ALL.into_iter().filter(|command| offers.offers(*command)).map(|command| {
            let shown = if long_typed { command.long() } else { command.name() };
            let item = Suggestion {
                label: format!("/{shown}"),
                hint: command.hint().map(str::to_string),
                description: Some(command.description().to_string()),
                pick: Pick::Command { name: shown.to_string(), by: CommandBy::Zone(command) },
                on: false,
            };
            (rank(word, [shown]), item)
        });
        let items = ranked(
            agent.collect::<Vec<_>>().into_iter().chain(own.collect::<Vec<_>>()).chain(zone.collect::<Vec<_>>()),
        );
        let (items, groups) = grouped(items);
        return (!items.is_empty()).then(|| Completion {
            stage: Stage::Commands,
            query: word.to_string(),
            range: slash..word_end,
            items,
            highlighted: 0,
            groups,
        });
    }
    // The second stage: one line, the cursor after the word.
    if line_end != text.len() || cursor <= word_end || word_end == line_end {
        return None;
    }
    let (_, option) = named_option(word, options, commands)?;
    let rest = &text[word_end..line_end];
    let query = rest.trim_start();
    let start = line_end - query.len();
    let found = choices(option, query);
    if found.is_empty() {
        return None;
    }
    let highlighted = if query.trim().is_empty() {
        let current = current_value(option);
        found.iter().position(|(_, _, value)| *value == current).unwrap_or(0)
    } else {
        0
    };
    let items = found
        .into_iter()
        .map(|(name, description, value)| Suggestion {
            label: name,
            hint: None,
            description,
            pick: Pick::Choice { value },
            on: false,
        })
        .collect();
    Some(Completion {
        stage: Stage::Choices { command: word.to_string(), option: option.id.clone() },
        query: query.to_string(),
        range: start..line_end,
        items,
        highlighted,
        groups: Groups::None,
    })
}

/// A key the completion list takes while it shows, before the prompt
/// input's own handling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKey {
    Up,
    Down,
    Enter,
    Tab,
    Escape,
}

/// What a key does to the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionAction {
    /// Move the highlight, wrapping.
    Previous,
    Next,
    /// Write the highlighted command's name and a space into the text.
    Accept,
    /// Run the highlighted zone command, typed in full.
    Run,
    /// Write the highlighted choice's name into the text.
    Write,
    /// Set the highlighted choice.
    Set,
    /// Close the list until the text stops being a command word.
    Dismiss,
}

/// What `key` does to `completion`: up and down move; enter and tab take a
/// command's name or a file, but enter runs a zone command typed in full; for a choice, tab writes its name and enter
/// sets it; escape dismisses.
pub fn completion_key(key: CompletionKey, completion: &Completion) -> CompletionAction {
    let stage = &completion.stage;
    match (key, stage) {
        (CompletionKey::Enter, Stage::Commands) if typed_in_full(completion).is_some() => CompletionAction::Run,
        (CompletionKey::Up, _) => CompletionAction::Previous,
        (CompletionKey::Down, _) => CompletionAction::Next,
        (CompletionKey::Escape, _) => CompletionAction::Dismiss,
        (CompletionKey::Enter | CompletionKey::Tab, Stage::Commands | Stage::Files { .. }) => CompletionAction::Accept,
        (CompletionKey::Tab, Stage::Choices { .. }) => CompletionAction::Write,
        (CompletionKey::Enter, Stage::Choices { .. }) => CompletionAction::Set,
    }
}

/// The zone command the highlighted row names when its short or long name
/// is the word typed and it takes nothing: enter on `/rename` writes it
/// and a space for the title instead.
pub fn typed_in_full(completion: &Completion) -> Option<ZoneCommand> {
    let Some(Suggestion { pick: Pick::Command { by: CommandBy::Zone(command), .. }, .. }) =
        completion.items.get(completion.highlighted)
    else {
        return None;
    };
    (command.named(&completion.query) && command.takes() == Takes::Nothing).then_some(*command)
}

/// The highlight moved by one, wrapping over `len` rows.
pub fn moved(highlighted: usize, len: usize, forward: bool) -> usize {
    match (forward, len) {
        (_, 0) => 0,
        (true, _) => (highlighted + 1) % len,
        (false, _) => (highlighted + len - 1) % len,
    }
}

/// `text` with item `item` of `completion` written in: a command's `/NAME`
/// and a space in place of the command word, or a choice's name in place
/// of the rest of the line; and the cursor after it.
pub fn accept(text: &str, completion: &Completion, item: usize) -> Option<(String, usize)> {
    let suggestion = completion.items.get(item)?;
    let range = completion.range.clone();
    let written = match (&completion.stage, &suggestion.pick) {
        (Stage::Commands, Pick::Command { name, .. }) => {
            let spaced = text[range.end..].starts_with(char::is_whitespace);
            if spaced { format!("/{name}") } else { format!("/{name} ") }
        }
        (Stage::Choices { .. }, Pick::Choice { .. }) => suggestion.label.clone(),
        // A file is attached, not written (`model/mention.rs`).
        (Stage::Files { .. }, Pick::Command { .. } | Pick::Choice { .. } | Pick::File { .. })
        | (Stage::Commands | Stage::Choices { .. }, Pick::File { .. })
        | (Stage::Commands, Pick::Choice { .. })
        | (Stage::Choices { .. }, Pick::Command { .. }) => return None,
    };
    let mut out = String::with_capacity(text.len() + written.len());
    out.push_str(&text[..range.start]);
    out.push_str(&written);
    let mut cursor = out.len();
    if text[range.end..].starts_with(char::is_whitespace) && matches!(completion.stage, Stage::Commands) {
        // Past the space already there.
        cursor += 1;
    }
    out.push_str(&text[range.end..]);
    let cursor = cursor.min(out.len());
    Some((out, cursor))
}

/// What a submit does with a text before anything is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Local {
    /// Ask the server to set option `option` (named `name`) to `value`.
    Set { option: String, name: String, value: OptionValue },
    /// Show option `option`'s choices: its command was sent alone.
    Choose { option: String },
    /// Nothing matched `text` among the choices of the option named
    /// `option`: keep the text, saying so.
    NoSuchChoice { option: String, text: String },
    /// Run a zone command.
    Zone(ZoneRun),
    /// A zone command, or an agent command that sets an option (OpenSpec
    /// change `agents-air-codex`), with text after it: keep the text,
    /// saying so. `name` as typed.
    TakesNothing { name: String },
    /// A zone command the zone doesn't offer now: keep the text, saying
    /// why (OpenSpec change `agents-clear-rename`).
    Unavailable { command: ZoneCommand, why: Unoffered },
}

impl Local {
    /// The reason a [`Local::NoSuchChoice`] shows beside the input.
    pub fn reason(&self) -> Option<String> {
        match self {
            Self::NoSuchChoice { option, text } => Some(format!("{option} has no choice {text:?}")),
            Self::TakesNothing { name } => Some(format!("/{name} takes nothing after it")),
            Self::Unavailable { why, .. } => Some(why.reason().to_string()),
            Self::Set { .. } | Self::Choose { .. } | Self::Zone(_) => None,
        }
    }
}

/// What submitting `text` does when it is a zone command or an option
/// command (`None`: send it as a prompt): `/exit` alone on its line closes
/// the zone, whatever the agent offers; `/clear` alone clears when
/// `offers` has it, and is refused with the reason when not (it never
/// reaches the agent); `/rename` with the rest of its line renames when
/// `offers` has a route, and is the agent's text when not, unless typed
/// as `/brindle:rename`; a one-line command text naming an option command
/// (`/mode plan`, ` /brindle:model so`), whose rest picks the best
/// matching choice; a toggle takes `on` and `off`, and flips alone; a
/// select alone shows its choices.
pub fn local_command(text: &str, options: &[SessionOption], agent: &[SlashCommand], offers: ZoneOffers) -> Option<Local> {
    let command = command_text(text)?.trim_end();
    if command.contains('\n') {
        return None;
    }
    let (word, rest) = command[1..].split_once(char::is_whitespace).unwrap_or((&command[1..], ""));
    if let Some(zone) = ZoneCommand::ALL.into_iter().find(|zone| zone.named(word)) {
        let rest = rest.trim();
        if let Some(why) = offers.unoffered(zone) {
            // Not Brindle's then: the agent's text, as any it doesn't
            // offer, unless the long name says it is Brindle's.
            if why == Unoffered::NoRename && word == zone.name() {
                return None;
            }
            return Some(Local::Unavailable { command: zone, why });
        }
        let line = (!rest.is_empty()).then_some(rest);
        return Some(match (zone.takes(), line) {
            (Takes::Nothing, Some(_)) => Local::TakesNothing { name: word.to_string() },
            (Takes::Nothing, None) | (Takes::Line, _) => Local::Zone(zone.run(line)),
        });
    }
    // An agent command that sets an option the session has (OpenSpec
    // change `agents-air-codex`, decision 5): the option set, to the reset
    // when it holds the value and one is given; any other agent command is
    // its text, sent.
    if let Some((option, sets)) =
        agent.iter().find(|command| command.name == word).and_then(|command| sets_option(command, options))
    {
        if !rest.trim().is_empty() {
            return Some(Local::TakesNothing { name: word.to_string() });
        }
        let held = matches!(&option.kind, OptionControl::Select { current, .. } if *current == sets.value);
        let value = match (&sets.reset, held) {
            (Some(reset), true) => reset.clone(),
            (Some(_), false) | (None, _) => sets.value.clone(),
        };
        return Some(Local::Set { option: option.id.clone(), name: option.name.clone(), value: OptionValue::Choice { value } });
    }
    let (_, option) = named_option(word, options, agent)?;
    let rest = rest.trim();
    let name = option.name.clone();
    if rest.is_empty() {
        return Some(match &option.kind {
            OptionControl::Select { .. } => Local::Choose { option: option.id.clone() },
            OptionControl::Toggle { on } => {
                Local::Set { option: option.id.clone(), name, value: OptionValue::Toggle { on: !on } }
            }
        });
    }
    Some(match choices(option, rest).into_iter().next() {
        Some((_, _, value)) => Local::Set { option: option.id.clone(), name, value },
        None => Local::NoSuchChoice { option: name, text: rest.to_string() },
    })
}

/// An option under the prompt input, a Model Selector button (OpenSpec
/// change `agents-ui-reference-gaps`): its id, its name, its shown value
/// ([`shown_option`]), and a select's menu or an on/off option's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionItem {
    pub id: String,
    pub name: String,
    pub value: String,
    pub kind: ItemKind,
    /// How its value is drawn ([`ShownOption::tone`]).
    pub tone: ValueTone,
}

/// What an option's menu holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemKind {
    Select { choices: Vec<MenuRow> },
    OnOff { on: bool },
}

/// A row of a select option's menu under the input: a group's name, or
/// one of its choices, the current one marked, and the one the agent
/// recommends marked `recommended` (OpenSpec change `agents-air-extensions`,
/// G21: drawn as a muted `Recommended`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuRow {
    Group(String),
    Choice { value: String, name: String, description: Option<String>, current: bool, recommended: bool },
}

/// A select's choices as its menu's rows, grouped as the palette groups
/// them (the ungrouped first, then each group under its name in the order
/// its name first comes), the current one marked.
pub fn menu_rows(choices: &[OptionChoice], current: &str) -> Vec<MenuRow> {
    let mut names: Vec<Option<&str>> = vec![None];
    for choice in choices {
        let group = choice.group.as_deref();
        if !names.contains(&group) {
            names.push(group);
        }
    }
    let mut rows = Vec::new();
    for name in names {
        let mut members = choices.iter().filter(|choice| choice.group.as_deref() == name).peekable();
        if members.peek().is_none() {
            continue;
        }
        rows.extend(name.map(|name| MenuRow::Group(name.to_string())));
        rows.extend(members.map(|choice| MenuRow::Choice {
            value: choice.value.clone(),
            name: choice.name.clone(),
            description: choice.description.clone(),
            current: choice.value == current,
            recommended: false,
        }));
    }
    rows
}

/// Where a category's options come under the input.
fn category_rank(category: &OptionCategory) -> u8 {
    match category {
        OptionCategory::Mode => 0,
        OptionCategory::Model => 1,
        OptionCategory::ThoughtLevel => 2,
        OptionCategory::ModelConfig => 3,
        OptionCategory::Other { .. } => 4,
    }
}

/// The options under the prompt input: mode, model, thinking level, model
/// configuration, then the others in the agent's order; each by its name
/// and shown value.
pub fn option_items(options: &[SessionOption]) -> Vec<OptionItem> {
    let mut ordered: Vec<&SessionOption> = options.iter().collect();
    ordered.sort_by_key(|option| category_rank(&option.category));
    ordered
        .into_iter()
        .map(|option| {
            let shown = shown_option(option);
            let kind = match &option.kind {
                OptionControl::Select { .. } => ItemKind::Select { choices: shown.menu },
                OptionControl::Toggle { on } => ItemKind::OnOff { on: *on },
            };
            OptionItem { id: option.id.clone(), name: shown.label, value: shown.value, kind, tone: shown.tone }
        })
        .collect()
}

/// The first select option of category mode and the choice after its
/// current one, wrapping (the first when the current one isn't a choice);
/// `None` without one, or with fewer than two choices.
pub fn next_mode(options: &[SessionOption]) -> Option<(String, OptionValue)> {
    options.iter().find_map(|option| match (&option.category, &option.kind) {
        (OptionCategory::Mode, OptionControl::Select { current, choices }) if choices.len() >= 2 => {
            let next = choices.iter().position(|choice| choice.value == *current).map_or(0, |at| (at + 1) % choices.len());
            Some((option.id.clone(), OptionValue::Choice { value: choices[next].value.clone() }))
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
}

/// What choosing a row of the options palette does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionPick {
    /// List option `option`'s choices.
    Open { option: String },
    /// Ask the server to set option `option` (named `name`) to `value`.
    Set { option: String, name: String, value: OptionValue },
    /// Nothing: the choice already shown (`agents-ui-reference-gaps`).
    Keep,
}

/// The options palette: its placeholder, its groups, and what each row
/// does, across the groups in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionsList {
    pub title: String,
    pub groups: Vec<PaletteGroup>,
    pub picks: Vec<OptionPick>,
}

fn row(label: String, detail: Option<String>) -> PaletteRow {
    PaletteRow { label: label.into(), detail: detail.map(Into::into), shortcut: None, disabled: false }
}

/// The options palette for `option` (`None`: every option, in the order
/// the input shows them, as `Name: value`, a select opening its choices
/// and a toggle flipping), or that option's choices, grouped under the
/// agent's group names (the ungrouped first), the current one's detail
/// saying so. `None` when there is nothing to list.
pub fn options_palette(options: &[SessionOption], option: Option<&str>) -> Option<OptionsList> {
    let Some(id) = option else {
        let items = option_items(options);
        if items.is_empty() {
            return None;
        }
        let (mut rows, mut picks) = (Vec::new(), Vec::new());
        for item in items {
            let option = options.iter().find(|option| option.id == item.id)?;
            rows.push(row(format!("{}: {}", option.name, shown_option(option).value), option.description.clone()));
            picks.push(match &option.kind {
                OptionControl::Select { .. } => OptionPick::Open { option: option.id.clone() },
                OptionControl::Toggle { on } => OptionPick::Set {
                    option: option.id.clone(),
                    name: option.name.clone(),
                    value: OptionValue::Toggle { on: !on },
                },
            });
        }
        return Some(OptionsList { title: "Agent options".into(), groups: vec![PaletteGroup::unnamed(rows)], picks });
    };
    // The same rows as the option's menu under the input (OpenSpec change
    // `agents-ui-reference-gaps`, decisions 7 and 8): the two never differ.
    let option = options.iter().find(|option| option.id == id)?;
    let (mut groups, mut picks) = (Vec::new(), Vec::new());
    let mut group: (Option<String>, Vec<PaletteRow>) = (None, Vec::new());
    let close = |group: &mut (Option<String>, Vec<PaletteRow>), groups: &mut Vec<PaletteGroup>| {
        let rows = std::mem::take(&mut group.1);
        if !rows.is_empty() {
            groups.push(match group.0.take() {
                Some(name) => PaletteGroup::named(name, rows),
                None => PaletteGroup::unnamed(rows),
            });
        }
    };
    for menu_row in shown_option(option).menu {
        match menu_row {
            MenuRow::Group(name) => {
                close(&mut group, &mut groups);
                group.0 = Some(name);
            }
            // The palette lists the choices as before (decision 4).
            MenuRow::Choice { value, name, description, current, recommended: _ } => {
                let mark = current.then(|| "current".to_string());
                let detail = match (mark, description) {
                    (Some(mark), Some(description)) => Some(format!("{mark} · {description}")),
                    (mark, description) => mark.or(description),
                };
                group.1.push(row(name, detail));
                picks.push(match chosen(option, &value) {
                    Some(value) => OptionPick::Set { option: option.id.clone(), name: option.name.clone(), value },
                    None => OptionPick::Keep,
                });
            }
        }
    }
    close(&mut group, &mut groups);
    Some(OptionsList { title: option.name.clone(), groups, picks })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`super::completion`] in a zone offering neither `/clear` nor
    /// `/rename`, as before they were added.
    fn completion(text: &str, cursor: usize, commands: &[SlashCommand], options: &[SessionOption]) -> Option<Completion> {
        super::completion(text, cursor, commands, options, ZoneOffers::NONE)
    }

    /// [`super::local_command`] in a zone offering neither.
    fn local_command(text: &str, options: &[SessionOption], agent: &[SlashCommand]) -> Option<Local> {
        super::local_command(text, options, agent, ZoneOffers::NONE)
    }

    fn command(name: &str, description: &str, hint: Option<&str>) -> SlashCommand {
        SlashCommand { name: name.into(), description: description.into(), hint: hint.map(Into::into), skill: None, sets: None, prefix: false }
    }

    fn choice(value: &str, name: &str) -> OptionChoice {
        OptionChoice { value: value.into(), name: name.into(), description: None, group: None, efforts: None, mode: None }
    }

    fn select(id: &str, name: &str, category: OptionCategory, current: &str, choices: Vec<OptionChoice>) -> SessionOption {
        SessionOption {
            id: id.into(),
            name: name.into(),
            description: None,
            category,
            kind: OptionControl::Select { current: current.into(), choices },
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

    fn mode() -> SessionOption {
        select(
            "mode",
            "Mode",
            OptionCategory::Mode,
            "auto",
            vec![choice("manual", "Manual"), choice("auto", "Auto"), choice("accept", "Accept edits"), choice("plan", "Plan")],
        )
    }

    fn model() -> SessionOption {
        select("model", "Model", OptionCategory::Model, "opus", vec![choice("opus", "Opus"), choice("sonnet", "Sonnet")])
    }

    fn effort(current: &str, resolves_to: Option<&str>) -> SessionOption {
        let choices = vec![choice("default", "Default"), choice("low", "Low"), choice("high", "High")];
        let mut option = select("effort", "Effort", OptionCategory::ThoughtLevel, current, choices);
        option.default = resolves_to.map(|to| crate::agent::transcript::OptionDefault { choice: "default".into(), resolves_to: to.into() });
        option
    }

    fn checked(shown: &ShownOption) -> Vec<(String, bool)> {
        shown
            .menu
            .iter()
            .filter_map(|row| match row {
                MenuRow::Choice { name, current, .. } => Some((name.clone(), *current)),
                MenuRow::Group(_) => None,
            })
            .collect()
    }

    /// OpenSpec change `agents-ui-reference-gaps`, decision 7: a resolved
    /// default reads and checks its resolved choice, the stand-in left out
    /// of the menu; choosing the shown choice asks nothing.
    #[test]
    fn a_resolved_default_shows_the_choice_it_resolves_to() {
        let option = effort("default", Some("high"));
        let shown = shown_option(&option);
        assert_eq!((shown.label.as_str(), shown.value.as_str()), ("Effort", "High"));
        assert_eq!(checked(&shown), [("Low".to_string(), false), ("High".to_string(), true)]);
        assert_eq!(chosen(&option, "high"), None, "the shown choice");
        assert_eq!(chosen(&option, "default"), None, "not in the menu");
        assert_eq!(chosen(&option, "low"), Some(OptionValue::Choice { value: "low".into() }));
        // Set to a concrete choice, the stand-in still left out.
        let shown = shown_option(&effort("low", Some("high")));
        assert_eq!(shown.value, "Low");
        assert_eq!(checked(&shown), [("Low".to_string(), true), ("High".to_string(), false)]);
    }

    /// Unset, or resolving to no choice: as the agent lists them.
    #[test]
    fn an_unresolved_default_shows_as_listed() {
        for option in [effort("default", None), effort("default", Some("ultra"))] {
            let shown = shown_option(&option);
            assert_eq!(shown.value, "Default");
            assert_eq!(checked(&shown)[0], ("Default".to_string(), true));
            assert_eq!(checked(&shown).len(), 3);
        }
    }

    /// Decision 8: an on/off option reads `On` or `Off`, its menu the two,
    /// the checked one asking nothing.
    #[test]
    fn an_on_off_option_is_a_menu_of_on_and_off() {
        let on = toggle("fast", "Fast mode", true);
        let shown = shown_option(&on);
        assert_eq!((shown.label.as_str(), shown.value.as_str()), ("Fast mode", "On"));
        assert_eq!(checked(&shown), [("On".to_string(), true), ("Off".to_string(), false)]);
        assert_eq!(chosen(&on, "on"), None);
        assert_eq!(chosen(&on, "off"), Some(OptionValue::Toggle { on: false }));
        let off = toggle("fast", "Fast mode", false);
        assert_eq!(shown_option(&off).value, "Off");
        assert_eq!(chosen(&off, "on"), Some(OptionValue::Toggle { on: true }));
        let palette = options_palette(&[off], Some("fast")).expect("its choices");
        assert_eq!(palette.picks[1], OptionPick::Keep, "the palette follows the same rule");
    }

    fn agent() -> Vec<SlashCommand> {
        vec![
            command("compact", "Free up context", Some("<instructions>")),
            command("context", "Show context usage", None),
            command("review", "Review the changes", None),
        ]
    }

    fn labels(completion: &Option<Completion>) -> Vec<&str> {
        completion.as_ref().map(|c| c.items.iter().map(|i| i.label.as_str()).collect()).unwrap_or_default()
    }

    fn at_end(text: &str) -> Option<Completion> {
        completion(text, text.len(), &agent(), &[mode(), model()])
    }

    #[test]
    fn a_command_text_starts_at_its_slash() {
        assert_eq!(command_text("/compact"), Some("/compact"));
        for text in [" /compact", "\t/compact", "\n\n  /compact"] {
            assert_eq!(command_text(text), Some("/compact"), "{text:?}");
        }
        assert_eq!(command_text("  indented code"), None, "left as typed");
        assert_eq!(command_text("see src/main.rs"), None);
        assert_eq!(command_text(""), None);
    }

    #[test]
    fn whitespace_before_the_slash_gives_the_same_list() {
        let plain = at_end("/co");
        for text in [" /co", "\t/co", "\n /co"] {
            let spaced = at_end(text).expect("a list");
            assert_eq!(spaced.items, plain.as_ref().unwrap().items, "{text:?}");
            assert_eq!(spaced.query, "co");
        }
        assert_eq!(labels(&plain), ["/compact", "/context"]);
    }

    #[test]
    fn a_slash_alone_lists_every_command_the_agents_first() {
        assert_eq!(labels(&at_end("/")), ["/compact", "/context", "/review", "/mode", "/model", "/exit"]);
        let list = at_end("/").unwrap();
        assert_eq!(list.highlighted, 0);
        assert_eq!(list.items[0].hint.as_deref(), Some("<instructions>"));
        assert_eq!(list.items[3].description.as_deref(), Some("Mode: Auto"));
        assert_eq!(list.items[3].hint.as_deref(), Some("<choice>"));
    }

    #[test]
    fn prefix_matches_come_before_fuzzy_ones() {
        // `cox` is a prefix of none; `context` matches it fuzzily.
        assert_eq!(labels(&at_end("/cox")), ["/context"]);
        // `re` starts `review`, and the long names' `brindle:` matches
        // nothing by itself.
        assert_eq!(labels(&at_end("/re")), ["/review"]);
        // `mo` starts both options' names; `compact` matches `mo`? no.
        assert_eq!(labels(&at_end("/mo")), ["/mode", "/model"]);
        // `ct`: no prefix; fuzzy in compact, context.
        assert_eq!(labels(&at_end("/ct")), ["/compact", "/context"]);
        // A prefix match of an option comes before a fuzzy agent one.
        let commands = vec![command("xmodel", "", None)];
        let list = completion("/mod", 4, &commands, &[model()]);
        assert_eq!(labels(&list), ["/model", "/xmodel"]);
    }

    #[test]
    fn no_match_and_other_texts_give_no_list() {
        assert!(at_end("/zzz").is_none());
        assert!(at_end("see src/main.rs").is_none());
        assert!(at_end("/compact keep the plan").is_none(), "past an agent command's word");
        assert!(at_end("first line\n/compact").is_none(), "a second line starting with a slash");
        assert!(completion("/co", 0, &agent(), &[]).is_none(), "the cursor before the slash");
        assert!(completion("/co x", 5, &agent(), &[]).is_none(), "the cursor past the first word");
        assert!(completion("/co x", 2, &agent(), &[]).is_some(), "the cursor in the first word");
    }

    #[test]
    fn naming_options_commands() {
        assert_eq!(command_name("Mode"), "mode");
        assert_eq!(command_name("Reasoning Effort"), "reasoning-effort");
        assert_eq!(command_name("  Fast  mode!! "), "fast-mode");
        assert_eq!(command_name("Thought_Level (beta)"), "thought-level-beta");
        assert_eq!(command_name("???"), "");
        let options = vec![
            select("a", "Model", OptionCategory::Model, "", vec![]),
            select("b", "model", OptionCategory::ModelConfig, "", vec![]),
            select("c", "!!", OptionCategory::Other { name: "x".into() }, "", vec![]),
            select("d", "MODEL", OptionCategory::Other { name: "x".into() }, "", vec![]),
        ];
        let commands = option_commands(&options, &[command("model-2", "", None)]);
        let names: Vec<(&str, &str, bool)> =
            commands.iter().map(|c| (c.option.as_str(), c.name.as_str(), c.shadowed)).collect();
        assert_eq!(names, [("a", "model", false), ("b", "model-2", true), ("d", "model-3", false)]);
        assert_eq!(commands[1].long, "brindle:model-2");
    }

    #[test]
    fn an_agent_command_shadows_the_short_name_and_the_long_one_shows() {
        let commands = vec![command("model", "Pick a model", None), command("compact", "", None)];
        let list = completion("/mo", 3, &commands, &[mode(), model()]);
        assert_eq!(labels(&list), ["/model", "/mode", "/brindle:model"]);
        // Listed once: the unshadowed `mode` under its short name.
        let list = completion("/brindle:", 9, &commands, &[mode(), model()]);
        assert_eq!(labels(&list), ["/brindle:mode", "/brindle:model", "/brindle:exit"]);
        let list = completion("/brindle:mo", 11, &agent(), &[mode(), model()]);
        assert_eq!(labels(&list), ["/brindle:mode", "/brindle:model"], "the long names when typed");
    }

    #[test]
    fn the_second_stage_lists_the_options_choices() {
        let list = at_end("/mode ").expect("the choices");
        assert_eq!(list.stage, Stage::Choices { command: "mode".into(), option: "mode".into() });
        assert_eq!(labels(&Some(list.clone())), ["Manual", "Auto", "Accept edits", "Plan"]);
        assert_eq!(list.highlighted, 1, "the current one");
        let list = at_end("/model so").unwrap();
        assert_eq!(labels(&Some(list.clone())), ["Sonnet"]);
        assert_eq!((list.query.as_str(), list.highlighted, list.range.clone()), ("so", 0, 7..9));
        // By value, ignoring case; a name with a space.
        assert_eq!(labels(&at_end("/model OPUS")), ["Opus"]);
        assert_eq!(labels(&at_end("/mode accept e")), ["Accept edits"]);
        // After the long name too, whatever the agent offers.
        let shadowing = vec![command("model", "", None)];
        let list = completion("/brindle:model s", 16, &shadowing, &[model()]).unwrap();
        assert_eq!(list.stage, Stage::Choices { command: "brindle:model".into(), option: "model".into() });
        assert!(completion("/model s", 8, &shadowing, &[model()]).is_none(), "the agent's command takes no choices");
        assert!(at_end("/model gpt").is_none());
        assert!(at_end("/mode plan\nthen").is_none(), "more lines");
        assert!(at_end("/compact ").is_none(), "an agent's command");
        let fast = [toggle("fast", "Fast mode", false)];
        let list = completion("/fast-mode ", 11, &[], &fast).unwrap();
        assert_eq!(labels(&Some(list.clone())), ["on", "off"]);
        assert_eq!(list.highlighted, 1, "off is current");
    }

    #[test]
    fn each_key_does_its_action() {
        let of = |stage: Stage| Completion {
            stage,
            query: String::new(),
            range: 0..0,
            items: Vec::new(),
            highlighted: 0,
            groups: Groups::None,
        };
        let commands = of(Stage::Commands);
        let choices = of(Stage::Choices { command: "mode".into(), option: "mode".into() });
        let files = of(Stage::Files { partial: false });
        assert_eq!(completion_key(CompletionKey::Enter, &files), CompletionAction::Accept);
        assert_eq!(completion_key(CompletionKey::Tab, &files), CompletionAction::Accept);
        for list in [&commands, &choices, &files] {
            assert_eq!(completion_key(CompletionKey::Up, list), CompletionAction::Previous);
            assert_eq!(completion_key(CompletionKey::Down, list), CompletionAction::Next);
            assert_eq!(completion_key(CompletionKey::Escape, list), CompletionAction::Dismiss);
        }
        assert_eq!(completion_key(CompletionKey::Enter, &commands), CompletionAction::Accept);
        assert_eq!(completion_key(CompletionKey::Tab, &commands), CompletionAction::Accept);
        assert_eq!(completion_key(CompletionKey::Tab, &choices), CompletionAction::Write);
        assert_eq!(completion_key(CompletionKey::Enter, &choices), CompletionAction::Set);
        assert_eq!((moved(0, 3, true), moved(2, 3, true), moved(0, 3, false), moved(1, 3, false)), (1, 0, 2, 0));
        assert_eq!(moved(0, 0, true), 0);
    }

    /// `agents-exit-command` 1.1 to 1.4: the zone commands.
    #[test]
    fn the_exit_command_is_listed_by_its_short_or_long_name_and_marked() {
        let list = at_end("/e").unwrap();
        assert_eq!(labels(&Some(list.clone()))[0], "/exit", "the prefix match first");
        assert_eq!(list.items[0].pick, Pick::Command { name: "exit".into(), by: CommandBy::Zone(ZoneCommand::Exit) });
        assert_eq!(list.items[0].description.as_deref(), Some("Close this zone and end its agent"));
        assert!(list.lines().contains("/exit    Close this zone and end its agent  (Brindle)\n"), "{}", list.lines());
        assert!(!at_end("/co").unwrap().lines().contains("(Brindle)"), "the agent's rows carry no mark");
        let list = at_end("/mode").unwrap();
        assert!(list.lines().contains("Mode: Auto  (Brindle)"), "an option command's row too: {}", list.lines());
        let list = completion("/brindle:e", 10, &[], &[]).unwrap();
        assert_eq!(labels(&Some(list)), ["/brindle:exit"]);
    }

    #[test]
    fn an_agents_exit_is_left_out_and_an_option_called_exit_takes_a_suffix() {
        let offering = vec![command("exit", "the agent's", None), command("compact", "", None)];
        let list = completion("/ex", 3, &offering, &[]).unwrap();
        assert_eq!(labels(&Some(list.clone())), ["/exit"]);
        assert!(matches!(list.items[0].pick, Pick::Command { by: CommandBy::Zone(_), .. }), "Brindle's, once");
        let options = [select("e", "Exit", OptionCategory::Other { name: "x".into() }, "", vec![])];
        assert_eq!(option_commands(&options, &[])[0].name, "exit-2");
        let list = completion("/exit", 5, &[], &options).unwrap();
        assert_eq!(labels(&Some(list)), ["/exit-2", "/exit"], "the option's, then Brindle's");
    }

    #[test]
    fn enter_runs_a_zone_command_typed_in_full_and_accepts_a_partial_one() {
        let at = |text: &str| completion(text, text.len(), &agent(), &[mode()]).unwrap();
        assert_eq!(completion_key(CompletionKey::Enter, &at("/exit")), CompletionAction::Run);
        assert_eq!(completion_key(CompletionKey::Enter, &at("/brindle:exit")), CompletionAction::Run);
        assert_eq!(completion_key(CompletionKey::Enter, &at("/ex")), CompletionAction::Accept, "a partial word");
        assert_eq!(completion_key(CompletionKey::Tab, &at("/exit")), CompletionAction::Accept, "tab never runs");
        assert_eq!(completion_key(CompletionKey::Enter, &at("/mode")), CompletionAction::Accept, "an option command");
        assert_eq!(typed_in_full(&at("/exit")), Some(ZoneCommand::Exit));
        assert_eq!(typed_in_full(&at("/ex")), None);
    }

    #[test]
    fn exit_alone_on_its_line_is_a_zone_command_whatever_the_agent_offers() {
        let none: [SessionOption; 0] = [];
        for text in ["/exit", " /exit ", "/brindle:exit", "\t/exit\n"] {
            assert_eq!(local_command(text, &none, &[]), Some(Local::Zone(ZoneRun::Exit)), "{text:?}");
        }
        let offering = vec![command("exit", "the agent's", None)];
        assert_eq!(local_command("/exit", &none, &offering), Some(Local::Zone(ZoneRun::Exit)));
        let refused = local_command("/exit now", &none, &[]).unwrap();
        assert_eq!(refused, Local::TakesNothing { name: "exit".into() });
        assert_eq!(refused.reason().as_deref(), Some("/exit takes nothing after it"));
        let refused = local_command("/brindle:exit now", &none, &[]).unwrap();
        assert_eq!(refused.reason().as_deref(), Some("/brindle:exit takes nothing after it"), "as typed");
        assert_eq!(local_command("/exit\nand then", &none, &[]), None, "more lines: a prompt");
        assert_eq!(local_command("/exiting", &none, &[]), None, "another word");
    }

    // OpenSpec change `agents-air-codex`, decision 5.

    /// Codex's `/plan` and its `collaboration_mode` option, at `current`.
    fn plan_mode(current: &str) -> (Vec<SlashCommand>, Vec<SessionOption>) {
        let plan = SlashCommand {
            sets: Some(SetsOption { option: "collaboration_mode".into(), value: "plan".into(), reset: Some("default".into()) }),
            ..command("plan", "Switch to plan mode", None)
        };
        let mode = select(
            "collaboration_mode",
            "Collaboration mode",
            OptionCategory::Other { name: "collaboration_mode".into() },
            current,
            vec![choice("default", "Default"), choice("plan", "Plan")],
        );
        (vec![plan, command("compact", "Free up context", None)], vec![mode])
    }

    /// The spec's "A command that sets an option": `/plan` alone sets the
    /// option to its value, and back to its reset while it holds it; with
    /// no reset, it sets the value again.
    #[test]
    fn a_command_that_sets_an_option_sets_it_and_resets_it() {
        let set = |value: &str| {
            Some(Local::Set {
                option: "collaboration_mode".into(),
                name: "Collaboration mode".into(),
                value: OptionValue::Choice { value: value.into() },
            })
        };
        let (agent, options) = plan_mode("default");
        assert_eq!(local_command("/plan", &options, &agent), set("plan"));
        assert_eq!(local_command(" /plan \n", &options, &agent), set("plan"));
        let (agent, options) = plan_mode("plan");
        assert_eq!(local_command("/plan", &options, &agent), set("default"), "on: the reset");
        let mut no_reset = agent.clone();
        if let Some(sets) = &mut no_reset[0].sets {
            sets.reset = None;
        }
        assert_eq!(local_command("/plan", &options, &no_reset), set("plan"));
        // Any other agent command is its text.
        assert_eq!(local_command("/compact", &options, &agent), None);
    }

    /// The spec's "A command whose option can't be set is sent": an option
    /// the session hasn't, a value or reset it doesn't offer, or a toggle.
    #[test]
    fn a_command_whose_option_cant_be_set_is_sent() {
        let (agent, options) = plan_mode("default");
        assert_eq!(local_command("/plan", &[], &agent), None, "no such option");
        for (value, reset) in [("draft", Some("default")), ("plan", Some("off"))] {
            let mut odd = agent.clone();
            odd[0].sets = Some(SetsOption { option: "collaboration_mode".into(), value: value.into(), reset: reset.map(Into::into) });
            assert_eq!(local_command("/plan", &options, &odd), None, "{value} {reset:?}");
            assert_eq!(setting_commands(&odd, &options), 0);
        }
        let toggled = [toggle("collaboration_mode", "Collaboration mode", true)];
        assert_eq!(local_command("/plan", &toggled, &agent), None, "a toggle");
        assert_eq!(setting_commands(&agent, &options), 1);
    }

    /// The spec's "Text after a command that sets an option": the text is
    /// kept, saying so by the typed name.
    #[test]
    fn text_after_a_command_that_sets_an_option_is_kept() {
        let (agent, options) = plan_mode("default");
        let refused = local_command("/plan the parser", &options, &agent).unwrap();
        assert_eq!(refused, Local::TakesNothing { name: "plan".into() });
        assert_eq!(refused.reason().as_deref(), Some("/plan takes nothing after it"));
    }

    /// Brindle's zone commands still win over an agent command of their
    /// name that sets an option.
    #[test]
    fn zone_commands_win_over_a_command_that_sets_an_option() {
        let (_, options) = plan_mode("default");
        let sets = Some(SetsOption { option: "collaboration_mode".into(), value: "plan".into(), reset: None });
        let agent: Vec<SlashCommand> = ["exit", "clear", "rename"]
            .into_iter()
            .map(|name| SlashCommand { sets: sets.clone(), ..command(name, "", None) })
            .collect();
        let offers = ZoneOffers { clear: ClearOffer::Offered, rename: Some(RenameRoute::Title), goal: false };
        assert_eq!(super::local_command("/exit", &options, &agent, offers), Some(Local::Zone(ZoneRun::Exit)));
        assert_eq!(super::local_command("/clear", &options, &agent, offers), Some(Local::Zone(ZoneRun::Clear)));
        assert_eq!(
            super::local_command("/rename x", &options, &agent, offers),
            Some(Local::Zone(ZoneRun::Rename(Some("x".into()))))
        );
    }

    /// The spec's "On in the list": `/plan`'s row ends `(On)` while the
    /// option holds its value, and not otherwise.
    #[test]
    fn a_command_whose_option_holds_its_value_is_on_in_the_list() {
        let (agent, options) = plan_mode("plan");
        let list = completion("/pl", 3, &agent, &options).unwrap();
        assert!(list.items[0].on);
        assert!(list.lines().contains("/plan    Switch to plan mode  (On)\n"), "{}", list.lines());
        let (agent, options) = plan_mode("default");
        let list = completion("/pl", 3, &agent, &options).unwrap();
        assert!(!list.items[0].on);
        assert!(!list.lines().contains("(On)"), "{}", list.lines());
    }

    /// The spec's "/goal is On while a goal is held" (OpenSpec change
    /// `agents-air-background-work`, decision 12): the agent's `/goal`, the
    /// start of a prompt, reads `On` while the zone holds a goal that isn't
    /// complete; not otherwise, and no other command does.
    #[test]
    fn goal_is_on_while_a_goal_is_held() {
        let goal = SlashCommand { prefix: true, ..command("goal", "Set a goal", Some("objective")) };
        let plain = SlashCommand { prefix: false, ..command("goal", "Set a goal", None) };
        let other = SlashCommand { prefix: true, ..command("review", "Review", None) };
        let held = ZoneOffers { goal: true, ..ZoneOffers::NONE };
        let on = |agent: &[SlashCommand], offers: ZoneOffers, text: &str| {
            super::completion(text, text.len(), agent, &[], offers).unwrap().items[0].on
        };
        assert!(on(std::slice::from_ref(&goal), held, "/go"));
        assert!(!on(std::slice::from_ref(&goal), ZoneOffers::NONE, "/go"));
        assert!(!on(std::slice::from_ref(&plain), held, "/go"), "not the start of a prompt");
        assert!(!on(std::slice::from_ref(&other), held, "/rev"), "not /goal");
    }

    // OpenSpec change `agents-clear-rename`.

    const BOTH: ZoneOffers = ZoneOffers { clear: ClearOffer::Offered, rename: Some(RenameRoute::Title), goal: false };

    fn titled(retitle: bool) -> Conversation {
        Conversation {
            id: "s1".into(),
            cwd: "/w".into(),
            continuation: crate::agent::transcript::Continuation::Resume,
            title: None,
            usage: None,
            retitle,
            fork: false,
            details: Box::default(),
        }
    }

    #[test]
    fn rename_goes_by_title_else_by_the_agents_own_command_else_not_at_all() {
        let renaming = vec![command("rename", "Rename the session", Some("new name"))];
        assert_eq!(rename_route(Some(&titled(true)), &renaming), Some(RenameRoute::Title), "a title first");
        assert_eq!(rename_route(Some(&titled(true)), &[]), Some(RenameRoute::Title));
        assert_eq!(rename_route(Some(&titled(false)), &renaming), Some(RenameRoute::AgentCommand));
        assert_eq!(rename_route(None, &renaming), Some(RenameRoute::AgentCommand));
        assert_eq!(rename_route(Some(&titled(false)), &agent()), None);
        assert_eq!(rename_route(None, &[]), None);
    }

    #[test]
    fn clear_and_rename_are_listed_only_when_offered_with_the_agents_rows_hidden() {
        let offering = vec![command("clear", "the agent's", None), command("rename", "the agent's", Some("new name"))];
        let rows = |offers: ZoneOffers, text: &str| {
            let list = super::completion(text, text.len(), &offering, &[], offers);
            labels(&list).into_iter().map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(rows(BOTH, "/cl"), ["/clear"]);
        assert_eq!(rows(BOTH, "/ren"), ["/rename"]);
        assert_eq!(rows(BOTH, "/brindle:"), ["/brindle:exit", "/brindle:clear", "/brindle:rename"]);
        // Not offered: neither Brindle's row nor the agent's.
        for offers in [ZoneOffers::NONE, ZoneOffers { clear: ClearOffer::UnderWay, rename: None, goal: false }] {
            assert!(rows(offers, "/cl").is_empty(), "{offers:?}");
            assert!(rows(offers, "/ren").is_empty(), "{offers:?}");
        }
        let list = super::completion("/", 1, &[], &[], BOTH).unwrap();
        let text = list.lines();
        assert!(text.contains("/clear    Start a new conversation with this agent  (Brindle)\n"), "{text}");
        assert!(text.contains("/rename  <title>  Rename this conversation  (Brindle)\n"), "{text}");
        // Option commands keep clear of the new names.
        let options = [select("c", "Clear", OptionCategory::Other { name: "x".into() }, "", vec![])];
        assert_eq!(option_commands(&options, &[])[0].name, "clear-2");
    }

    #[test]
    fn enter_runs_a_typed_clear_and_writes_rename_for_its_title() {
        let at = |text: &str| super::completion(text, text.len(), &[], &[], BOTH).unwrap();
        assert_eq!(completion_key(CompletionKey::Enter, &at("/clear")), CompletionAction::Run);
        assert_eq!(typed_in_full(&at("/brindle:clear")), Some(ZoneCommand::Clear));
        assert_eq!(completion_key(CompletionKey::Enter, &at("/rename")), CompletionAction::Accept);
        assert_eq!(typed_in_full(&at("/rename")), None);
        assert_eq!(accept("/rename", &at("/rename"), 0), Some(("/rename ".to_owned(), 8)));
    }

    #[test]
    fn a_typed_clear_is_brindles_whether_or_not_it_is_offered() {
        let local = |text: &str, offers| super::local_command(text, &[], &[], offers);
        assert_eq!(local("/clear", BOTH), Some(Local::Zone(ZoneRun::Clear)));
        assert_eq!(local(" /brindle:clear ", BOTH), Some(Local::Zone(ZoneRun::Clear)));
        let refused = local("/clear all", BOTH).unwrap();
        assert_eq!(refused.reason().as_deref(), Some("/clear takes nothing after it"));
        let not_here = local("/clear", ZoneOffers::NONE).unwrap();
        assert_eq!(not_here, Local::Unavailable { command: ZoneCommand::Clear, why: Unoffered::NoServerClear });
        assert_eq!(not_here.reason().as_deref(), Some("this server can't clear a conversation"));
        let busy = local("/clear", ZoneOffers { clear: ClearOffer::UnderWay, ..BOTH }).unwrap();
        assert_eq!(busy.reason().as_deref(), Some("a clear is under way"));
        assert_eq!(local("/clear\nthen this", BOTH), None, "more lines: a prompt");
    }

    #[test]
    fn rename_takes_the_rest_of_its_line_and_is_the_agents_text_when_not_offered() {
        let local = |text: &str, offers| super::local_command(text, &[], &[], offers);
        assert_eq!(local("/rename  Build fix ", BOTH), Some(Local::Zone(ZoneRun::Rename(Some("Build fix".into())))));
        assert_eq!(local("/brindle:rename x", BOTH), Some(Local::Zone(ZoneRun::Rename(Some("x".into())))));
        assert_eq!(local("/rename", BOTH), Some(Local::Zone(ZoneRun::Rename(None))));
        assert_eq!(local("/rename   ", BOTH), Some(Local::Zone(ZoneRun::Rename(None))));
        let none = ZoneOffers { rename: None, ..BOTH };
        assert_eq!(local("/rename Build", none), None, "sent to the agent as typed");
        let refused = local("/brindle:rename Build", none).unwrap();
        assert_eq!(refused.reason().as_deref(), Some("this agent can't rename its conversation"));
    }

    #[test]
    fn accepting_writes_the_name_and_a_space() {
        let list = at_end("/co").unwrap();
        assert_eq!(accept("/co", &list, 1), Some(("/context ".to_string(), 9)));
        let list = at_end("  /co").unwrap();
        assert_eq!(accept("  /co", &list, 0), Some(("  /compact ".to_string(), 11)));
        let text = "/co keep";
        let list = completion(text, 3, &agent(), &[]).unwrap();
        assert_eq!(accept(text, &list, 0), Some(("/compact keep".to_string(), 9)), "the space kept, not doubled");
        let list = at_end("/model s").unwrap();
        assert_eq!(accept("/model s", &list, 0), Some(("/model Sonnet".to_string(), 13)));
        assert_eq!(accept("/model s", &list, 5), None);
    }

    #[test]
    fn local_commands() {
        let options = [mode(), model(), toggle("fast", "Fast mode", false)];
        let local = |text: &str| local_command(text, &options, &agent());
        let set = |option: &str, name: &str, value: OptionValue| {
            Some(Local::Set { option: option.into(), name: name.into(), value })
        };
        let choice = |value: &str| OptionValue::Choice { value: value.into() };
        assert_eq!(local("/mode plan"), set("mode", "Mode", choice("plan")));
        assert_eq!(local(" /mode plan"), set("mode", "Mode", choice("plan")), "after leading whitespace");
        assert_eq!(local("/MODEL sonnet"), None, "a command name is lower case");
        assert_eq!(local("/model SONNET"), set("model", "Model", choice("sonnet")));
        assert_eq!(local("/model so"), set("model", "Model", choice("sonnet")));
        assert_eq!(local("/mode accept edits"), set("mode", "Mode", choice("accept")));
        assert_eq!(local("/model"), Some(Local::Choose { option: "model".into() }));
        assert_eq!(local("/model   \n"), Some(Local::Choose { option: "model".into() }), "a trailing line break");
        assert_eq!(local("/fast-mode on"), set("fast", "Fast mode", OptionValue::Toggle { on: true }));
        assert_eq!(local("/fast-mode off"), set("fast", "Fast mode", OptionValue::Toggle { on: false }));
        assert_eq!(local("/fast-mode"), set("fast", "Fast mode", OptionValue::Toggle { on: true }), "flipped");
        let none = local("/model gpt").unwrap();
        assert_eq!(none, Local::NoSuchChoice { option: "Model".into(), text: "gpt".into() });
        assert_eq!(none.reason().as_deref(), Some("Model has no choice \"gpt\""));
        assert_eq!(local("/mode plan\nthen refactor it"), None, "more lines");
        assert_eq!(local("/compact"), None, "the agent's");
        assert_eq!(local("mode plan"), None);
        assert_eq!(local("/brindle:mode plan"), set("mode", "Mode", choice("plan")));
        let shadowing = [command("model", "", None)];
        assert_eq!(local_command("/model sonnet", &options, &shadowing), None, "the agent's command runs");
        assert_eq!(local_command("/brindle:model so", &options, &shadowing), set("model", "Model", choice("sonnet")));
        assert_eq!(local_command("/mode plan", &[], &[]), None, "no options, no option commands");
    }

    #[test]
    fn option_items_come_in_their_categories_order() {
        let effort = select("effort", "Effort", OptionCategory::ThoughtLevel, "medium", vec![choice("medium", "Medium")]);
        let config = select("ctx", "Context", OptionCategory::ModelConfig, "1m", vec![]);
        let other = toggle("fast", "Fast mode", true);
        let options = [other, config, effort, model(), mode()];
        let items: Vec<(String, String)> = option_items(&options).into_iter().map(|item| (item.name, item.value)).collect();
        let want = [("Mode", "Auto"), ("Model", "Opus"), ("Effort", "Medium"), ("Context", "1m"), ("Fast mode", "On")];
        assert_eq!(items, want.map(|(name, value)| (name.to_string(), value.to_string())), "a current value not among the choices");
        assert_eq!(option_items(&[toggle("fast", "Fast mode", false)])[0].kind, ItemKind::OnOff { on: false });
        assert!(option_items(&[]).is_empty());
    }

    #[test]
    fn next_mode_wraps_and_needs_two_choices() {
        let value = |value: &str| OptionValue::Choice { value: value.into() };
        assert_eq!(next_mode(&[model(), mode()]), Some(("mode".into(), value("accept"))));
        let two = vec![choice("manual", "Manual"), choice("plan", "Plan")];
        let last = select("mode", "Mode", OptionCategory::Mode, "plan", two);
        assert_eq!(next_mode(&[last]), Some(("mode".into(), value("manual"))), "wraps");
        let unknown = select("mode", "Mode", OptionCategory::Mode, "gone", vec![choice("a", "A"), choice("b", "B")]);
        assert_eq!(next_mode(&[unknown]), Some(("mode".into(), value("a"))));
        assert_eq!(next_mode(&[model()]), None, "no mode option");
        let one = select("mode", "Mode", OptionCategory::Mode, "a", vec![choice("a", "A")]);
        assert_eq!(next_mode(&[one]), None, "one choice");
    }

    /// A select's menu under the input: the ungrouped choices first, then
    /// each group under its name in the order the names first come, the
    /// current choice marked; a toggle has none.
    #[test]
    fn a_selects_menu_groups_its_choices_and_marks_the_current_one() {
        let choices = vec![
            OptionChoice { value: "auto".into(), name: "Auto".into(), description: None, group: None, efforts: None, mode: None },
            OptionChoice { value: "opus".into(), name: "Opus".into(), description: Some("Best".into()), group: Some("Anthropic".into()), efforts: None, mode: None },
            OptionChoice { value: "gpt".into(), name: "GPT".into(), description: None, group: Some("OpenAI".into()), efforts: None, mode: None },
            OptionChoice { value: "sonnet".into(), name: "Sonnet".into(), description: None, group: Some("Anthropic".into()), efforts: None, mode: None },
        ];
        let row = |value: &str, name: &str, description: Option<&str>, current: bool| MenuRow::Choice {
            value: value.into(),
            name: name.into(),
            description: description.map(Into::into),
            current,
            recommended: false,
        };
        assert_eq!(
            menu_rows(&choices, "opus"),
            [
                row("auto", "Auto", None, false),
                MenuRow::Group("Anthropic".into()),
                row("opus", "Opus", Some("Best"), true),
                row("sonnet", "Sonnet", None, false),
                MenuRow::Group("OpenAI".into()),
                row("gpt", "GPT", None, false),
            ]
        );
        assert!(menu_rows(&choices, "gone").iter().all(|r| !matches!(r, MenuRow::Choice { current: true, .. })), "none current");
        let items = option_items(&[toggle("fast", "Fast mode", false), model()]);
        assert!(items.iter().find(|item| item.id == "fast").is_some_and(|item| item.kind == ItemKind::OnOff { on: false }));
        assert!(items
            .iter()
            .find(|item| item.id == "model")
            .is_some_and(|item| matches!(&item.kind, ItemKind::Select { choices } if !choices.is_empty())));
    }

    #[test]
    fn the_options_palette_lists_options_then_choices() {
        let mut grouped = model();
        grouped.kind = OptionControl::Select {
            current: "sonnet".into(),
            choices: vec![
                OptionChoice { value: "auto".into(), name: "Auto".into(), description: None, group: None, efforts: None, mode: None },
                OptionChoice { value: "opus".into(), name: "Opus".into(), description: Some("Best".into()), group: Some("Anthropic".into()), efforts: None, mode: None },
                OptionChoice { value: "gpt".into(), name: "GPT".into(), description: None, group: Some("OpenAI".into()), efforts: None, mode: None },
                OptionChoice { value: "sonnet".into(), name: "Sonnet".into(), description: None, group: Some("Anthropic".into()), efforts: None, mode: None },
            ],
        };
        let options = [toggle("fast", "Fast mode", false), grouped, mode()];
        let all = options_palette(&options, None).unwrap();
        let rows: Vec<&str> = all.groups[0].rows.iter().map(|row| row.label.as_ref()).collect();
        assert_eq!(rows, ["Mode: Auto", "Model: Sonnet", "Fast mode: Off"]);
        assert_eq!(all.picks[1], OptionPick::Open { option: "model".into() });
        assert_eq!(
            all.picks[2],
            OptionPick::Set { option: "fast".into(), name: "Fast mode".into(), value: OptionValue::Toggle { on: true } }
        );
        let model = options_palette(&options, Some("model")).unwrap();
        let headings: Vec<Option<&str>> = model.groups.iter().map(|g| g.heading.as_ref().map(|h| h.as_ref())).collect();
        assert_eq!(headings, [None, Some("Anthropic"), Some("OpenAI")]);
        let rows: Vec<(&str, Option<&str>)> = model
            .groups
            .iter()
            .flat_map(|g| g.rows.iter().map(|r| (r.label.as_ref(), r.detail.as_ref().map(|d| d.as_ref()))))
            .collect();
        assert_eq!(rows, [("Auto", None), ("Opus", Some("Best")), ("Sonnet", Some("current")), ("GPT", None)]);
        let value = |v: &str| OptionValue::Choice { value: v.into() };
        let picks: Vec<Option<&OptionValue>> = model
            .picks
            .iter()
            .map(|pick| match pick {
                OptionPick::Set { value, .. } => Some(value),
                OptionPick::Keep => None,
                OptionPick::Open { .. } => unreachable!(),
            })
            .collect();
        // The current one asks nothing (`agents-ui-reference-gaps`).
        assert_eq!(picks, [Some(&value("auto")), Some(&value("opus")), None, Some(&value("gpt"))], "the rows' order");
        assert!(options_palette(&[], None).is_none());
        assert!(options_palette(&options, Some("gone")).is_none());
    }

    #[test]
    fn the_dump_lines() {
        let list = at_end("/co").unwrap();
        assert_eq!(
            list.lines(),
            "--- completion query=\"co\" highlighted=0\n/compact  <instructions>  Free up context\n/context    Show context usage\n"
        );
        let list = at_end("/model \"s").map(|c| c.lines());
        assert_eq!(list, None);
        let list = at_end("/model so").unwrap();
        assert_eq!(list.lines(), "--- completion command=\"model\" query=\"so\" highlighted=0\nSonnet\n");
        let escaped = Completion { query: "a\"b".into(), ..list };
        assert!(escaped.lines().starts_with("--- completion command=\"model\" query=\"a\\\"b\""));
    }

    #[test]
    fn the_cursor_in_a_command_word() {
        assert!(in_command("/co", 3) && in_command(" /co x", 6));
        assert!(!in_command("/co", 0) && !in_command("text", 2) && !in_command("/co\nx", 5));
    }

    // OpenSpec change `agents-air-extensions` task 4.4.

    fn skill(name: &str) -> SlashCommand {
        SlashCommand { skill: Some(crate::agent::transcript::SkillMark { path: format!("/skills/{name}.md") }), ..command(name, "a skill", None) }
    }

    fn with_skills(text: &str) -> Option<Completion> {
        let commands = vec![command("compact", "Free up context", None), skill("review"), skill("commit")];
        completion(text, text.len(), &commands, &[mode()])
    }

    #[test]
    fn skills_are_grouped_after_the_commands_when_both_show() {
        let list = with_skills("/").unwrap();
        assert_eq!(
            labels(&Some(list.clone())),
            ["/compact", "/mode", "/exit", "/review", "/commit"],
            "the commands in their order, then the skills in theirs"
        );
        assert_eq!(list.groups, Groups::CommandsAndSkills { skills: 3 });
        assert_eq!(list.groups.headings(), [("Commands", 0), ("Skills", 3)]);
        assert!(matches!(list.items[3].pick, Pick::Command { by: CommandBy::Skill, .. }));
        assert!(!CommandBy::Skill.is_brindle());
        // The highlight moves across the groups as across one list.
        assert_eq!(moved(2, list.items.len(), true), 3);
        assert_eq!(moved(3, list.items.len(), false), 2);
    }

    #[test]
    fn one_kind_shows_no_headings() {
        let commands = at_end("/").unwrap();
        assert_eq!(commands.groups, Groups::None, "commands only");
        assert_eq!(commands.groups.headings(), []);
        // Narrowed to skills alone: no headings either.
        let skills = with_skills("/re").unwrap();
        assert_eq!(labels(&Some(skills.clone())), ["/review"]);
        assert_eq!(skills.groups, Groups::None);
        // Narrowed across both groups, the order holds.
        let both = with_skills("/co").unwrap();
        assert_eq!(labels(&Some(both.clone())), ["/compact", "/commit"]);
        assert_eq!(both.groups, Groups::CommandsAndSkills { skills: 1 });
    }

    #[test]
    fn the_recommended_choice_is_marked_in_the_menu() {
        let recommended = |shown: &ShownOption| -> Vec<(String, bool)> {
            shown
                .menu
                .iter()
                .filter_map(|row| match row {
                    MenuRow::Choice { name, recommended, .. } => Some((name.clone(), *recommended)),
                    MenuRow::Group(_) => None,
                })
                .collect()
        };
        let choices = vec![choice("low", "Low"), choice("medium", "Medium"), choice("high", "High")];
        let mut effort = select("effort", "Effort", OptionCategory::ThoughtLevel, "high", choices);
        let none = shown_option(&effort);
        assert!(recommended(&none).iter().all(|(_, mark)| !mark), "no recommendation, no mark");
        effort.recommended = Some("medium".into());
        let shown = shown_option(&effort);
        assert_eq!(
            recommended(&shown),
            [("Low".to_string(), false), ("Medium".to_string(), true), ("High".to_string(), false)]
        );
        assert_eq!(checked(&shown)[2], ("High".to_string(), true), "the current one stays checked");
        assert_eq!(shown.value, "High");
        // The palette lists the choices as before.
        let palette = options_palette(&[effort], Some("effort")).unwrap();
        assert_eq!(palette.picks.len(), 3);
    }

    #[test]
    fn a_full_access_modes_value_is_destructive() {
        use crate::agent::transcript::ModeKind;
        let kinded = |value: &str, name: &str, kind: ModeKind| OptionChoice { mode: Some(kind), ..choice(value, name) };
        let choices = vec![
            kinded("default", "Default", ModeKind::Standard),
            kinded("acceptEdits", "Accept Edits", ModeKind::Standard),
            kinded("plan", "Plan", ModeKind::Plan),
            kinded("bypassPermissions", "Bypass Permissions", ModeKind::FullAccess),
        ];
        let bypass = select("mode", "Mode", OptionCategory::Mode, "bypassPermissions", choices.clone());
        let shown = shown_option(&bypass);
        assert_eq!((shown.value.as_str(), shown.tone), ("Bypass Permissions", ValueTone::Destructive));
        let items = option_items(&[bypass]);
        assert_eq!(items[0].tone, ValueTone::Destructive);
        let standard = select("mode", "Mode", OptionCategory::Mode, "acceptEdits", choices);
        assert_eq!(shown_option(&standard).tone, ValueTone::Plain);
        assert_eq!(shown_option(&mode()).tone, ValueTone::Plain, "no kind");
        assert_eq!(shown_option(&toggle("fast", "Fast", true)).tone, ValueTone::Plain);
    }
}
