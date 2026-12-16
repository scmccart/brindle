use std::collections::BTreeMap;

use brindle_remote_protocol::client::OptionValue;
use brindle_transcript::{
    ChoiceEfforts, Event, LIST_LIMIT, LIST_PAGE_ROOM, MAX_CHOICES, MAX_COMMANDS, MAX_LIST_PAGES, MAX_OPTIONS, MAX_PATH,
    NoticeLevel, NoticeWeight, OptionCategory, OptionChoice, OptionControl, OptionDefault, SessionOption, SkillMark,
    SlashCommand, TEXT_CHUNK, clean, command_pages, option_pages, pages_len,
};

use crate::acp::forms::{Offered, OfferedOption, OptionKey};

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

/// The most efforts a model choice keeps, each kept whole (OpenSpec change
/// `agents-bounds-no-silent-loss`, decision 7, answered 2026-12-15), so a
/// choice always fits one page.
pub const MAX_EFFORTS: usize = 16;

/// A text of `bytes` bytes at most as JSON writes it once cleaned: every
/// byte escaped to two (a quote or a backslash; `clean` leaves no control
/// character), and its quotes.
const fn escaped(bytes: usize) -> usize {
    2 * bytes + 2
}

/// The largest command as a page holds it (decision 5): a name and a hint
/// of [`MAX_OPTION_NAME`], a description of [`MAX_OPTION_DESCRIPTION`], a
/// skill path of [`MAX_PATH`], and the option it sets (three ids of
/// [`MAX_OPTION_ID`]), escaped, with 128 bytes for its keys.
const LARGEST_COMMAND: usize = 2 * escaped(MAX_OPTION_NAME)
    + escaped(MAX_OPTION_DESCRIPTION)
    + escaped(MAX_PATH)
    + 3 * escaped(MAX_OPTION_ID)
    + 128;

/// The largest option's fields with no choice: an id, a current value, a
/// recommendation and a default's two values of [`MAX_OPTION_ID`], a name
/// and a category name of [`MAX_OPTION_NAME`], a description of
/// [`MAX_OPTION_DESCRIPTION`], escaped, with 256 bytes for its keys.
const LARGEST_OPTION_FIELDS: usize = 5 * escaped(MAX_OPTION_ID)
    + 2 * escaped(MAX_OPTION_NAME)
    + escaped(MAX_OPTION_DESCRIPTION)
    + 256;

/// The largest choice: a value of [`MAX_OPTION_ID`], a name and a group of
/// [`MAX_OPTION_NAME`], a description of [`MAX_OPTION_DESCRIPTION`], and
/// [`MAX_EFFORTS`] efforts and their recommendation of `MAX_OPTION_ID`,
/// escaped, with 128 bytes for its keys and the efforts' separators.
const LARGEST_CHOICE: usize = escaped(MAX_OPTION_ID)
    + 2 * escaped(MAX_OPTION_NAME)
    + escaped(MAX_OPTION_DESCRIPTION)
    + (MAX_EFFORTS + 1) * (escaped(MAX_OPTION_ID) + 1)
    + 128;

// A command is never split, and a choice never is: the largest of each
// fits one page with the page's own fields, and the option's continuation
// (`more`, the option's id) besides (decision 5).
const _: () = assert!(LIST_PAGE_ROOM + LARGEST_COMMAND <= TEXT_CHUNK);
const _: () = assert!(LIST_PAGE_ROOM + LARGEST_OPTION_FIELDS + LARGEST_CHOICE <= TEXT_CHUNK);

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

/// `text` shortened to at most `cap` bytes, at a character boundary and
/// ending in `…` (OpenSpec change `agents-bounds-no-silent-loss`, decision
/// 6); empty when `cap` leaves no room beside the `…`.
fn capped(text: &str, cap: usize) -> String {
    const ELLIPSIS: &str = "…";
    if text.len() <= cap {
        return text.to_owned();
    }
    let room = cap.saturating_sub(ELLIPSIS.len());
    if room == 0 {
        return String::new();
    }
    let (mut cut, _) = cut_at(text.to_owned(), room);
    cut.push_str(ELLIPSIS);
    cut
}

/// Whether a list's pages fit its budget: [`LIST_LIMIT`] together and at
/// most [`MAX_LIST_PAGES`] pages (decision 6).
fn within_budget(pages: &[Event]) -> bool {
    pages.len() <= MAX_LIST_PAGES && pages_len(pages) <= LIST_LIMIT
}

/// The largest cap in `0..=MAX_OPTION_DESCRIPTION` at which `fits` holds,
/// found by halving (a list's encoding grows with its cap); `None` when
/// even a cap of 0 doesn't fit.
fn largest_cap(fits: impl Fn(usize) -> bool) -> Option<usize> {
    if !fits(0) {
        return None;
    }
    let (mut low, mut high) = (0, MAX_OPTION_DESCRIPTION);
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        if fits(mid) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    Some(low)
}

/// The largest `n` in `0..=len` at which `fits` holds, by halving (fewer
/// entries always fit when more do); 0 when none does.
fn most_that_fit(len: usize, fits: impl Fn(usize) -> bool) -> usize {
    let (mut low, mut high) = (0, len);
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        if fits(mid) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    low
}

/// The commands kept of those offered (decisions 6 and 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct KeptCommands {
    pub commands: Vec<SlashCommand>,
    /// Descriptions shortened to fit the budget.
    pub shortened: usize,
    /// Typeable commands left out: past [`MAX_COMMANDS`], or for the
    /// budget.
    pub left_out: usize,
    /// Commands that can't be typed.
    pub untypeable: usize,
}

/// `commands` with every description capped at `cap`.
fn commands_capped(commands: &[SlashCommand], cap: usize) -> Vec<SlashCommand> {
    commands
        .iter()
        .map(|command| SlashCommand {
            description: capped(&command.description, cap),
            ..command.clone()
        })
        .collect()
}

/// The commands kept of those offered (`agents-commands` decision 2;
/// `agents-bounds-no-silent-loss` decision 6): typeable ones, at most
/// [`MAX_COMMANDS`], their texts cleaned and cut; then, when their pages
/// pass the budget, every description shortened to the largest shared cap
/// that fits, so the longest are shortened first; and only when even empty
/// descriptions don't fit, commands left out from the end.
fn bounded_commands(offered: Vec<SlashCommand>) -> KeptCommands {
    let mut commands = Vec::new();
    let (mut left_out, mut untypeable) = (0, 0);
    for command in offered {
        if !typeable(&command.name) {
            untypeable += 1;
            continue;
        }
        if commands.len() == MAX_COMMANDS {
            left_out += 1;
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
        commands.push(command);
    }
    let fits = |commands: &[SlashCommand], cap: usize| within_budget(&command_pages(&commands_capped(commands, cap)));
    if within_budget(&command_pages(&commands)) {
        return KeptCommands { commands, shortened: 0, left_out, untypeable };
    }
    // Names, hints, skill paths and option ids alone too large: the last
    // commands go until the rest fit with empty descriptions.
    let n = most_that_fit(commands.len(), |n| fits(&commands[..n], 0));
    left_out += commands.len() - n;
    commands.truncate(n);
    let cap = largest_cap(|cap| fits(&commands, cap)).unwrap_or(0);
    let shortened = commands.iter().filter(|command| command.description.len() > cap).count();
    KeptCommands {
        commands: commands_capped(&commands, cap),
        shortened,
        left_out,
        untypeable,
    }
}

/// Whether an option id or choice value can be kept whole.
fn settable(value: &str) -> bool {
    value.len() <= MAX_OPTION_ID && !value.chars().any(char::is_control)
}

/// What [`bounded_options`] kept and left out (decisions 7 and 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct KeptOptions {
    pub options: Vec<SessionOption>,
    pub keys: BTreeMap<String, OptionKey>,
    /// Descriptions shortened to fit the budget.
    pub shortened: usize,
    /// Settable options left out: past [`MAX_OPTIONS`], or for the budget.
    pub left_out: usize,
    /// Options that couldn't be kept: an id or current value Brindle
    /// can't send back, or an id already kept.
    pub unsettable: usize,
    /// Choices whose value Brindle can't send back.
    pub unsettable_choices: usize,
    /// Each kept option that left settable choices out past
    /// [`MAX_CHOICES`]: its id, its name, and how many.
    pub choices_left_out: Vec<(String, String, usize)>,
    /// Each kept option one of whose choices left settable efforts out
    /// past [`MAX_EFFORTS`]: its id and name.
    pub efforts_left_out: Vec<(String, String)>,
}

/// `options` with every option's and choice's description capped at `cap`.
fn options_capped(options: &[SessionOption], cap: usize) -> Vec<SessionOption> {
    options
        .iter()
        .map(|option| {
            let mut option = option.clone();
            option.description = option.description.as_deref().map(|text| capped(text, cap));
            if let OptionControl::Select { choices, .. } = &mut option.kind {
                for choice in choices {
                    choice.description = choice.description.as_deref().map(|text| capped(text, cap));
                }
            }
            option
        })
        .collect()
}

/// Whether `options` fit the budget as they go out: their defaults
/// resolved, in pages.
fn options_fit(options: &[SessionOption]) -> bool {
    within_budget(&option_pages(&resolve_defaults(options.to_vec())))
}

/// The options kept of those offered and their keys by id
/// (`agents-commands` decision 2; `agents-bounds-no-silent-loss` decisions
/// 6 and 7): at most [`MAX_OPTIONS`] with unique, settable ids, each with
/// at most [`MAX_CHOICES`] settable choices, the current one always among
/// them, their texts cleaned and cut; then, past the budget, every
/// description shortened to the largest shared cap that fits, and only
/// when even empty descriptions don't fit, whole options left out from
/// the end.
fn bounded_options(offered: Vec<OfferedOption>) -> KeptOptions {
    let mut options: Vec<SessionOption> = Vec::new();
    let mut keys = BTreeMap::new();
    let (mut left_out, mut unsettable, mut unsettable_choices) = (0, 0, 0);
    let mut choices_left_out = Vec::new();
    let mut efforts_left_out = Vec::new();
    for OfferedOption { option, key } in offered {
        if !settable(&option.id) || keys.contains_key(&option.id) {
            unsettable += 1;
            continue;
        }
        if options.len() == MAX_OPTIONS {
            left_out += 1;
            continue;
        }
        let name = trimmed(&option.name, MAX_OPTION_NAME);
        let kind = match option.kind {
            OptionControl::Select { current, choices } => {
                if !settable(&current) {
                    unsettable += 1;
                    continue;
                }
                let offered = choices.len();
                let mut choices: Vec<OptionChoice> =
                    choices.into_iter().filter(|choice| settable(&choice.value)).collect();
                unsettable_choices += offered - choices.len();
                if choices.len() > MAX_CHOICES {
                    choices_left_out.push((option.id.clone(), name.clone(), choices.len() - MAX_CHOICES));
                    // The current choice is always kept: in the last place
                    // when it falls past it.
                    if let Some(at) = choices.iter().position(|choice| choice.value == current)
                        && at >= MAX_CHOICES
                    {
                        choices.swap(at, MAX_CHOICES - 1);
                    }
                    choices.truncate(MAX_CHOICES);
                }
                let mut efforts_cut = false;
                let choices = choices
                    .into_iter()
                    .map(|choice| OptionChoice {
                        value: choice.value,
                        name: trimmed(&choice.name, MAX_OPTION_NAME),
                        description: choice
                            .description
                            .map(|text| trimmed(&text, MAX_OPTION_DESCRIPTION)),
                        group: choice.group.map(|group| trimmed(&group, MAX_OPTION_NAME)),
                        efforts: choice.efforts.and_then(|efforts| {
                            let (kept, cut) = bounded_efforts(efforts);
                            efforts_cut |= cut;
                            kept
                        }),
                        mode: choice.mode,
                    })
                    .collect();
                if efforts_cut {
                    efforts_left_out.push((option.id.clone(), name.clone()));
                }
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
            name,
            description: option
                .description
                .map(|text| trimmed(&text, MAX_OPTION_DESCRIPTION)),
            category,
            kind,
            default: None,
            recommended,
        };
        keys.insert(option.id.clone(), key);
        options.push(option);
    }
    let mut shortened = 0;
    if !options_fit(&options) {
        // The last options go until the rest fit with empty descriptions,
        // then every description takes the largest cap that fits.
        let n = most_that_fit(options.len(), |n| options_fit(&options_capped(&options[..n], 0)));
        left_out += options.len() - n;
        for gone in options.drain(n..) {
            keys.remove(&gone.id);
            choices_left_out.retain(|(id, _, _)| *id != gone.id);
            efforts_left_out.retain(|(id, _)| *id != gone.id);
        }
        let cap = largest_cap(|cap| options_fit(&options_capped(&options, cap))).unwrap_or(0);
        shortened = descriptions_past(&options, cap);
        options = options_capped(&options, cap);
    }
    KeptOptions {
        options,
        keys,
        shortened,
        left_out,
        unsettable,
        unsettable_choices,
        choices_left_out,
        efforts_left_out,
    }
}

/// How many of the options' and their choices' descriptions pass `cap`.
fn descriptions_past(options: &[SessionOption], cap: usize) -> usize {
    options
        .iter()
        .map(|option| {
            let own = usize::from(option.description.as_ref().is_some_and(|text| text.len() > cap));
            let choices = match &option.kind {
                OptionControl::Select { choices, .. } => choices
                    .iter()
                    .filter(|choice| choice.description.as_ref().is_some_and(|text| text.len() > cap))
                    .count(),
                OptionControl::Toggle { .. } => 0,
            };
            own + choices
        })
        .sum()
}

/// A choice's efforts (`agents-air-extensions`, decision 4;
/// `agents-bounds-no-silent-loss`, decision 7): at most [`MAX_EFFORTS`]
/// values Brindle could send back, each kept whole, since the
/// recommendation and a thought level's `default` are matched by value;
/// kept only when the recommendation is one of them. Says too whether a
/// settable effort was left out past the bound.
fn bounded_efforts(efforts: ChoiceEfforts) -> (Option<ChoiceEfforts>, bool) {
    let settable_values: Vec<String> = efforts.values.into_iter().filter(|value| settable(value)).collect();
    let cut = settable_values.len() > MAX_EFFORTS;
    let values: Vec<String> = settable_values.into_iter().take(MAX_EFFORTS).collect();
    let kept = values.contains(&efforts.recommended).then_some(ChoiceEfforts {
        values,
        recommended: efforts.recommended,
    });
    (kept, cut)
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
            self.emit(Event::commands(Vec::new()));
        }
        if !self.s.transcript.options().is_empty() {
            self.emit(Event::options(Vec::new()));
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

    /// The agent's commands, bounded and cleaned (`agents-commands`
    /// decision 2): when they differ from the held ones, their pages
    /// (`agents-bounds-no-silent-loss` decision 5), a `normal` warning for
    /// typeable commands left out, and a `detail` notice for those that
    /// can't be typed or read (decision 8); shortening says nothing.
    pub(super) fn offer_commands(&mut self, offered: Vec<SlashCommand>, unreadable: usize) {
        let total = offered.len().saturating_add(unreadable);
        let KeptCommands {
            commands,
            shortened: _,
            left_out,
            untypeable,
        } = bounded_commands(offered);
        if commands.as_slice() == self.s.transcript.commands() {
            return;
        }
        let kept = commands.len();
        for page in command_pages(&commands) {
            self.emit(page);
        }
        if left_out > 0 {
            self.notice(
                NoticeLevel::Warning, NoticeWeight::Normal,
                format!("the agent offered {total} commands; the last {left_out} aren't listed, and can still be typed"),
            );
        }
        if untypeable + unreadable > 0 {
            self.notice(
                NoticeLevel::Warning, NoticeWeight::Detail,
                format!("the agent offered {total} commands; {kept} are kept"),
            );
        }
    }

    /// The agent's options with their keys, bounded and cleaned
    /// (`agents-commands` decision 2): their pages when they differ from
    /// the held ones, a notice for each mode option whose value differs
    /// from the one `compare` names (decision 5), a `normal` warning for
    /// settable options, choices, and efforts left out, and a `detail`
    /// notice for those that can't be read or set
    /// (`agents-bounds-no-silent-loss` decision 8).
    pub(super) fn offer_options(&mut self, offered: Offered, compare: Compare) {
        let total = offered.options.len().saturating_add(offered.unreadable);
        let KeptOptions {
            options,
            keys,
            shortened: _,
            left_out,
            unsettable,
            unsettable_choices,
            choices_left_out,
            efforts_left_out,
        } = bounded_options(offered.options);
        let kept = options.len();
        if !self.replace_options(options, keys, compare) {
            // A list the same as the held one adds nothing.
            return;
        }
        let mut parts = Vec::new();
        if left_out > 0 {
            parts.push(format!("the agent offered {total} options; {left_out} aren't listed"));
        }
        for (_, name, count) in &choices_left_out {
            parts.push(format!("{name}: the last {count} of its choices aren't listed"));
        }
        for (_, name) in &efforts_left_out {
            parts.push(format!("{name}: some choices' efforts aren't listed"));
        }
        if !parts.is_empty() {
            self.notice(NoticeLevel::Warning, NoticeWeight::Normal, parts.join("; "));
        }
        if offered.unreadable + unsettable > 0 {
            self.notice(
                NoticeLevel::Warning, NoticeWeight::Detail,
                format!("the agent offered {total} options; {kept} are kept"),
            );
        }
        if unsettable_choices > 0 {
            self.notice(
                NoticeLevel::Warning, NoticeWeight::Detail,
                format!("the agent offered {unsettable_choices} choices Brindle can't set, which aren't listed"),
            );
        }
    }

    /// Holds `options` and their `keys`: an event when the list differs,
    /// then the mode notices; and, as the conversation's values are in
    /// effect, they are kept (`agents-option-restore` decision 5). Says
    /// whether the list differed, its pages sent
    /// (`agents-bounds-no-silent-loss` decision 5).
    pub(super) fn replace_options(
        &mut self,
        options: Vec<SessionOption>,
        keys: BTreeMap<String, OptionKey>,
        compare: Compare,
    ) -> bool {
        // Each time, so a model switch resolves the effort's default anew.
        let options = resolve_defaults(options);
        let before: BTreeMap<String, String> = mode_values(self.s.transcript.options());
        self.s.keys = keys;
        let changed = options.as_slice() != self.s.transcript.options();
        if changed {
            for page in option_pages(&options) {
                self.emit(page);
            }
        }
        if compare == Compare::None {
            return changed;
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
        changed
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

    /// `agents-bounds-no-silent-loss` 4.4: typeable commands past the
    /// bound are a `normal` warning, untypeable ones the `detail` count.
    #[test]
    fn untypeable_commands_and_those_past_the_bound_are_left_out_each_said() {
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
            [
                format!("the agent offered {} commands; the last 4 aren't listed, and can still be typed", refs.len()),
                format!("the agent offered {} commands; {MAX_COMMANDS} are kept", refs.len()),
            ]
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

    /// `agents-transcript-verbosity` 2.1: the untypeable count is `detail`
    /// and a dropped line's notice is `normal`; and
    /// `agents-bounds-no-silent-loss` 4.4: typeable commands left out are a
    /// `normal` warning.
    #[test]
    fn the_untypeable_count_is_a_detail_notice_and_commands_left_out_and_a_dropped_line_normal() {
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
        let mut names: Vec<String> = (0..MAX_COMMANDS + 4).map(|n| format!("c{n}")).collect();
        names.push("two words".into());
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        agent.feed(&commands_update(&refs));
        assert_eq!(weights(&agent), [NoticeWeight::Normal, NoticeWeight::Detail]);
        agent.feed("hello world");
        agent.feed(&said("hi"));
        assert_eq!(weights(&agent), [NoticeWeight::Normal, NoticeWeight::Detail, NoticeWeight::Normal]);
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
        // The settable ones left out, and the choices past the bound, are
        // a `normal` warning; the unsettable id the `detail` count.
        assert_eq!(
            agent.notices(),
            [
                format!("the agent offered {} options; 3 aren't listed; Many: the last 3 of its choices aren't listed", MAX_OPTIONS + 4),
                format!("the agent offered {} options; {MAX_OPTIONS} are kept", MAX_OPTIONS + 4),
            ]
        );
        // A list past the budget even with no descriptions keeps the
        // options that fit, from the start, in pages within one event.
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
        let out = agent.feed(&update(json!({"sessionUpdate": "config_option_update", "configOptions": huge})));
        let kept = option_ids(&agent).len();
        assert!(kept > 1 && kept < MAX_OPTIONS, "{kept}");
        assert_eq!(option_ids(&agent)[kept - 1], format!("o{}", kept - 1));
        let pages = option_pages(agent.s.transcript.options());
        assert!(within_budget(&pages) && pages.len() > 1);
        assert!(out.events.iter().all(|event| event.encoded_len() <= TEXT_CHUNK));
        assert_eq!(
            agent.notices(),
            [format!("the agent offered {} options; {} aren't listed", MAX_OPTIONS + 1, MAX_OPTIONS + 1 - kept)]
        );
    }

    // --- the list budget (agents-bounds-no-silent-loss, decisions 6-8) ---

    /// An `available_commands_update` of `commands` as JSON.
    fn commands_json(commands: Vec<Value>) -> String {
        update(json!({"sessionUpdate": "available_commands_update", "availableCommands": commands}))
    }

    /// `count` commands `c0`… whose descriptions are `description`.
    fn described(count: usize, description: &str) -> Vec<Value> {
        (0..count).map(|n| json!({"name": format!("c{n}"), "description": description})).collect()
    }

    #[test]
    fn claudes_captured_commands_are_kept_whole() {
        let capture = include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-mcp-skill.log");
        let commands = capture
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line.split_once('\t')?.1).ok())
            .filter_map(|line| {
                let update = &line["params"]["update"];
                (update["sessionUpdate"] == "available_commands_update").then(|| update["availableCommands"].clone())
            })
            .max_by_key(|commands| commands.as_array().map_or(0, Vec::len))
            .expect("the capture's commands");
        let offered = commands.as_array().map_or(0, Vec::len);
        let mut agent = Agent::ready();
        let out = agent.feed(&update(json!({"sessionUpdate": "available_commands_update", "availableCommands": commands})));
        assert_eq!(agent.s.transcript.commands().len(), offered);
        assert!(agent.s.transcript.commands().iter().all(|command| !command.description.ends_with('…')));
        assert!(shape(&out.events).len() > 1, "in pages: {:?}", shape(&out.events));
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
    }

    #[test]
    fn many_long_commands_are_kept_whole_in_several_pages() {
        let mut agent = Agent::ready();
        let out = agent.feed(&commands_json(described(MAX_COMMANDS, &"d".repeat(1024))));
        let commands = agent.s.transcript.commands();
        assert_eq!(commands.len(), MAX_COMMANDS);
        assert!(commands.iter().all(|command| command.description.len() == 1024));
        let pages = shape(&out.events);
        assert!(pages.len() > 1 && pages.iter().all(|page| page.starts_with("commands ")), "{pages:?}");
        assert!(out.events.iter().all(|event| event.encoded_len() <= TEXT_CHUNK));
        assert!(agent.notices().is_empty());
        assert!(!agent.s.transcript.has_pending_list(), "a step leaves no list pending");
    }

    #[test]
    fn descriptions_that_escape_past_the_budget_are_shortened_with_no_notice() {
        let mut agent = Agent::ready();
        let mut offered = described(MAX_COMMANDS - 1, &"\"".repeat(1024));
        offered.push(json!({"name": "short", "description": "a short description!"}));
        agent.feed(&commands_json(offered));
        let commands = agent.s.transcript.commands();
        assert_eq!(commands.len(), MAX_COMMANDS);
        assert!(commands[..MAX_COMMANDS - 1].iter().all(|command| command.description.ends_with('…')));
        assert_eq!(commands[MAX_COMMANDS - 1].description, "a short description!", "kept whole");
        assert!(within_budget(&command_pages(commands)));
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
        assert!(!agent.s.transcript.has_pending_list());
    }

    #[test]
    fn the_cap_is_the_largest_that_fits() {
        let offered: Vec<SlashCommand> = (0..MAX_COMMANDS)
            .map(|n| SlashCommand {
                name: format!("c{n}"),
                description: "\"".repeat(1024),
                hint: None,
                skill: None,
                sets: None,
                prefix: false,
            })
            .collect();
        let kept = bounded_commands(offered.clone());
        assert_eq!((kept.shortened, kept.left_out), (MAX_COMMANDS, 0));
        let cap = kept.commands[0].description.len();
        assert!(within_budget(&command_pages(&kept.commands)));
        // One byte more doesn't fit.
        assert!(!within_budget(&command_pages(&commands_capped(&offered, cap + 1))), "{cap}");
    }

    #[test]
    fn commands_whose_names_alone_pass_the_budget_leave_the_last_out() {
        let mut agent = Agent::ready();
        // Hints and skill paths of quotes, at their bounds, pass 2 KiB a
        // command alone.
        let offered: Vec<Value> = (0..MAX_COMMANDS)
            .map(|n| {
                json!({"name": format!("c{n}"), "description": "d", "input": {"hint": "\"".repeat(MAX_OPTION_NAME)},
                       "_meta": {"jetbrains": {"air": {"version": 1, "kind": "skill",
                                 "skillPath": "\"".repeat(MAX_PATH)}}}})
            })
            .collect();
        agent.feed(&commands_json(offered));
        let kept = agent.s.transcript.commands().len();
        assert!(kept < MAX_COMMANDS && kept > 0, "{kept}");
        assert_eq!(agent.s.transcript.commands()[kept - 1].name, format!("c{}", kept - 1));
        assert!(within_budget(&command_pages(agent.s.transcript.commands())));
        assert_eq!(
            agent.notices(),
            [format!(
                "the agent offered {MAX_COMMANDS} commands; the last {} aren't listed, and can still be typed",
                MAX_COMMANDS - kept
            )]
        );
    }

    /// A model option of `count` choices `m0`… with 1 KiB descriptions,
    /// current `current`.
    fn long_model(count: usize, current: &str) -> Value {
        let choices: Vec<Value> = (0..count)
            .map(|n| json!({"value": format!("m{n}"), "name": format!("M{n}"), "description": "d".repeat(1024)}))
            .collect();
        json!({"id": "model", "name": "Model", "category": "model", "type": "select",
               "currentValue": current, "options": choices})
    }

    #[test]
    fn a_long_model_option_is_kept_whole_in_pages() {
        let mut agent = Agent::ready();
        let out = agent.feed(&update(json!({"sessionUpdate": "config_option_update",
                                            "configOptions": [long_model(200, "m0")]})));
        let OptionControl::Select { choices, .. } = current_of(&agent, "model") else {
            panic!("not a select");
        };
        assert_eq!(choices.len(), 200);
        assert!(choices.iter().all(|choice| choice.description.as_deref().map(str::len) == Some(1024)));
        let pages = shape(&out.events);
        assert!(pages.len() > 1, "{pages:?}");
        assert!(out.events.iter().any(|event| matches!(event, Event::Options { more: Some(_), .. })));
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
        assert!(!agent.s.transcript.has_pending_list());
    }

    /// The spec's "Too many choices".
    #[test]
    fn a_current_choice_past_the_bound_is_kept_in_the_last_place() {
        let mut agent = Agent::ready();
        agent.feed(&update(json!({"sessionUpdate": "config_option_update",
                                  "configOptions": [long_model(300, "m279")]})));
        let OptionControl::Select { choices, current } = current_of(&agent, "model") else {
            panic!("not a select");
        };
        assert_eq!(current, "m279");
        assert_eq!(choices.len(), MAX_CHOICES);
        assert_eq!(choices[MAX_CHOICES - 1].value, "m279");
        assert_eq!(choices[MAX_CHOICES - 2].value, format!("m{}", MAX_CHOICES - 2));
        assert_eq!(agent.notices(), ["Model: the last 44 of its choices aren't listed"]);
    }

    #[test]
    fn efforts_past_their_bound_are_said_and_unsettable_ones_left_out() {
        let mut agent = Agent::ready();
        let efforts: Vec<String> = (0..MAX_EFFORTS + 2).map(|n| format!("e{n}")).collect();
        let options = json!([{"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": "opus", "options": [{"value": "opus", "name": "Opus",
            "_meta": {"jetbrains": {"air": {"version": 1, "reasoningEfforts": {"values": efforts, "recommended": "e0"}}}}}]}]);
        agent.feed(&update(json!({"sessionUpdate": "config_option_update", "configOptions": options})));
        let OptionControl::Select { choices, .. } = current_of(&agent, "model") else {
            panic!("not a select");
        };
        assert_eq!(choices[0].efforts.as_ref().map(|efforts| efforts.values.len()), Some(MAX_EFFORTS));
        assert_eq!(agent.notices(), ["Model: some choices' efforts aren't listed"]);
    }

    #[test]
    fn a_list_the_same_as_the_held_one_adds_nothing() {
        let mut agent = Agent::ready();
        let names: Vec<String> = (0..MAX_COMMANDS + 44).map(|n| format!("c{n}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        agent.feed(&commands_update(&refs));
        assert_eq!(
            agent.notices(),
            [format!("the agent offered {} commands; the last 44 aren't listed, and can still be typed", MAX_COMMANDS + 44)]
        );
        assert_eq!(agent.feed(&commands_update(&refs)).events, []);
        let model = json!({"sessionUpdate": "config_option_update", "configOptions": [long_model(300, "m0")]});
        let notices = agent.notices().len();
        agent.feed(&update(model.clone()));
        assert_eq!(agent.notices().len(), notices + 1);
        assert_eq!(agent.feed(&update(model)).events, []);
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
        let options = bounded_options(vec![offered(model), offered(gone)]).options;
        assert_eq!(options[0].recommended.as_deref(), Some("opus"));
        assert_eq!(options[1].recommended, None);
    }

    #[test]
    fn efforts_are_kept_only_when_their_recommendation_is_one_of_them() {
        assert_eq!(
            bounded_efforts(efforts(&["low", "high"], "high")),
            (Some(efforts(&["low", "high"], "high")), false)
        );
        assert_eq!(bounded_efforts(efforts(&["low", "high"], "max")), (None, false));
        // At most `MAX_EFFORTS`, each whole; those past them are said.
        let many: Vec<String> = (0..MAX_EFFORTS + 5).map(|n| format!("e{n}")).collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        let (kept, cut) = bounded_efforts(efforts(&refs, "e0"));
        assert_eq!(kept.map(|kept| kept.values.len()), Some(MAX_EFFORTS));
        assert!(cut);
        // A recommendation past the bound leaves the efforts out.
        assert_eq!(bounded_efforts(efforts(&refs, &many[MAX_EFFORTS])), (None, true));
        // One Brindle couldn't send back is left out, not cut, and not
        // counted as one left out past the bound.
        let long = "x".repeat(MAX_OPTION_ID + 1);
        assert_eq!(bounded_efforts(efforts(&["low", &long, "lo\u{1b}w"], "low")), (Some(efforts(&["low"], "low")), false));
        let whole = "x".repeat(MAX_OPTION_ID);
        assert_eq!(bounded_efforts(efforts(&[&whole], &whole)), (Some(efforts(&[&whole], &whole)), false));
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
        }])
        .commands;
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
        let kept = bounded_commands(vec![plan("collaboration_mode".into(), "plan", Some("default"))]).commands;
        assert_eq!(kept[0].sets.as_ref().map(|sets| sets.option.as_str()), Some("collaboration_mode"));
        for command in [
            plan("x".repeat(MAX_OPTION_ID + 1), "plan", None),
            plan("c".into(), "pl\u{7}an", None),
            plan("c".into(), "plan", Some(&"d".repeat(MAX_OPTION_ID + 1))),
        ] {
            let kept = bounded_commands(vec![command]).commands;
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
