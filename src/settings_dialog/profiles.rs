//! The settings dialog's Profiles section: the profile list, and an editor
//! for every profile setting. Saving writes one profile's table with
//! `config_edit`; theme and font size preview on the profile's open tabs.
//!
//! [`ProfilesState`] holds the state and logic and has no GPUI dependency:
//! it reads the profiles from the config file's text it is given and
//! returns the [`ConfigEdit`] to write, never touching the file. The view
//! half, an `impl SettingsDialog`, follows it.

use std::borrow::Cow;
use std::path::Path;

use brindle_remote_protocol::client::MAX_STARTING_OPTIONS;

use crate::config::{
    AskCwd, OptionSetting, OptionTextProblem, Profile, ProfileBilling, ProfileKey, ProfileKind, RemoteRef, option_text_problem,
};
use crate::config_edit::{self, ConfigEdit, DefaultChange, FileText, IMPLICIT_PROFILE, ProfileRef};

use super::var_rows::{Context as RowContext, RowCheck, RowId, VarPart, VarRows};
use super::{ListMode, Step};

/// A profile in the list.
#[derive(Clone, Debug)]
pub struct ProfileEntry {
    /// The name it is listed (and looked up) by.
    pub name: String,
    /// Its `name` key as the file has it, which a write checks is still
    /// there: `None` when it has none (or a blank one).
    raw: Option<String>,
    /// A profile that can't be read carries its error.
    pub profile: Result<Profile, String>,
}

impl ProfileEntry {
    /// A readable agent profile: listed, deleted and moved, never edited
    /// or duplicated here.
    pub fn is_agent(&self) -> bool {
        match &self.profile {
            Ok(profile) => match profile.kind() {
                ProfileKind::Agent => true,
                ProfileKind::Terminal => false,
            },
            Err(_) => false,
        }
    }
}

/// A row of the profile list, as the view draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileRow {
    pub name: String,
    /// The profile's description, or why it can't be read.
    pub detail: String,
    pub readable: bool,
    /// An agent profile (`type = "agent"`): marked, and edited in the
    /// config file only.
    pub agent: bool,
    /// The digit of its ctrl-alt-N shortcut, for the first nine.
    pub hint: Option<String>,
    pub selected: bool,
    pub default: bool,
}

/// What the profile editor edits: a new profile, or the saved one with
/// this key.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    New,
    /// The saved profile `key` names, as the editor opened it: a save
    /// writes only what differs from `opened`.
    Saved { key: ProfileKey, opened: Box<Profile> },
}

impl Target {
    /// The saved profile's listed name.
    pub fn name(&self) -> Option<&str> {
        match self {
            Target::New => None,
            Target::Saved { key, .. } => Some(&key.name),
        }
    }
}

/// A setting the profile editor edits, in the editor's (and tab) order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    /// A new profile's type: terminal or agent.
    Type,
    Command,
    Args,
    Cwd,
    /// A list of variable and value rows (`env`).
    Env,
    /// A list of variable and secret-name rows (`secrets`, OpenSpec change
    /// `env-secrets`).
    Secrets,
    Theme,
    FontSize,
    Default,
    /// The remote the profile runs on: none, or one defined under Remotes.
    Remote,
    /// An agent's starting options, as rows.
    Options,
    /// An agent's run commands (`terminals`) switch.
    Terminals,
    /// An agent's "Share agent process" (`share_process`) switch.
    ShareProcess,
    /// An agent's "Brindle tools" (`brindle_tools`, OpenSpec change
    /// `agents-mcp-server`) switch.
    BrindleTools,
    /// An agent's "Billing" (`billing`, OpenSpec change
    /// `agents-billing-plan`): automatic, subscription or API.
    Billing,
    /// "Ask for directory" (`ask_cwd`, OpenSpec change
    /// `profiles-ask-directory` decision 6): default, always or never.
    AskCwd,
}

pub const FIELDS: [Field; 17] = [
    Field::Name,
    Field::Type,
    Field::Remote,
    Field::Command,
    Field::Args,
    Field::Cwd,
    Field::AskCwd,
    Field::Env,
    Field::Secrets,
    Field::Options,
    Field::Terminals,
    Field::ShareProcess,
    Field::BrindleTools,
    Field::Billing,
    Field::Theme,
    Field::FontSize,
    Field::Default,
];

/// The fields edited as text, in [`Values::texts`] order.
pub const TEXT_FIELDS: [Field; 5] = [Field::Name, Field::Command, Field::Args, Field::Cwd, Field::FontSize];

/// The fields edited as lists of variable rows.
pub const LIST_FIELDS: [Field; 2] = [Field::Env, Field::Secrets];

/// The types a new profile can be, in the Type select's order.
pub const PROFILE_KINDS: [ProfileKind; 2] = [ProfileKind::Terminal, ProfileKind::Agent];

/// The Ask for directory select's choices, in its order.
pub const ASK_CHOICES: [AskCwd; 3] = [AskCwd::KindDefault, AskCwd::Always, AskCwd::Never];

/// The Billing select's choices, in its order.
pub const BILLING_CHOICES: [ProfileBilling; 3] = [ProfileBilling::Auto, ProfileBilling::Subscription, ProfileBilling::Api];

/// A Billing choice as the select names it (`agents-billing-plan`,
/// decision 2 and the settings-dialog delta).
pub fn billing_label(billing: ProfileBilling) -> &'static str {
    match billing {
        ProfileBilling::Auto => "Automatic",
        ProfileBilling::Subscription => "Subscription",
        ProfileBilling::Api => "API, billed per use",
    }
}

/// A Billing choice as the editor's dump line names it.
fn billing_key(billing: ProfileBilling) -> &'static str {
    billing.key().unwrap_or("auto")
}

/// What the Billing field says under its select.
pub const BILLING_NOTE: &str = "Automatic follows what the agent reports of its login. Brindle never reads environment variables or credential files to guess.";

pub fn ask_label(ask: AskCwd) -> &'static str {
    match ask {
        AskCwd::KindDefault => "default",
        AskCwd::Always => "always",
        AskCwd::Never => "never",
    }
}

pub fn kind_label(kind: ProfileKind) -> &'static str {
    match kind {
        ProfileKind::Terminal => "terminal",
        ProfileKind::Agent => "agent",
    }
}

/// The remote a profile's editor has chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemotePick {
    /// `none`: the profile runs on this machine.
    Local,
    /// A remote by name: one the file defines, or one it doesn't (marked).
    Named(String),
    /// The profile's `remote` is an inline table, which is no longer read:
    /// no choice yet, and the editor can't save until there is one.
    Inline,
}

/// A remote the editor can choose: its name and its target as the editor
/// shows it beneath the choice (`ssh:A8`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteOption {
    pub name: String,
    /// `None` for a remote that can't be read: it is defined, but isn't
    /// a choice.
    pub target: Option<String>,
}

/// What the profile list shows for a profile's remote: the name, marked
/// when the file defines no such remote.
fn remote_shown(name: &str, remotes: &[RemoteOption]) -> String {
    if remotes.iter().any(|r| r.name == name) { name.to_string() } else { format!("{name} (not defined)") }
}

impl Field {
    pub fn label(self) -> &'static str {
        match self {
            Field::Name => "Name",
            Field::Type => "Type",
            Field::Command => "Command",
            Field::Args => "Arguments",
            Field::Cwd => "Directory",
            Field::Env => "Environment",
            Field::Secrets => "Secrets",
            Field::Theme => "Theme",
            Field::FontSize => "Font size",
            Field::Default => "Default",
            Field::Remote => "Remote",
            Field::Options => "Starting options",
            Field::Terminals => "Run commands",
            Field::ShareProcess => "Share agent process",
            Field::BrindleTools => "Brindle tools",
            Field::Billing => "Billing",
            Field::AskCwd => "Ask for directory",
        }
    }

    /// Placeholder text: what a blank field means.
    pub fn placeholder(self) -> &'static str {
        match self {
            Field::Command => "your shell",
            Field::Args => "shell words, e.g. -l",
            Field::Cwd => "default (home, or the current tab's directory)",
            Field::FontSize => "global size",
            Field::Name
            | Field::Type
            | Field::Env
            | Field::Secrets
            | Field::Theme
            | Field::Default
            | Field::Remote
            | Field::Options
            | Field::Terminals
            | Field::ShareProcess
            | Field::BrindleTools
            | Field::Billing
            | Field::AskCwd => "",
        }
    }

    pub fn text_index(self) -> Option<usize> {
        TEXT_FIELDS.iter().position(|f| *f == self)
    }
}

/// A word from the file that can't be written as a shell word (one with a
/// NUL character), so the field showing it can't give it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unquotable {
    word: String,
}

impl std::fmt::Display for Unquotable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} can't be written as a shell word", self.word)
    }
}

/// Words joined so `shlex::split` gives them back, or the first word that
/// can't be.
pub(super) fn join_words(words: &[String]) -> Result<String, Unquotable> {
    words.iter().map(|word| quote(word)).collect::<Result<Vec<_>, _>>().map(|quoted| quoted.join(" "))
}

fn quote(word: &str) -> Result<String, Unquotable> {
    shlex::try_quote(word).map(|q| q.into_owned()).map_err(|_| Unquotable { word: word.to_string() })
}

pub(super) fn split_words(text: &str) -> Result<Vec<String>, String> {
    shlex::split(text).ok_or_else(|| "not valid shell words (an unclosed quote?)".to_string())
}

/// The identity of one option row, minted by the editor and never reused:
/// the view keeps its inputs by it, so removing a row can't hand its
/// neighbour's inputs to another (`types R3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OptionRowId(u32);

impl OptionRowId {
    /// The id as a number, for an element id.
    pub fn get(self) -> u32 {
        self.0
    }
}

/// Which part of an option row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionPart {
    Key,
    Value,
}

/// What a row's part is called in the dump.
pub(super) fn var_part_label(part: VarPart) -> &'static str {
    match part {
        VarPart::Var => "variable",
        VarPart::Value => "value",
    }
}

/// One row of the Starting options field.
#[derive(Clone, Debug, PartialEq)]
struct OptionRow {
    id: OptionRowId,
    key: String,
    value: String,
    /// The entry the row was read with: a row left as it was gives it
    /// back as the file had it (`fast = "true"` stays text).
    read: Option<(String, OptionSetting)>,
}

impl OptionRow {
    fn blank(&self) -> bool {
        self.key.trim().is_empty() && self.value.trim().is_empty()
    }

    /// The setting the row gives: the entry it was read with when neither
    /// part was edited, else the value's text as `OptionSetting::from_field`.
    fn setting(&self) -> OptionSetting {
        match &self.read {
            Some((key, setting)) if *key == self.key && setting.field_text() == self.value => setting.clone(),
            Some(_) | None => OptionSetting::from_field(&self.value),
        }
    }
}

/// Where a field's problem is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    Field(Field),
    Option(OptionRowId, OptionPart),
    /// A part of a row of the Environment or Secrets list.
    Var(Field, RowId, VarPart),
}

/// A problem with the editor's values, shown at its field or row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid {
    pub at: At,
    pub why: String,
}

impl Invalid {
    fn field(field: Field, why: impl Into<String>) -> Self {
        Self { at: At::Field(field), why: why.into() }
    }
}

/// What the editor holds; compared with the starting values to tell
/// whether there are unsaved edits.
#[derive(Clone, Debug, PartialEq)]
struct Values {
    /// The profile's type: chosen for a new profile, fixed once saved.
    kind: ProfileKind,
    /// An agent's starting options, in the order shown.
    options: Vec<OptionRow>,
    /// An agent's `terminals`: kept while a terminal profile is edited.
    terminals: bool,
    /// An agent's `share_process` (OpenSpec change `agents-shared-process`,
    /// decision 15): kept while a terminal profile is edited.
    share_process: bool,
    /// An agent's `brindle_tools` (OpenSpec change `agents-mcp-server`,
    /// decision 15): kept while a terminal profile is edited.
    brindle_tools: bool,
    /// An agent's `billing` (OpenSpec change `agents-billing-plan`): kept
    /// while a terminal profile is edited.
    billing: ProfileBilling,
    /// `ask_cwd`, of either kind.
    ask: AskCwd,
    texts: [String; TEXT_FIELDS.len()],
    /// The Environment list (`env`).
    env: VarRows,
    /// The Secrets list (`secrets`).
    secrets: VarRows,
    /// `None` follows the global theme.
    theme: Option<String>,
    remote: RemotePick,
    default: bool,
}

impl Values {
    /// The values `p` shows, and the fields whose words can't be written as
    /// shell words: those show the words joined plainly, and can't be saved
    /// as they are (see [`ProfileEditor::result`]).
    fn from_profile(p: &Profile, default: bool) -> (Self, Vec<(Field, Unquotable)>) {
        let options = p
            .options
            .iter()
            .zip(0u32..)
            .map(|((key, setting), id)| OptionRow {
                id: OptionRowId(id),
                key: key.clone(),
                value: setting.field_text(),
                read: Some((key.clone(), setting.clone())),
            })
            .collect();
        let mut unquotable = Vec::new();
        let mut shown = |field: Field, words: Result<String, Unquotable>, plain: String| match words {
            Ok(words) => words,
            Err(reason) => {
                unquotable.push((field, reason));
                plain
            }
        };
        let args = shown(Field::Args, join_words(&p.args), p.args.join(" "));
        let texts = [
            p.name.clone(),
            p.command.clone().unwrap_or_default(),
            args,
            p.cwd.clone().unwrap_or_default(),
            p.font_size.map(|s| s.to_string()).unwrap_or_default(),
        ];
        let remote = match &p.remote {
            None => RemotePick::Local,
            Some(RemoteRef::Named(name)) => RemotePick::Named(name.clone()),
            Some(RemoteRef::Table) => RemotePick::Inline,
        };
        let values = Self {
            kind: p.kind(),
            options,
            terminals: p.terminals(),
            share_process: p.share_process(),
            brindle_tools: p.brindle_tools(),
            billing: p.billing(),
            ask: p.ask_cwd,
            texts,
            env: VarRows::from_env(&p.env),
            secrets: VarRows::from_secrets(p.secrets.map()),
            theme: p.theme.clone(),
            remote,
            default,
        };
        (values, unquotable)
    }

    fn text(&self, field: Field) -> &str {
        field.text_index().map_or("", |ix| &self.texts[ix])
    }
}

/// What is wrong with an option's key or text value, as the field says it.
fn text_problem(problem: OptionTextProblem) -> &'static str {
    match problem {
        OptionTextProblem::TooLong => "is over 1 KiB",
        OptionTextProblem::ControlCharacter => "holds a control character",
    }
}

/// The profile editor.
#[derive(Clone, Debug)]
pub struct ProfileEditor {
    /// The profile being edited; its key's name is the listed name, for
    /// renames and the preview.
    pub target: Target,
    /// The list selection to go back to on discard.
    return_to: Option<ProfileKey>,
    initial: Values,
    values: Values,
    /// The fields whose words from the file can't be written as shell
    /// words, until the field is edited. Each blocks saving, since the text
    /// it shows isn't what the file has.
    unquotable: Vec<(Field, Unquotable)>,
    /// "Follow global" (`None`), then every theme by name.
    pub theme_choices: Vec<Option<String>>,
    /// The remotes the file defines, which the Remote choice lists after
    /// `none`.
    remotes: Vec<RemoteOption>,
    /// The next option row's id: ids are never reused.
    next_option: u32,
}

impl ProfileEditor {
    fn new(
        profile: &Profile,
        target: Target,
        default: bool,
        return_to: Option<ProfileKey>,
        themes: &[String],
        remotes: &[RemoteOption],
    ) -> Self {
        let (values, unquotable) = Values::from_profile(profile, default);
        let mut theme_choices: Vec<Option<String>> = std::iter::once(None).chain(themes.iter().cloned().map(Some)).collect();
        // A theme that no longer exists stays choosable, so opening and
        // saving doesn't change it.
        if let Some(theme) = &profile.theme
            && !themes.contains(theme)
        {
            theme_choices.push(Some(theme.clone()));
        }
        let next_option = u32::try_from(values.options.len()).unwrap_or(u32::MAX);
        let remotes = remotes.to_vec();
        Self { target, return_to, initial: values.clone(), values, unquotable, theme_choices, remotes, next_option }
    }

    /// The type the editor edits: the chosen one for a new profile, the
    /// saved profile's otherwise.
    pub fn kind(&self) -> ProfileKind {
        self.values.kind
    }

    /// The editor's heading.
    pub fn title(&self) -> String {
        match (self.target.name(), self.values.kind) {
            (Some(name), ProfileKind::Terminal) => format!("Edit {name:?}"),
            (Some(name), ProfileKind::Agent) => format!("Edit agent {name:?}"),
            (None, ProfileKind::Terminal) => "New profile".to_string(),
            (None, ProfileKind::Agent) => "New agent profile".to_string(),
        }
    }

    /// What a blank `field` means, for the editor's type.
    pub fn placeholder(&self, field: Field) -> &'static str {
        match (self.values.kind, field) {
            (ProfileKind::Agent, Field::Command) => "an ACP agent's command, e.g. codex-acp",
            (ProfileKind::Agent, Field::Args) => "shell words, e.g. --acp",
            (ProfileKind::Agent, Field::Cwd) => "default (home, or where brindle agent ran)",
            (ProfileKind::Terminal | ProfileKind::Agent, _) => field.placeholder(),
        }
    }

    /// The note beside the buttons: what a save reaches, by type.
    pub fn note(&self) -> &'static str {
        match self.values.kind {
            ProfileKind::Terminal => {
                "Theme and font size show on this profile's tabs now; command, arguments, directory and environment apply to new tabs only."
            }
            ProfileKind::Agent => {
                "Theme and font size show on this profile's zones now. Running agents keep the rest; new zones and continued conversations take it, and starting options apply to new conversations."
            }
        }
    }

    /// The note beside the default checkbox: the current default can't be
    /// unticked.
    pub fn default_note(&self) -> &'static str {
        if self.default_locked() {
            "New tabs use this profile. Make another profile the default to change it."
        } else {
            "Use this profile for new tabs and windows"
        }
    }

    /// The theme select's labels: "follow global", then each theme, marked
    /// missing unless it is one of the `known` themes.
    pub fn theme_labels(&self, known: &[String]) -> Vec<String> {
        self.theme_choices
            .iter()
            .map(|theme| match theme {
                None => "follow global".to_string(),
                Some(name) if known.contains(name) => name.clone(),
                Some(name) => format!("{name} (missing)"),
            })
            .collect()
    }

    /// The options of select field `field`, in the editor's order, with the
    /// `known` themes; none for a field that isn't a select.
    pub fn choice_labels(&self, field: Field, known: &[String]) -> Vec<String> {
        match field {
            Field::Theme => self.theme_labels(known),
            Field::Type => PROFILE_KINDS.iter().map(|&k| kind_label(k).to_string()).collect(),
            Field::Remote => self.remote_labels(),
            Field::AskCwd => ASK_CHOICES.iter().map(|&ask| ask_label(ask).to_string()).collect(),
            Field::Billing => BILLING_CHOICES.iter().map(|&billing| billing_label(billing).to_string()).collect(),
            Field::Name
            | Field::Command
            | Field::Args
            | Field::Cwd
            | Field::Env
            | Field::Secrets
            | Field::FontSize
            | Field::Default
            | Field::Options
            | Field::Terminals
            | Field::ShareProcess
            | Field::BrindleTools => Vec::new(),
        }
    }

    /// The Billing choice (`billing`).
    pub fn billing(&self) -> ProfileBilling {
        self.values.billing
    }

    /// The Ask for directory choice (`ask_cwd`).
    pub fn ask(&self) -> AskCwd {
        self.values.ask
    }

    /// What the Ask for directory field says under its select: what
    /// `default` does for the profile's type (decision 6).
    pub fn ask_description(&self) -> &'static str {
        match self.values.kind {
            ProfileKind::Agent => "default asks when no directory is set",
            ProfileKind::Terminal => "default never asks",
        }
    }

    /// The Remote choice's choices: the remotes it can pick, `none` first
    /// (index 0), then each by name, a name the file doesn't define (a
    /// profile's own, still there until it is changed) marked as not
    /// defined.
    pub fn remote_choices(&self) -> Vec<RemotePick> {
        let mut choices = vec![RemotePick::Local];
        choices.extend(self.remotes.iter().filter(|r| r.target.is_some()).map(|r| RemotePick::Named(r.name.clone())));
        if let RemotePick::Named(name) = &self.values.remote
            && !choices.contains(&self.values.remote)
        {
            choices.push(RemotePick::Named(name.clone()));
        }
        choices
    }

    fn remote_labels(&self) -> Vec<String> {
        self.remote_choices()
            .into_iter()
            .map(|pick| match pick {
                RemotePick::Local | RemotePick::Inline => "none".to_string(),
                RemotePick::Named(name) => remote_shown(&name, &self.remotes),
            })
            .collect()
    }

    /// Whether the profile's start sets variables whose case doesn't count:
    /// only a profile on this machine, where the platform ignores it, as
    /// `start_secrets::wanted` decides for a start.
    fn env_ignores_case(&self) -> bool {
        matches!(self.values.remote, RemotePick::Local) && crate::session_env::LOCAL_ENV_IGNORES_CASE
    }

    /// The remote chosen, as the editor holds it.
    pub fn remote(&self) -> &RemotePick {
        &self.values.remote
    }

    /// The chosen remote's target, shown beneath the choice (`ssh:A8`);
    /// `None` for none, an inline table, or a remote the file doesn't
    /// define or can't read.
    pub fn remote_target(&self) -> Option<&str> {
        let RemotePick::Named(name) = &self.values.remote else { return None };
        self.remotes.iter().find(|r| r.name == *name)?.target.as_deref()
    }

    /// The chosen remote's name when the file defines it: what Edit remote
    /// opens.
    pub fn remote_to_edit(&self) -> Option<&str> {
        let RemotePick::Named(name) = &self.values.remote else { return None };
        self.remotes.iter().any(|r| r.name == *name && r.target.is_some()).then_some(name.as_str())
    }

    pub fn text(&self, field: Field) -> &str {
        self.values.text(field)
    }

    /// Sets a text field. Editing a field whose words couldn't be written
    /// as shell words replaces them, so it is valid again.
    pub fn set_text(&mut self, field: Field, text: &str) {
        if let Some(ix) = field.text_index() {
            if self.values.texts[ix] != text {
                self.unquotable.retain(|(unquotable, _)| *unquotable != field);
            }
            self.values.texts[ix] = text.to_string();
        }
    }

    /// The rows of the Environment or Secrets list `field`; none for any
    /// other field.
    pub fn var_rows(&self, field: Field) -> Option<&VarRows> {
        match field {
            Field::Env => Some(&self.values.env),
            Field::Secrets => Some(&self.values.secrets),
            Field::Name
            | Field::Type
            | Field::Command
            | Field::Args
            | Field::Cwd
            | Field::Theme
            | Field::FontSize
            | Field::Default
            | Field::Remote
            | Field::Options
            | Field::Terminals
            | Field::ShareProcess
            | Field::BrindleTools
            | Field::Billing
            | Field::AskCwd => None,
        }
    }

    pub fn var_rows_mut(&mut self, field: Field) -> Option<&mut VarRows> {
        match field {
            Field::Env => Some(&mut self.values.env),
            Field::Secrets => Some(&mut self.values.secrets),
            Field::Name
            | Field::Type
            | Field::Command
            | Field::Args
            | Field::Cwd
            | Field::Theme
            | Field::FontSize
            | Field::Default
            | Field::Remote
            | Field::Options
            | Field::Terminals
            | Field::ShareProcess
            | Field::BrindleTools
            | Field::Billing
            | Field::AskCwd => None,
        }
    }

    /// The checks of the list `field`'s rows, in order: a Secrets row also
    /// clashes with the Environment's variables, as the config checks it
    /// (a variable's case counts where this machine's variables' does).
    pub fn var_checks(&self, field: Field) -> Vec<RowCheck> {
        let env_vars = self.values.env.vars();
        let context = RowContext { env_vars: &env_vars, ignore_case: self.env_ignores_case() };
        self.var_rows(field).map(|rows| rows.validate(context)).unwrap_or_default()
    }

    pub fn theme(&self) -> Option<&str> {
        self.values.theme.as_deref()
    }

    pub fn is_default(&self) -> bool {
        self.values.default
    }

    /// The current default can't be unset; another profile is made the
    /// default instead.
    pub fn default_locked(&self) -> bool {
        self.initial.default
    }

    pub fn dirty(&self) -> bool {
        self.values != self.initial
    }

    /// The fields shown: the ones only an agent profile (or only a new
    /// profile) has are left out of the others.
    pub fn visible_fields(&self) -> Vec<Field> {
        let agent = self.values.kind == ProfileKind::Agent;
        let new = self.target == Target::New;
        FIELDS
            .into_iter()
            .filter(|f| *f != Field::Type || new)
            .filter(|f| !matches!(f, Field::Options | Field::Terminals | Field::ShareProcess | Field::BrindleTools | Field::Billing) || agent)
            .collect()
    }

    /// How many options choice field `field` has (0 for other fields).
    #[cfg(test)]
    pub fn choice_count(&self, field: Field) -> usize {
        match field {
            Field::Theme => self.theme_choices.len(),
            Field::Type => PROFILE_KINDS.len(),
            Field::Remote => self.remote_choices().len(),
            Field::AskCwd => ASK_CHOICES.len(),
            Field::Billing => BILLING_CHOICES.len(),
            Field::Name
            | Field::Command
            | Field::Args
            | Field::Cwd
            | Field::Env
            | Field::Secrets
            | Field::FontSize
            | Field::Default
            | Field::Options
            | Field::Terminals
            | Field::ShareProcess
            | Field::BrindleTools => 0,
        }
    }

    /// The option choice field `field` shows, as an index into its options
    /// (`theme_choices`, [`ProfileEditor::remote_choices`]).
    pub fn choice_index(&self, field: Field) -> Option<usize> {
        match field {
            Field::Theme => self.theme_choices.iter().position(|t| *t == self.values.theme),
            Field::Type => PROFILE_KINDS.iter().position(|k| *k == self.values.kind),
            Field::Remote => self.remote_choices().iter().position(|pick| *pick == self.values.remote),
            Field::AskCwd => ASK_CHOICES.iter().position(|ask| *ask == self.values.ask),
            Field::Billing => BILLING_CHOICES.iter().position(|billing| *billing == self.values.billing),
            Field::Name
            | Field::Command
            | Field::Args
            | Field::Cwd
            | Field::Env
            | Field::Secrets
            | Field::FontSize
            | Field::Default
            | Field::Options
            | Field::Terminals
            | Field::ShareProcess
            | Field::BrindleTools => None,
        }
    }

    /// Chooses option `ix` of choice field `field`, as its select does. An
    /// index out of range changes nothing.
    pub fn choose(&mut self, field: Field, ix: usize) {
        match field {
            Field::Theme => {
                if let Some(theme) = self.theme_choices.get(ix) {
                    self.values.theme = theme.clone();
                }
            }
            Field::Type => {
                if let Some(&kind) = PROFILE_KINDS.get(ix) {
                    self.choose_kind(kind);
                }
            }
            Field::Remote => {
                if let Some(pick) = self.remote_choices().get(ix) {
                    self.values.remote = pick.clone();
                }
            }
            Field::AskCwd => {
                if let Some(&ask) = ASK_CHOICES.get(ix) {
                    self.values.ask = ask;
                }
            }
            Field::Billing => {
                if let Some(&billing) = BILLING_CHOICES.get(ix) {
                    self.values.billing = billing;
                }
            }
            Field::Name
            | Field::Command
            | Field::Args
            | Field::Cwd
            | Field::Env
            | Field::Secrets
            | Field::FontSize
            | Field::Default
            | Field::Options
            | Field::Terminals
            | Field::ShareProcess
            | Field::BrindleTools => {}
        }
    }

    /// Chooses the type of a new profile; a saved profile's is fixed. The
    /// other type's values are kept while the editor is open.
    pub fn choose_kind(&mut self, kind: ProfileKind) {
        if self.target == Target::New {
            self.values.kind = kind;
        }
    }

    /// The Run commands switch (`terminals`).
    pub fn terminals(&self) -> bool {
        self.values.terminals
    }

    pub fn toggle_terminals(&mut self) {
        self.values.terminals = !self.values.terminals;
    }

    /// The Share agent process switch (`share_process`).
    pub fn share_process(&self) -> bool {
        self.values.share_process
    }

    pub fn toggle_share_process(&mut self) {
        self.values.share_process = !self.values.share_process;
    }

    /// The Brindle tools switch (`brindle_tools`).
    pub fn brindle_tools(&self) -> bool {
        self.values.brindle_tools
    }

    pub fn toggle_brindle_tools(&mut self) {
        self.values.brindle_tools = !self.values.brindle_tools;
    }

    /// The option rows as `(id, key, value)`, in the order shown.
    pub fn option_rows(&self) -> impl Iterator<Item = (OptionRowId, &str, &str)> {
        self.values.options.iter().map(|row| (row.id, row.key.as_str(), row.value.as_str()))
    }

    /// Whether another option row can be added.
    pub fn can_add_option(&self) -> bool {
        self.values.options.len() < MAX_STARTING_OPTIONS
    }

    /// Adds a blank row last and returns its id; none at the most rows the
    /// protocol allows.
    pub fn add_option(&mut self) -> Option<OptionRowId> {
        if !self.can_add_option() {
            return None;
        }
        let id = OptionRowId(self.next_option);
        self.next_option = self.next_option.saturating_add(1);
        self.values.options.push(OptionRow { id, key: String::new(), value: String::new(), read: None });
        Some(id)
    }

    pub fn remove_option(&mut self, id: OptionRowId) {
        self.values.options.retain(|row| row.id != id);
    }

    pub fn set_option_key(&mut self, id: OptionRowId, text: &str) {
        if let Some(row) = self.values.options.iter_mut().find(|row| row.id == id) {
            row.key = text.to_string();
        }
    }

    pub fn set_option_value(&mut self, id: OptionRowId, text: &str) {
        if let Some(row) = self.values.options.iter_mut().find(|row| row.id == id) {
            row.value = text.to_string();
        }
    }

    /// The row's place, counted from 1, as the dump numbers it.
    pub(super) fn option_place(&self, id: OptionRowId) -> Option<usize> {
        self.values.options.iter().position(|row| row.id == id).map(|ix| ix + 1)
    }

    /// What `invalid` is called in the dump: a field's label, or
    /// `option N key|value` by the row's place.
    pub fn invalid_label(&self, invalid: &Invalid) -> Cow<'static, str> {
        match invalid.at {
            At::Field(field) => Cow::Borrowed(field.label()),
            At::Option(id, part) => {
                let part = match part {
                    OptionPart::Key => "key",
                    OptionPart::Value => "value",
                };
                Cow::Owned(format!("option {} {part}", self.option_place(id).unwrap_or(0)))
            }
            At::Var(field, id, part) => {
                let place = self.var_rows(field).and_then(|rows| rows.place(id)).unwrap_or(0);
                Cow::Owned(format!("{} {place} {}", field.label(), var_part_label(part)))
            }
        }
    }

    pub fn toggle_default(&mut self) {
        if !self.default_locked() {
            self.values.default = !self.values.default;
        }
    }

    /// The profile the fields describe, or each invalid field's problem.
    /// `others` are the other profiles' names. Only the chosen type's
    /// fields are read: a hidden type's values are kept, not saved.
    pub fn result(&self, others: &[&str]) -> Result<Profile, Vec<Invalid>> {
        let mut errors = Vec::new();
        let agent = self.values.kind == ProfileKind::Agent;
        let text = |f: Field| self.values.text(f).trim();
        let optional = |f: Field| Some(text(f).to_string()).filter(|t| !t.is_empty());
        let words = |f: Field, errors: &mut Vec<Invalid>| {
            if let Some((_, reason)) = self.unquotable.iter().find(|(unquotable, _)| *unquotable == f) {
                errors.push(Invalid::field(f, reason.to_string()));
                return Vec::new();
            }
            match split_words(self.values.text(f)) {
                Ok(words) => words,
                Err(e) => {
                    errors.push(Invalid::field(f, e));
                    Vec::new()
                }
            }
        };

        let name = text(Field::Name);
        if name.is_empty() {
            errors.push(Invalid::field(Field::Name, "the name can't be empty"));
        } else if others.iter().any(|o| o.eq_ignore_ascii_case(name)) {
            errors.push(Invalid::field(Field::Name, format!("a profile named {name:?} already exists")));
        }
        if agent && text(Field::Command).is_empty() {
            errors.push(Invalid::field(Field::Command, "an agent profile needs a command"));
        }
        let args = words(Field::Args, &mut errors);
        // Each row of a list is checked alone and marked where it is.
        for field in LIST_FIELDS {
            let rows = self.var_rows(field).map(VarRows::rows).unwrap_or_default();
            for (row, check) in rows.iter().zip(self.var_checks(field)) {
                for (part, why) in [(VarPart::Var, check.var), (VarPart::Value, check.value)] {
                    if let Some(why) = why {
                        errors.push(Invalid { at: At::Var(field, row.id, part), why });
                    }
                }
            }
        }
        let env_vars = self.values.env.vars();
        let context = RowContext { env_vars: &env_vars, ignore_case: self.env_ignores_case() };
        let env = self.values.env.to_env(RowContext { env_vars: &[], ..context }).unwrap_or_default();
        let secrets: crate::config::SecretsTable = self.values.secrets.to_secrets(context).map(Into::into).unwrap_or_default();
        let font_size = match optional(Field::FontSize) {
            None => None,
            Some(t) => match t.parse::<f32>() {
                Ok(size) if (4.0..=96.0).contains(&size) => Some(size),
                _ => {
                    errors.push(Invalid::field(Field::FontSize, "use a number from 4 to 96"));
                    None
                }
            },
        };
        let remote = match &self.values.remote {
            RemotePick::Local => None,
            RemotePick::Named(name) => Some(RemoteRef::Named(name.clone())),
            RemotePick::Inline => {
                errors.push(Invalid::field(
                    Field::Remote,
                    "the inline remote table is no longer read: define it under Remotes, then choose it here",
                ));
                None
            }
        };
        let options = if agent { self.options_result(&mut errors) } else { std::collections::BTreeMap::new() };
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut profile = Profile::with_kind(self.values.kind, name);
        profile.remote = remote;
        profile.command = optional(Field::Command);
        profile.args = args;
        profile.cwd = optional(Field::Cwd);
        profile.env = env;
        profile.secrets = secrets;
        profile.theme = self.values.theme.clone();
        profile.font_size = font_size;
        profile.options = options;
        profile.ask_cwd = self.values.ask;
        if agent {
            profile.set_terminals((!self.values.terminals).then_some(false));
            profile.set_share_process((!self.values.share_process).then_some(false));
            profile.set_brindle_tools((!self.values.brindle_tools).then_some(false));
            profile.set_billing(self.values.billing);
        }
        Ok(profile)
    }

    /// The rows' settings, with each row's problem in `errors`: a row blank
    /// in both parts is left out.
    fn options_result(&self, errors: &mut Vec<Invalid>) -> std::collections::BTreeMap<String, OptionSetting> {
        let mut options = std::collections::BTreeMap::new();
        let rows = || self.values.options.iter().filter(|row| !row.blank());
        if rows().count() > MAX_STARTING_OPTIONS {
            errors.push(Invalid::field(Field::Options, format!("at most {MAX_STARTING_OPTIONS} options are allowed")));
        }
        for row in rows() {
            let part = |part| At::Option(row.id, part);
            let key_blank = row.key.trim().is_empty();
            if key_blank {
                errors.push(Invalid { at: part(OptionPart::Key), why: "give the option's key".into() });
            } else if options.contains_key(&row.key) {
                errors.push(Invalid { at: part(OptionPart::Key), why: format!("{:?} is set above", row.key) });
            } else if let Some(problem) = option_text_problem(&row.key) {
                errors.push(Invalid { at: part(OptionPart::Key), why: format!("the key {}", text_problem(problem)) });
            }
            let setting = row.setting();
            match &setting {
                OptionSetting::Text(value) if value.trim().is_empty() => errors.push(Invalid {
                    at: part(OptionPart::Value),
                    why: "give a value: a choice, or true or false".into(),
                }),
                OptionSetting::Text(value) => {
                    if let Some(problem) = option_text_problem(value) {
                        errors.push(Invalid { at: part(OptionPart::Value), why: format!("the value {}", text_problem(problem)) });
                    }
                }
                OptionSetting::Flag(_) => {}
            }
            if !key_blank {
                options.entry(row.key.clone()).or_insert(setting);
            }
        }
        options
    }

    /// What the profile's open tabs should show now: the chosen theme, and
    /// the font size when it is valid (else the one it started with).
    fn preview(&self, base: &Profile) -> Profile {
        let mut profile = base.clone();
        profile.theme = self.values.theme.clone();
        let size = self.values.text(Field::FontSize).trim();
        if size.is_empty() {
            profile.font_size = None;
        } else if let Ok(size) = size.parse::<f32>()
            && (4.0..=96.0).contains(&size)
        {
            profile.font_size = Some(size);
        }
        profile
    }
}

#[derive(Clone, Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "one value, the Profiles section's mode, held by the open dialog; boxing the editor adds an indirection to every field read"
)]
pub enum Mode {
    List,
    Editor(ProfileEditor),
    /// Asking whether to delete the selected profile.
    ConfirmDelete,
}

/// The Profiles section's state: the list, its selection by
/// [`ProfileKey`], and the editor or delete question when one shows.
pub struct ProfilesState {
    entries: Vec<ProfileEntry>,
    /// `default_profile` from the file.
    default_name: Option<String>,
    /// The selected profile; always one of the list's once it is read.
    selected: Option<ProfileKey>,
    mode: Mode,
    /// Why the list can't be edited (the file isn't valid TOML).
    pub read_only: Option<String>,
    /// Renames saved since the last [`Self::take_renames`].
    renames: Vec<(String, String)>,
    /// The profiles to list (read-only) when the file can't be read: the
    /// config in effect's.
    fallback: Vec<Profile>,
    /// The remotes the file defines, which a profile can name; `None` when
    /// the file can't be read, so the list marks none of them undefined.
    remotes: Option<Vec<RemoteOption>>,
}

impl ProfilesState {
    /// The list read from `text` (the file at `path`), with the default
    /// profile selected.
    pub fn new(path: &Path, text: &FileText, fallback: Vec<Profile>, fallback_default: Option<String>) -> Self {
        let mut state = Self {
            entries: Vec::new(),
            default_name: None,
            selected: None,
            mode: Mode::List,
            read_only: None,
            renames: Vec::new(),
            fallback,
            remotes: None,
        };
        state.reload(path, text, fallback_default);
        state.select_index(state.default_index());
        state
    }

    /// Rereads the profiles from the file's text, or lists the fallback
    /// read-only (with `fallback_default` the default) when it can't be
    /// read: the message names the file and the cause. A file that doesn't
    /// exist reads as an empty one. The selection is kept by its key, or
    /// else by its place.
    pub fn reload(&mut self, path: &Path, text: &FileText, fallback_default: Option<String>) {
        let previous = self.selected_index().unwrap_or(0);
        let read = config_edit::document_in(path, text).and_then(|doc| {
            let read = config_edit::profiles(&doc).map_err(|shape| shape.describe(path))?;
            Ok((doc, read))
        });
        // The remotes the choice lists: read apart, so a bad remote or an
        // error in another part of the file doesn't hide the rest.
        self.remotes = config_edit::document_in(path, text)
            .ok()
            .and_then(|doc| config_edit::named_remotes(&doc).ok())
            .map(|remotes| {
                remotes
                    .into_iter()
                    .map(|(name, remote)| RemoteOption { name, target: remote.ok().map(|remote| remote.target.text()) })
                    .collect()
            });
        let read = match read {
            Ok((doc, read)) => {
                self.read_only = None;
                self.default_name = doc.get("default_profile").and_then(|i| i.as_str()).map(str::to_string);
                read
            }
            Err(e) => {
                self.read_only = Some(e);
                self.default_name = fallback_default;
                let named = |p: &Profile| Some(p.name.clone()).filter(|name| !name.trim().is_empty());
                self.fallback.iter().map(|p| (named(p), Ok(p.clone()))).collect()
            }
        };
        self.entries = read
            .into_iter()
            .enumerate()
            .map(|(index, (raw, profile))| {
                // Unnamed profiles are listed as `Profile N`, as `Config` names them.
                let name = raw.clone().unwrap_or_else(|| format!("Profile {}", index + 1));
                let profile = profile.map(|mut p| {
                    p.name = name.clone();
                    p
                });
                ProfileEntry { name, raw, profile }
            })
            .collect();
        if self.entries.is_empty() {
            self.entries.push(ProfileEntry {
                name: IMPLICIT_PROFILE.into(),
                raw: Some(IMPLICIT_PROFILE.into()),
                profile: Ok(Profile::default_shell()),
            });
        }
        self.reselect(previous);
    }

    fn names(&self) -> impl Iterator<Item = &str> + Clone {
        self.entries.iter().map(|e| e.name.as_str())
    }

    /// Keeps the selection when its key is still listed, or else selects
    /// the profile at `fallback` (the last when the list is shorter).
    fn reselect(&mut self, fallback: usize) {
        if self.selected_index().is_none() {
            self.select_index(fallback.min(self.entries.len() - 1));
        }
    }

    fn select_index(&mut self, ix: usize) {
        if let Some(key) = ProfileKey::of(self.names(), ix) {
            self.selected = Some(key);
        }
    }

    /// Where the selected profile is in the list.
    pub fn selected_index(&self) -> Option<usize> {
        self.selected.as_ref()?.find(self.names())
    }

    /// The listed profiles' names: the current profiles, which the Usage
    /// section's rows are checked against.
    pub fn profile_names(&self) -> Vec<String> {
        self.names().map(str::to_string).collect()
    }

    /// The listed profiles.
    #[cfg(test)]
    pub fn entries(&self) -> &[ProfileEntry] {
        &self.entries
    }

    pub fn list_mode(&self) -> ListMode {
        match self.mode {
            Mode::List => ListMode::List,
            Mode::Editor(_) => ListMode::Editor,
            Mode::ConfirmDelete => ListMode::ConfirmDelete,
        }
    }

    /// The profile new tabs use: the one `default_profile` names, else the
    /// first (as `Config::default_profile_index`).
    pub fn default_index(&self) -> usize {
        self.default_name
            .as_ref()
            .and_then(|d| self.entries.iter().position(|e| e.name.eq_ignore_ascii_case(d)))
            .unwrap_or(0)
    }

    pub fn selected_entry(&self) -> Option<&ProfileEntry> {
        self.entries.get(self.selected_index()?)
    }

    /// The list's rows, in order.
    pub fn rows(&self) -> Vec<ProfileRow> {
        let (selected, default) = (self.selected_index(), self.default_index());
        self.entries
            .iter()
            .enumerate()
            .map(|(ix, entry)| ProfileRow {
                name: entry.name.clone(),
                detail: match &entry.profile {
                    Ok(p) => p.description_with(&|name| match &self.remotes {
                        Some(remotes) => remote_shown(name, remotes),
                        None => name.to_string(),
                    }),
                    Err(e) => e.clone(),
                },
                readable: entry.profile.is_ok(),
                agent: entry.is_agent(),
                hint: (ix < 9).then(|| (ix + 1).to_string()),
                selected: selected == Some(ix),
                default: ix == default,
            })
            .collect()
    }

    pub fn take_renames(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.renames)
    }

    fn names_except(&self, except: Option<&str>) -> Vec<&str> {
        self.names().filter(|n| Some(*n) != except).collect()
    }

    /// Where the profile `key` names is in the file, checked by the write:
    /// built only for that write, never kept.
    fn profile_ref(&self, key: &ProfileKey) -> Result<ProfileRef, String> {
        let index = key.find(self.names()).ok_or(config_edit::PROFILES_CHANGED)?;
        Ok(ProfileRef { index, name: self.entries[index].raw.clone() })
    }

    /// The name and settings to preview on the edited profile's open tabs.
    pub fn preview(&self) -> Option<(String, Profile)> {
        let Mode::Editor(editor) = &self.mode else { return None };
        let Target::Saved { key, .. } = &editor.target else { return None };
        let base = self.entries.get(key.find(self.names())?)?.profile.as_ref().ok()?;
        Some((key.name.clone(), editor.preview(base)))
    }

    pub fn move_selection(&mut self, forward: bool) {
        match self.mode {
            Mode::List => {
                let n = self.entries.len();
                let ix = self.selected_index().unwrap_or(0);
                self.select_index(if forward { (ix + 1) % n } else { (ix + n - 1) % n });
            }
            // The editor's fields are focus stops: the view moves focus.
            Mode::Editor(_) | Mode::ConfirmDelete => {}
        }
    }

    pub fn select(&mut self, ix: usize) {
        if matches!(self.mode, Mode::List) && ix < self.entries.len() {
            self.select_index(ix);
        }
    }

    /// Home and end: the first profile, or the `last`.
    pub fn edge(&self, last: bool) -> Option<usize> {
        if last { self.entries.len().checked_sub(1) } else { Some(0) }
    }

    fn editable(&self) -> Result<(), String> {
        match &self.read_only {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }

    fn open_editor(&mut self, profile: &Profile, target: Target, default: bool, themes: &[String]) {
        let remotes = self.remotes.clone().unwrap_or_default();
        self.mode = Mode::Editor(ProfileEditor::new(profile, target, default, self.selected.clone(), themes, &remotes));
    }

    /// The selected profile, of either type.
    fn selected_openable_entry(&self) -> Result<ProfileEntry, String> {
        self.selected_entry().cloned().ok_or_else(|| "no profile selected".to_string())
    }

    /// Edit: the selected profile.
    pub fn start_edit(&mut self, themes: &[String]) -> Result<(), String> {
        self.editable()?;
        let entry = self.selected_openable_entry()?;
        let key = self.selected.clone().ok_or("no profile selected")?;
        let profile = entry.profile.map_err(|e| format!("{:?} can't be read: {e}", entry.name))?;
        let default = self.selected_index() == Some(self.default_index());
        let target = Target::Saved { key, opened: Box::new(profile.clone()) };
        self.open_editor(&profile, target, default, themes);
        Ok(())
    }

    /// New: default settings under an unused `Profile N`.
    pub fn start_new(&mut self, themes: &[String]) -> Result<(), String> {
        self.editable()?;
        let taken = self.names_except(None);
        let name = (self.entries.len() + 1..)
            .map(|n| format!("Profile {n}"))
            .find(|n| !taken.iter().any(|t| t.eq_ignore_ascii_case(n)))
            .unwrap();
        self.open_editor(&Profile { name, ..Default::default() }, Target::New, false, themes);
        Ok(())
    }

    /// Duplicate: the selected profile's settings as `<name> copy`.
    pub fn start_duplicate(&mut self, themes: &[String]) -> Result<(), String> {
        self.editable()?;
        let entry = self.selected_openable_entry()?;
        let mut profile = entry.profile.map_err(|e| format!("{:?} can't be read: {e}", entry.name))?;
        let taken = self.names_except(None);
        let free = |n: &String| !taken.iter().any(|t| t.eq_ignore_ascii_case(n));
        let first = format!("{} copy", entry.name);
        profile.name = if free(&first) {
            first
        } else {
            (2..).map(|n| format!("{} copy {n}", entry.name)).find(free).unwrap()
        };
        self.open_editor(&profile, Target::New, false, themes);
        Ok(())
    }

    pub fn editor(&self) -> Option<&ProfileEditor> {
        match &self.mode {
            Mode::Editor(editor) => Some(editor),
            Mode::List | Mode::ConfirmDelete => None,
        }
    }

    pub fn editor_mut(&mut self) -> Option<&mut ProfileEditor> {
        match &mut self.mode {
            Mode::Editor(editor) => Some(editor),
            Mode::List | Mode::ConfirmDelete => None,
        }
    }

    /// The editor's validation, with the other profiles' names.
    pub fn editor_result(&self) -> Option<Result<Profile, Vec<Invalid>>> {
        let editor = self.editor()?;
        Some(editor.result(&self.names_except(editor.target.name())))
    }

    /// Save: the profile's edit, made the default or following a rename of
    /// the default. The editor stays open until it is written
    /// ([`Self::written`]).
    pub fn save(&self) -> Result<Step, String> {
        let Some(Ok(profile)) = self.editor_result() else {
            return Err("Fix the fields marked invalid first".into());
        };
        let editor = self.editor().expect("editing");
        let (at, opened) = match &editor.target {
            Target::New => (None, None),
            Target::Saved { key, opened } => (Some(self.profile_ref(key)?), Some(opened.as_ref().clone())),
        };
        let renamed = editor.target.name().filter(|old| *old != profile.name);
        let default = match (editor.is_default() && !editor.default_locked(), renamed) {
            (true, _) => DefaultChange::Set(profile.name.clone()),
            (false, Some(old)) => DefaultChange::Rename { old: old.to_string(), new: profile.name.clone() },
            (false, None) => DefaultChange::Keep,
        };
        Ok(Step::Write(ConfigEdit::SaveProfile { at, opened, profile, default }))
    }

    /// Discard: back to the list as it was.
    pub fn discard(&mut self) {
        if let Mode::Editor(editor) = &self.mode {
            let fallback = self.selected_index().unwrap_or(0);
            self.selected = editor.return_to.clone();
            self.reselect(fallback);
        }
        self.mode = Mode::List;
    }

    /// Escape: nothing in the list, discards in the editor, keeps the
    /// profile when asked about deleting it.
    pub fn cancel(&mut self) -> Step {
        match self.mode {
            Mode::List => Step::Nothing,
            Mode::Editor(_) => {
                self.discard();
                Step::Nothing
            }
            Mode::ConfirmDelete => {
                self.mode = Mode::List;
                Step::Nothing
            }
        }
    }

    /// Delete: asks for confirmation, or explains why the profile can't go.
    pub fn request_delete(&mut self) -> Result<(), String> {
        self.editable()?;
        if self.entries.len() <= 1 {
            return Err("The last profile can't be deleted".into());
        }
        self.mode = Mode::ConfirmDelete;
        Ok(())
    }

    /// The confirmation question.
    pub fn delete_question(&self) -> String {
        let name = self.selected_entry().map(|e| e.name.as_str()).unwrap_or("");
        if self.selected_index() == Some(self.default_index()) && self.default_name.is_some() {
            format!("Delete {name:?}? It is the default profile; new tabs will use the first profile instead.")
        } else {
            format!("Delete {name:?}?")
        }
    }

    /// Delete, confirmed: back to the list, deleting the selected profile.
    pub fn delete_selected(&mut self) -> Result<Step, String> {
        self.mode = Mode::List;
        let entry = self.selected_entry().ok_or("no profile selected")?;
        let key = self.selected.as_ref().ok_or("no profile selected")?;
        Ok(Step::Write(ConfigEdit::DeleteProfile { at: self.profile_ref(key)?, name: entry.name.clone() }))
    }

    /// alt-up / alt-down: moves the selected profile one place, unless it
    /// is at that end.
    pub fn move_selected(&self, up: bool) -> Result<Step, String> {
        self.editable()?;
        if !matches!(self.mode, Mode::List) {
            return Ok(Step::Nothing);
        }
        let key = self.selected.as_ref().ok_or("no profile selected")?;
        let at = self.profile_ref(key)?;
        let edge = if up { at.index == 0 } else { at.index + 1 >= self.entries.len() };
        if edge {
            return Ok(Step::Nothing);
        }
        Ok(Step::Write(ConfigEdit::MoveProfile { at, up }))
    }

    /// The edit this section asked for was written (`applied` is what it
    /// gave), and the file now reads `text`: back to the list, with the
    /// saved profile selected, the one in a deleted profile's place, or the
    /// moved one.
    pub fn written(&mut self, edit: &ConfigEdit, applied: config_edit::Applied, path: &Path, text: &FileText) {
        match edit {
            ConfigEdit::SaveProfile { profile, .. } => {
                let old = self.editor().and_then(|e| e.target.name()).map(str::to_string);
                if let Some(old) = old.filter(|old| *old != profile.name) {
                    self.renames.push((old, profile.name.clone()));
                }
                self.mode = Mode::List;
                self.reload(path, text, None);
                self.select_index(self.entries.iter().position(|e| e.name == profile.name).unwrap_or(0));
            }
            ConfigEdit::DeleteProfile { .. } => self.reload(path, text, None),
            ConfigEdit::MoveProfile { at, .. } => {
                let moved_to = match applied {
                    config_edit::Applied::MovedTo(ix) => ix,
                    config_edit::Applied::Done => at.index,
                };
                self.reload(path, text, None);
                self.select_index(moved_to.min(self.entries.len() - 1));
            }
            ConfigEdit::SetGlobalTheme { .. }
            | ConfigEdit::SaveTheme { .. }
            | ConfigEdit::DeleteTheme { .. }
            | ConfigEdit::SaveRemote { .. }
            | ConfigEdit::DeleteRemote { .. }
            | ConfigEdit::SetFonts(_)
            | ConfigEdit::SetClipboard(_)
            | ConfigEdit::SetGlobalSecret { .. }
            | ConfigEdit::AddRule { .. } => {}
        }
    }

    /// Whether button `b` can be pressed (and focused) in this section.
    pub fn enabled(&self, b: super::Btn) -> bool {
        use super::Btn;
        let editable = self.read_only.is_none();
        let readable = self.selected_entry().is_some_and(|e| e.profile.is_ok());
        let (ix, len) = (self.selected_index().unwrap_or(0), self.entries.len());
        match b {
            Btn::New => editable,
            Btn::Duplicate | Btn::Edit => editable && readable,
            Btn::Delete => editable && len > 1,
            Btn::Up => editable && ix > 0,
            Btn::Down => editable && ix + 1 < len,
            Btn::Save => matches!(self.editor_result(), Some(Ok(_))),
            Btn::Cancel
            | Btn::Apply
            | Btn::Keep
            | Btn::ConfirmDelete
            | Btn::Clear
            | Btn::Discard
            | Btn::Rename => true,
        }
    }

    /// Debug description for `--dump-screen-after`. `field` names the
    /// focused control, reported as the editor's `field=`.
    pub fn describe(&self, error: &Option<String>, field: &str) -> String {
        let section = "Profiles";
        match &self.mode {
            Mode::List => format!(
                "--- settings section={section} mode=list selected={:?} default={:?} profiles={:?} agent={:?} error={:?}\n",
                self.selected_entry().map(|e| e.name.as_str()).unwrap_or(""),
                self.entries.get(self.default_index()).map(|e| e.name.as_str()).unwrap_or(""),
                self.names().collect::<Vec<_>>(),
                self.entries.iter().filter(|e| e.is_agent()).map(|e| e.name.as_str()).collect::<Vec<_>>(),
                error
            ),
            Mode::Editor(editor) => {
                let invalid = match self.editor_result() {
                    Some(Err(errors)) => errors.iter().map(|invalid| editor.invalid_label(invalid)).collect::<Vec<_>>(),
                    Some(Ok(_)) | None => Vec::new(),
                };
                let agent = editor.kind() == ProfileKind::Agent;
                let terminals = match (agent, editor.terminals()) {
                    (false, _) => "-",
                    (true, true) => "on",
                    (true, false) => "off",
                };
                let share = match (agent, editor.share_process()) {
                    (false, _) => "-",
                    (true, true) => "on",
                    (true, false) => "off",
                };
                let tools = match (agent, editor.brindle_tools()) {
                    (false, _) => "-",
                    (true, true) => "on",
                    (true, false) => "off",
                };
                let options = if agent {
                    let rows: Vec<String> = editor.option_rows().map(|(_, key, value)| format!("{key}={value}")).collect();
                    format!("[{}]", rows.join(", "))
                } else {
                    "-".to_string()
                };
                let env_vars = editor.values.env.vars();
                let context = RowContext { env_vars: &env_vars, ignore_case: editor.env_ignores_case() };
                format!(
                    "--- settings section={section} mode=editor name={:?} field={:?} theme={:?} default={} remote={} kind={} terminals={} options={} share={} invalid={:?} can_save={} error={:?} env=[{}] secrets=[{}] ask={} billing={} tools={}\n",
                    editor.text(Field::Name),
                    field,
                    editor.theme().unwrap_or("follow global"),
                    editor.is_default(),
                    match editor.remote() {
                        RemotePick::Local => "none",
                        RemotePick::Named(name) => name.as_str(),
                        RemotePick::Inline => "inline-table",
                    },
                    kind_label(editor.kind()),
                    terminals,
                    options,
                    share,
                    invalid,
                    invalid.is_empty(),
                    error,
                    editor.values.env.describe(RowContext { env_vars: &[], ..context }),
                    editor.values.secrets.describe(context),
                    ask_label(editor.ask()),
                    if agent { billing_key(editor.billing()) } else { "-" },
                    tools,
                )
            }
            Mode::ConfirmDelete => format!(
                "--- settings section={section} mode=confirm-delete profile={:?}\n",
                self.selected_entry().map(|e| e.name.as_str()).unwrap_or("")
            ),
        }
    }
}

// ---- view -------------------------------------------------------------------

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};

use super::var_list::ListId;
use super::{Btn, ListOp, Section, SettingsDialog, field_name};
use brindle_ui::HitTargetExt as _;
use crate::pointer_hook::HitName;
use crate::actions::{
    SettingsDuplicate, SettingsMoveDown, SettingsMoveUp, SettingsSectionFirst, SettingsSectionLast, SettingsSectionNext,
    SettingsSectionPrev,
};
use brindle_ui::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Checkbox, FIELD_HEIGHT, Field as UiField, FieldDescription,
    FieldOrientation, Icon, Input, Select, SelectEvent, SelectOption, Switch, TextInput, TextInputEvent,
    TooltipFor as _, option_keyed,
};

/// The fields shown as a select rather than text.
const SELECT_FIELDS: [Field; 5] = [Field::Theme, Field::Type, Field::Remote, Field::AskCwd, Field::Billing];

/// One option row's controls: its inputs and remove button, kept by the
/// row's id, with the subscriptions that carry their text to the model.
pub(super) struct OptionInputs {
    pub(super) id: OptionRowId,
    pub(super) key: Entity<TextInput>,
    pub(super) value: Entity<TextInput>,
    pub(super) remove: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl SettingsDialog {
    /// Creates the profile editor's inputs and selects when it opens and
    /// drops them when it closes. Focus follows in `place_focus`.
    pub(super) fn sync_profile_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editing = self.model.section() == Section::Profiles && self.model.profiles.editor().is_some();
        if !editing {
            // A dropped select would leave an open menu's layer behind.
            for (_, select) in std::mem::take(&mut self.profile_selects) {
                select.update(cx, |s, cx| s.close(window, cx));
            }
            self.profile_inputs.clear();
            self.profile_options.clear();
            self._profile_subscriptions.clear();
            return;
        }
        self.sync_option_rows(window, cx);
        if !self.profile_inputs.is_empty() {
            // The placeholders follow the type chosen for a new profile.
            if let Some(editor) = self.model.profiles.editor() {
                for (field, input) in &self.profile_inputs {
                    let placeholder = editor.placeholder(*field);
                    if input.read(cx).placeholder() != placeholder {
                        input.update(cx, |input, cx| input.set_placeholder(placeholder, cx));
                    }
                }
            }
            return;
        }
        let editor = self.model.profiles.editor().expect("editing").clone();
        let known = self.model.themes.theme_names();
        for field in TEXT_FIELDS {
            let text = editor.text(field).to_string();
            let input = cx.new(|cx| {
                TextInput::new(&text, cx).with_placeholder(editor.placeholder(field)).with_name(field.label())
            });
            let changed = cx.subscribe_in(&input, window, move |this, input, _: &TextInputEvent, _, cx| {
                let text = input.read(cx).text().to_string();
                if let Some(editor) = this.model.profiles.editor_mut() {
                    editor.set_text(field, &text);
                }
                this.model.error = None;
                this.preview(cx);
                cx.notify();
            });
            self._profile_subscriptions.push(changed);
            self.profile_inputs.push((field, input));
        }
        for field in SELECT_FIELDS {
            // Each option is keyed by its index (labels can repeat), and the
            // chosen key is found again at it.
            let options: Vec<SelectOption> = editor
                .choice_labels(field, &known)
                .into_iter()
                .enumerate()
                .map(|(ix, label)| SelectOption::new(label).key(ix.to_string()))
                .collect();
            let selected = editor.choice_index(field);
            let select = cx.new(|cx| Select::new(options, selected, cx).with_name(field.label()));
            let changed = cx.subscribe_in(&select, window, move |this, select, event: &SelectEvent, window, cx| {
                let SelectEvent::Changed(key) = event;
                if let Some(ix) = option_keyed(select.read(cx).options(), key) {
                    this.apply_choice(field, ix, window, cx);
                }
            });
            self._profile_subscriptions.push(changed);
            self.profile_selects.push((field, select));
        }
    }

    /// Keeps one pair of inputs and a remove button per option row of the
    /// editor, dropping those of removed rows.
    fn sync_option_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.model.profiles.editor() else { return };
        let rows: Vec<(OptionRowId, String, String)> =
            editor.option_rows().map(|(id, key, value)| (id, key.to_string(), value.to_string())).collect();
        self.profile_options.retain(|inputs| rows.iter().any(|(id, ..)| *id == inputs.id));
        for (id, key, value) in rows {
            if self.profile_options.iter().any(|inputs| inputs.id == id) {
                continue;
            }
            let key_input = cx.new(|cx| TextInput::new(&key, cx).with_placeholder("option").with_name("Option name"));
            let value_input =
                cx.new(|cx| TextInput::new(&value, cx).with_placeholder("value").with_name("Option value"));
            let on_key = cx.subscribe_in(&key_input, window, move |this, input, _: &TextInputEvent, _, cx| {
                let text = input.read(cx).text().to_string();
                if let Some(editor) = this.model.profiles.editor_mut() {
                    editor.set_option_key(id, &text);
                }
                this.model.error = None;
                cx.notify();
            });
            let on_value = cx.subscribe_in(&value_input, window, move |this, input, _: &TextInputEvent, _, cx| {
                let text = input.read(cx).text().to_string();
                if let Some(editor) = this.model.profiles.editor_mut() {
                    editor.set_option_value(id, &text);
                }
                this.model.error = None;
                cx.notify();
            });
            self.profile_options.push(OptionInputs {
                id,
                key: key_input,
                value: value_input,
                remove: cx.focus_handle(),
                _subscriptions: [on_key, on_value],
            });
        }
    }

    /// Add option: a blank row last, its key input focused.
    fn add_option(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut added = None;
        self.edit_profile(window, cx, |editor| added = editor.add_option());
        let key = added.and_then(|id| self.profile_options.iter().find(|o| o.id == id)).map(|o| o.key.focus_handle(cx));
        if let Some(key) = key {
            window.focus(&key, cx);
        }
    }

    fn remove_option(&mut self, id: OptionRowId, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_profile(window, cx, |editor| editor.remove_option(id));
        // Focus would be left on a dropped control.
        window.focus(&self.add_option_handle, cx);
    }

    fn profile_input(&self, field: Field) -> Option<&Entity<TextInput>> {
        self.profile_inputs.iter().find(|(f, _)| *f == field).map(|(_, i)| i)
    }

    fn profile_select(&self, field: Field) -> Option<&Entity<Select>> {
        self.profile_selects.iter().find(|(f, _)| *f == field).map(|(_, s)| s)
    }

    /// The focus handle of a shown profile field, `None` for the default
    /// checkbox while it can't be changed (it takes no focus then).
    fn profile_field_handle(&self, editor: &ProfileEditor, field: Field, cx: &App) -> Option<FocusHandle> {
        match field {
            Field::Default => (!editor.default_locked()).then(|| self.default_handle.clone()),
            Field::Terminals => Some(self.terminals_handle.clone()),
            Field::ShareProcess => Some(self.share_process_handle.clone()),
            Field::BrindleTools => Some(self.brindle_tools_handle.clone()),
            Field::Theme | Field::Type | Field::Remote | Field::AskCwd | Field::Billing => {
                self.profile_select(field).map(|s| s.focus_handle(cx))
            }
            // The rows' controls are stops of their own ([`Self::profile_field_stops`]).
            Field::Options | Field::Env | Field::Secrets => None,
            Field::Name | Field::Command | Field::Args | Field::Cwd | Field::FontSize => {
                self.profile_input(field).map(|i| i.focus_handle(cx))
            }
        }
    }

    /// The Starting options field's stops: each row's key, value and remove
    /// button, then Add option while it can add.
    fn option_stops(&self, editor: &ProfileEditor, cx: &App) -> Vec<FocusHandle> {
        let mut stops = Vec::new();
        for (id, ..) in editor.option_rows() {
            if let Some(inputs) = self.profile_options.iter().find(|o| o.id == id) {
                stops.extend([inputs.key.focus_handle(cx), inputs.value.focus_handle(cx), inputs.remove.clone()]);
            }
        }
        if editor.can_add_option() {
            stops.push(self.add_option_handle.clone());
        }
        stops
    }

    /// The profile editor's field stops: its shown fields, in order.
    pub(super) fn profile_field_stops(&self, cx: &App) -> Vec<FocusHandle> {
        let Some(editor) = self.model.profiles.editor() else { return Vec::new() };
        let mut stops = Vec::new();
        for field in editor.visible_fields() {
            match field {
                Field::Options => stops.extend(self.option_stops(editor, cx)),
                Field::Env => stops.extend(self.var_list_stops(ListId::ProfileEnv, cx)),
                Field::Secrets => stops.extend(self.var_list_stops(ListId::ProfileSecrets, cx)),
                // The choice, then Edit remote while the remote is one the
                // file defines.
                Field::Remote => {
                    stops.extend(self.profile_field_handle(editor, field, cx));
                    if editor.remote_to_edit().is_some() {
                        stops.push(self.edit_remote_handle.clone());
                    }
                }
                Field::Name
                | Field::Type
                | Field::Command
                | Field::Args
                | Field::Cwd
                | Field::Theme
                | Field::FontSize
                | Field::Default
                | Field::Terminals
                | Field::ShareProcess
                | Field::BrindleTools
                | Field::Billing
                | Field::AskCwd => stops.extend(self.profile_field_handle(editor, field, cx)),
            }
        }
        stops
    }

    /// Scrolls the profile editor's focused field into view.
    pub(super) fn scroll_to_focused_profile_field(&self, window: &Window, cx: &App) {
        let Some(editor) = self.model.profiles.editor() else { return };
        // The name sits above the scrolling body.
        let rows = editor.visible_fields();
        let focused = rows.iter().position(|&f| {
            (f == Field::Options && self.option_stops(editor, cx).iter().any(|h| h.is_focused(window)))
                || (f == Field::Env && self.var_list_focused(ListId::ProfileEnv, window, cx))
                || (f == Field::Secrets && self.var_list_focused(ListId::ProfileSecrets, window, cx))
                || self.profile_field_handle(editor, f, cx).is_some_and(|h| h.is_focused(window))
                || (SELECT_FIELDS.contains(&f) && self.profile_select(f).is_some_and(|s| s.read(cx).is_open()))
        });
        if let Some(ix) = focused.filter(|ix| *ix > 0) {
            self.profile_editor_scroll.scroll_to_item(ix - 1);
        }
    }

    // ---- actions ----

    pub(super) fn section_next(&mut self, _: &SettingsSectionNext, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_section(|model, text| model.next_section(true, text), window, cx);
    }

    pub(super) fn section_prev(&mut self, _: &SettingsSectionPrev, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_section(|model, text| model.next_section(false, text), window, cx);
    }

    pub(super) fn section_first(&mut self, _: &SettingsSectionFirst, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_section(|model, text| model.edge_section(false, text), window, cx);
    }

    pub(super) fn section_last(&mut self, _: &SettingsSectionLast, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_section(|model, text| model.edge_section(true, text), window, cx);
    }

    pub(super) fn duplicate(&mut self, _: &SettingsDuplicate, window: &mut Window, cx: &mut Context<Self>) {
        self.list_op(ListOp::Duplicate, window, cx);
    }

    pub(super) fn move_up(&mut self, _: &SettingsMoveUp, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet_open() {
            cx.propagate();
            return;
        }
        let step = self.model.move_profile(true);
        self.step(step, window, cx);
    }

    pub(super) fn move_down(&mut self, _: &SettingsMoveDown, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet_open() {
            cx.propagate();
            return;
        }
        let step = self.model.move_profile(false);
        self.step(step, window, cx);
    }

    /// Runs `f` on the profile editor, then previews and redraws.
    pub(super) fn edit_profile(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut ProfileEditor),
    ) {
        if let Some(editor) = self.model.profiles.editor_mut() {
            f(editor);
            self.model.error = None;
        }
        self.changed(window, cx);
    }

    // ---- rendering ----

    pub(super) fn render_profiles(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match self.model.profiles.editor().cloned() {
            Some(editor) => self.render_profile_editor(&editor, cx),
            None => self.render_profile_list(window, cx),
        }
    }

    fn render_profile_list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.ui_theme();
        let fg = t.foreground;
        let muted = t.muted_foreground;
        let state = &self.model.profiles;

        let rows = state
            .rows()
            .into_iter()
            .enumerate()
            .map(|(ix, row)| {
                let name = row.name.clone();
                div()
                    .id(("profile", ix))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .when(row.selected, |d| d.bg(t.accent))
                    .when(!row.selected, |d| d.hover(|d| d.bg(t.accent.opacity(0.5))))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                        this.model.select(ix);
                        if e.click_count() >= 2 {
                            this.model.start_edit();
                        }
                        this.changed(window, cx);
                    }))
                    .child(
                        div()
                            .w(px(20.0))
                            .flex_none()
                            .text_xs()
                            .text_color(muted)
                            .child(row.hint.map(SharedString::from).unwrap_or_default()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_color(if row.readable { fg } else { muted }).child(SharedString::from(row.name)))
                            .child(div().text_xs().text_color(muted).child(SharedString::from(row.detail))),
                    )
                    // A muted outlined `agent` mark, as shadcn's outline Badge.
                    .when(row.agent, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .px_1p5()
                                .rounded_md()
                                .border_1()
                                .border_color(t.border)
                                .text_xs()
                                .text_color(muted)
                                .child("agent"),
                        )
                    })
                    .when(row.default, |d| d.child(div().flex_none().text_xs().text_color(t.primary).child("● default")))
                    .hit_target(HitName::SettingsRow(name.clone()).to_string())
            })
            .collect::<Vec<_>>();

        let confirming = state.list_mode() == ListMode::ConfirmDelete;
        let footer = if confirming {
            self.confirm_footer(state.delete_question(), cx)
        } else {
            let outline = ButtonVariant::Outline;
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(self.button(Btn::New, "New (n)", outline, cx, |this, window, cx| {
                    this.list_op(ListOp::New, window, cx)
                }))
                .child(self.button(Btn::Duplicate, "Duplicate (c)", outline, cx, |this, window, cx| {
                    this.list_op(ListOp::Duplicate, window, cx)
                }))
                .child(self.button(Btn::Edit, "Edit (e)", outline, cx, |this, window, cx| {
                    this.list_op(ListOp::Edit, window, cx)
                }))
                .child(self.button(Btn::Delete, "Delete (d)", ButtonVariant::Destructive, cx, |this, window, cx| {
                    this.list_op(ListOp::Delete, window, cx)
                }))
                .child(self.button(Btn::Up, "↑", outline, cx, |this, window, cx| {
                    let step = this.model.move_profile(true);
                    this.step(step, window, cx);
                }))
                .child(self.button(Btn::Down, "↓", outline, cx, |this, window, cx| {
                    let step = this.model.move_profile(false);
                    this.step(step, window, cx);
                }))
                .child(div().flex_1())
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(div().text_xs().text_color(muted).child(
                "ctrl-alt-N opens profile N; alt-up/alt-down reorder. Changes are saved as you make them.",
            ))
            .when_some(state.read_only.clone(), |d, e| {
                d.child(div().text_xs().text_color(t.destructive).child(SharedString::from(format!("Read-only: {e}"))))
            })
            .child(self.list_frame(
                div()
                    .id("profile-list")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.profile_list_scroll)
                    .children(rows),
                window,
                cx,
            ))
            .child(footer)
            .into_any_element()
    }

    fn render_profile_editor(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.ui_theme();
        let muted = t.muted_foreground;
        let red = t.destructive;
        let errors = match self.model.profiles.editor_result() {
            Some(Err(errors)) => errors,
            Some(Ok(_)) | None => Vec::new(),
        };
        let error_for =
            |field: Field| errors.iter().find(|e| e.at == At::Field(field)).map(|e| e.why.clone());
        let label = |text: &'static str| div().w(px(120.0)).flex_none().text_color(muted).child(text);

        let row = |this: &Self, field: Field, cx: &mut Context<Self>| -> AnyElement {
            let error = error_for(field);
            let control: AnyElement = match field {
                Field::Theme | Field::Type => {
                    this.choice_slot(field).flex_1().min_w_0().hit_target(field_name(field.label())).into_any_element()
                }
                Field::Remote => this.render_remote_choice(editor, cx),
                Field::AskCwd => this.render_ask_choice(editor),
                Field::Billing => this.render_billing_choice(),
                Field::Default => this.render_default_toggle(editor, cx),
                Field::Terminals => this.render_terminals_toggle(editor, cx),
                Field::ShareProcess => this.render_share_process_toggle(editor, cx),
                Field::BrindleTools => this.render_brindle_tools_toggle(editor, cx),
                Field::Options => this.render_options(editor, &errors, cx),
                Field::Env => this.render_var_list(ListId::ProfileEnv, cx),
                Field::Secrets => this.render_var_list(ListId::ProfileSecrets, cx),
                Field::Name | Field::Command | Field::Args | Field::Cwd | Field::FontSize => div()
                    .flex_1()
                    .min_w_0()
                    .children(this.profile_input(field).map(|input| Input::new(input).invalid(error.is_some())))
                    .hit_target(field_name(field.label()))
                    .into_any_element(),
            };
            // The control line is at least a text field tall with its control
            // centred; an error sits under it at its natural height.
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap_0p5()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_h(FIELD_HEIGHT)
                        .child(label(field.label()))
                        .child(control),
                )
                .when_some(error, |d, e| {
                    d.child(div().pl(px(128.0)).text_xs().text_color(red).child(SharedString::from(e)))
                })
                .into_any_element()
        };

        let visible = editor.visible_fields();
        let name_row = row(self, Field::Name, cx);
        let rows: Vec<AnyElement> = visible.iter().skip(1).map(|&f| row(self, f, cx)).collect();
        let title = editor.title();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(div().text_color(t.foreground).child(SharedString::from(title)))
            .child(name_row)
            .child(
                div()
                    .id("profile-fields")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.profile_editor_scroll)
                    .children(rows),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().text_xs().text_color(muted).child(editor.note()))
                    .child(self.editor_buttons(cx)),
            )
            .into_any_element()
    }

    /// The Starting options field: a row of key, value and remove button
    /// per option, each row's error under it, and Add option.
    fn render_options(&self, editor: &ProfileEditor, errors: &[Invalid], cx: &mut Context<Self>) -> AnyElement {
        let t = cx.ui_theme();
        let (muted, red) = (t.muted_foreground, t.destructive);
        let rows: Vec<AnyElement> = editor
            .option_rows()
            .filter_map(|(id, ..)| self.profile_options.iter().find(|o| o.id == id))
            .map(|inputs| {
                let id = inputs.id;
                let error = |part: OptionPart| errors.iter().find(|e| e.at == At::Option(id, part)).map(|e| e.why.clone());
                let (key_error, value_error) = (error(OptionPart::Key), error(OptionPart::Value));
                // Named as the focus line words them: `option N key`.
                let place = editor.option_place(id).unwrap_or_default();
                let part = move |part: &str| field_name(&format!("option {place} {part}"));
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap_0p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&inputs.key).invalid(key_error.is_some()))
                                    .hit_target(part("key")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&inputs.value).invalid(value_error.is_some()))
                                    .hit_target(part("value")),
                            )
                            .child(
                                Button::icon_only(("profile-option-remove", id.get()), Icon::X, "Remove option")
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::IconSm)
                                    .focus(&inputs.remove)
                                    .tooltip_for("Remove option", None)
                                    .on_click(cx.listener(move |this, _, window, cx| this.remove_option(id, window, cx)))
                                    .hit_target(part("remove")),
                            ),
                    )
                    .children(
                        [key_error, value_error]
                            .into_iter()
                            .flatten()
                            .map(|e| div().text_xs().text_color(red).child(SharedString::from(e))),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_1()
            .children(rows)
            .child(
                div().flex().child(
                    Button::new("profile-add-option", "Add option")
                        .icon(Icon::Plus)
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .disabled(!editor.can_add_option())
                        .focus(&self.add_option_handle)
                        .on_click(cx.listener(|this, _, window, cx| this.add_option(window, cx)))
                        .hit_target(field_name("Add option")),
                ),
            )
            .child(div().text_xs().text_color(muted).child(
                "Set when a conversation starts, before its first prompt, the model first. A key is an option's category, id or name; a value is one of its choices, or true or false.",
            ))
            .into_any_element()
    }

    /// The "Run commands" switch (`terminals`) and its note.
    fn render_terminals_toggle(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> AnyElement {
        const NOTE: &str = "Let the agent have commands run on its host as you, outside its own sandbox";
        let switch = Switch::new("profile-terminals", Field::Terminals.label(), editor.terminals())
            .description(Some(NOTE))
            .focus(&self.terminals_handle)
            .on_click(cx.listener(|this, _: &bool, window, cx| this.edit_profile(window, cx, |e| e.toggle_terminals())))
            .hit_target(field_name(Field::Terminals.label()));
        switch_row(switch, NOTE)
    }

    /// The "Share agent process" switch (`share_process`) and its note
    /// (OpenSpec change `agents-shared-process`, question 11), laid out as
    /// the "Run commands" row.
    fn render_share_process_toggle(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> AnyElement {
        const NOTE: &str = "Zones of this profile use one agent process; a crash stops them all";
        let switch = Switch::new("profile-share-process", Field::ShareProcess.label(), editor.share_process())
            .description(Some(NOTE))
            .focus(&self.share_process_handle)
            .on_click(cx.listener(|this, _: &bool, window, cx| this.edit_profile(window, cx, |e| e.toggle_share_process())))
            .hit_target(field_name(Field::ShareProcess.label()));
        switch_row(switch, NOTE)
    }

    /// The "Brindle tools" switch (`brindle_tools`, OpenSpec change
    /// `agents-mcp-server`, decision 15) and its note, laid out as the
    /// "Share agent process" row. The note says when it applies.
    fn render_brindle_tools_toggle(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> AnyElement {
        const NOTE: &str = "Lets the agent show files in the conversation; applies when an agent starts or a conversation is continued";
        let switch = Switch::new("profile-brindle-tools", Field::BrindleTools.label(), editor.brindle_tools())
            .description(Some(NOTE))
            .focus(&self.brindle_tools_handle)
            .on_click(cx.listener(|this, _: &bool, window, cx| this.edit_profile(window, cx, |e| e.toggle_brindle_tools())))
            .hit_target(field_name(Field::BrindleTools.label()));
        switch_row(switch, NOTE)
    }

    /// The Ask for directory choice (`ask_cwd`, decision 6): shadcn's
    /// `Field`, the select and, as its `FieldDescription`, what `default`
    /// does for the profile's type. It sets no styling (`design R5`).
    fn render_ask_choice(&self, editor: &ProfileEditor) -> AnyElement {
        // Laid out in the row as the Remote choice is.
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                UiField::new()
                    .child(self.choice_slot(Field::AskCwd).hit_target(field_name(Field::AskCwd.label())))
                    .child(FieldDescription::new(editor.ask_description())),
            )
            .into_any_element()
    }

    /// The Billing choice (`billing`, OpenSpec change
    /// `agents-billing-plan`): shadcn's `Field`, the select and, as its
    /// `FieldDescription`, what Automatic follows. It sets no styling
    /// (`design R5`).
    fn render_billing_choice(&self) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                UiField::new()
                    .child(self.choice_slot(Field::Billing).hit_target(field_name(Field::Billing.label())))
                    .child(FieldDescription::new(BILLING_NOTE)),
            )
            .into_any_element()
    }

    /// The Remote choice: the select, the target of the remote it names
    /// beneath it, why an inline table has none chosen, and Edit remote.
    fn render_remote_choice(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> AnyElement {
        let edit = editor.remote_to_edit().map(str::to_string);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                UiField::new()
                    .orientation(FieldOrientation::Horizontal)
                    .child(self.choice_slot(Field::Remote).flex_1().min_w_0().hit_target(field_name(Field::Remote.label())))
                    .children(edit.map(|name| {
                        Button::new("profile-edit-remote", "Edit remote")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .focus(&self.edit_remote_handle)
                            .on_click(cx.listener(move |this, _, window, cx| this.open_remote(&name, window, cx)))
                            .hit_target(field_name("Edit remote"))
                    })),
            )
            .children(editor.remote_target().map(|target| FieldDescription::new(target.to_string())))
            .into_any_element()
    }

    /// The default checkbox and its note. The current default can't be
    /// unticked, so its checkbox is disabled.
    fn render_default_toggle(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.ui_theme().muted_foreground;
        let locked = editor.default_locked();
        let note = editor.default_note();
        let toggle = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.edit_profile(window, cx, |e| e.toggle_default());
        };
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_2()
            .child(
                Checkbox::new("profile-default", Field::Default.label(), editor.is_default())
                    .description(Some(note))
                    .disabled(locked)
                    .focus(&self.default_handle)
                    .on_click(cx.listener(move |this, _: &bool, window, cx| toggle(this, window, cx)))
                    .hit_target(field_name(Field::Default.label())),
            )
            .child(
                div()
                    .id("profile-default-note")
                    .text_xs()
                    .text_color(muted)
                    // The note is the checkbox's label: a click on it toggles too.
                    .when(!locked, |d| {
                        d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                            window.focus(&this.default_handle, cx);
                            toggle(this, window, cx)
                        }))
                    })
                    .child(note),
            )
            .into_any_element()
    }
}

/// A switch and its note in a row: shadcn's horizontal `Field`, the note
/// its `FieldDescription` (and the switch's description, given by the
/// caller, for assistive technology). The row sets no styling of its own
/// (`design R5`).
fn switch_row(switch: impl IntoElement, note: &'static str) -> AnyElement {
    UiField::new()
        .orientation(FieldOrientation::Horizontal)
        .child(switch)
        .child(FieldDescription::new(note))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    const CONFIG: &str = r#"# test config
default_profile = "work"

# the shell
[[profiles]]
name = "Shell"

[[profiles]]
name = "htop"
command = "htop"

# my work profile
[[profiles]]
name = "Work"
cwd = "~/src"
env = { PAGER = "less -R" }
args = ["-c", "echo hi; exec bash"]
theme = "gone"
"#;

    const THEMES: &[&str] = &["brindle-dark", "tokyo-night", "mine"];

    fn path() -> &'static Path {
        Path::new("/c/config.toml")
    }

    /// The config file as text: the state reads it, and each edit the state
    /// asks for is written to it as the view writes it to the file, then
    /// reported back with `written`.
    struct Fixture {
        text: Option<String>,
    }

    impl Fixture {
        fn new(text: &str) -> Self {
            Self { text: Some(text.to_string()) }
        }

        fn read(&self) -> FileText {
            Ok(self.text.clone())
        }

        fn state(&self) -> ProfilesState {
            ProfilesState::new(path(), &self.read(), Vec::new(), None)
        }

        fn text(&self) -> String {
            self.text.clone().unwrap_or_default()
        }

        fn config(&self) -> Config {
            Config::parse(&self.text()).unwrap().config
        }

        /// Takes what an operation returned: writes its edit and reports
        /// it. Whether it wrote, or why not.
        fn take(&mut self, state: &mut ProfilesState, step: Result<Step, String>) -> Result<bool, String> {
            match step? {
                Step::Nothing => Ok(false),
                Step::Write(edit) => {
                    let (text, applied) = config_edit::edited(self.text.as_deref(), |doc| edit.apply(doc))?;
                    self.text = Some(text);
                    state.written(&edit, applied, path(), &self.read());
                    Ok(true)
                }
            }
        }

        fn save(&mut self, state: &mut ProfilesState) -> Result<bool, String> {
            let step = state.save();
            self.take(state, step)
        }

        fn delete(&mut self, state: &mut ProfilesState) -> Result<bool, String> {
            let step = state.delete_selected();
            self.take(state, step)
        }

        fn move_selected(&mut self, state: &mut ProfilesState, up: bool) -> Result<bool, String> {
            let step = state.move_selected(up);
            self.take(state, step)
        }
    }

    fn themes() -> Vec<String> {
        THEMES.iter().map(|t| t.to_string()).collect()
    }

    fn names(state: &ProfilesState) -> Vec<&str> {
        state.entries.iter().map(|e| e.name.as_str()).collect()
    }

    fn edit<'a>(state: &'a mut ProfilesState, name: &str) -> &'a mut ProfileEditor {
        state.select(state.entries.iter().position(|e| e.name == name).unwrap());
        state.start_edit(&themes()).unwrap();
        state.editor_mut().unwrap()
    }

    fn invalid(state: &ProfilesState) -> Vec<Field> {
        match state.editor_result().unwrap() {
            Ok(_) => Vec::new(),
            Err(errors) => errors
                .into_iter()
                .filter_map(|invalid| match invalid.at {
                    At::Field(field) | At::Var(field, ..) => Some(field),
                    At::Option(..) => None,
                })
                .collect(),
        }
    }

    /// Replaces the rows of list `field` with `pairs`.
    fn set_rows(editor: &mut ProfileEditor, field: Field, pairs: &[(&str, &str)]) {
        let rows = editor.var_rows_mut(field).unwrap();
        let ids: Vec<RowId> = rows.rows().iter().map(|row| row.id).collect();
        for id in ids {
            rows.remove(id);
        }
        for (var, value) in pairs {
            let id = rows.add();
            rows.set_var(id, var);
            rows.set_value(id, value);
        }
    }

    /// The rows of list `field` as (variable, value) pairs.
    fn rows_of(editor: &ProfileEditor, field: Field) -> Vec<(String, String)> {
        editor.var_rows(field).unwrap().rows().iter().map(|row| (row.var.clone(), row.value.clone())).collect()
    }

    #[test]
    fn list_order_default_and_initial_selection() {
        let f = Fixture::new(CONFIG);
        let state = f.state();
        assert_eq!(names(&state), ["Shell", "htop", "Work"]);
        assert_eq!(state.default_index(), 2);
        assert_eq!(state.selected_index(), Some(2));
        assert!(state.describe(&None, "").contains("default=\"Work\""));
    }

    #[test]
    fn implicit_unnamed_unreadable_and_broken_files() {
        let f = Fixture::new("theme = \"mine\"\n");
        let state = f.state();
        assert_eq!(names(&state), ["Shell"]);
        assert_eq!(state.default_index(), 0);
        // An unknown key elsewhere doesn't hide the profiles; a bad profile
        // is listed with its error and can't be edited.
        let f = Fixture::new("fontsize = 3\n[[profiles]]\nname = \"Work\"\n[[profiles]]\nfont_size = \"big\"\n[[profiles]]\ncwd = \"~\"\n");
        let mut state = f.state();
        assert_eq!(names(&state), ["Work", "Profile 2", "Profile 3"]);
        assert!(state.entries[1].profile.is_err());
        state.select(1);
        assert!(state.start_edit(&themes()).unwrap_err().contains("can't be read"));
        assert!(!edit(&mut state, "Work").dirty());
        // A file that isn't TOML lists the loaded profiles, read-only.
        let f = Fixture::new("[oops\n");
        let mut state =
            ProfilesState::new(path(), &f.read(), vec![Profile { name: "Loaded".into(), ..Default::default() }], None);
        assert_eq!(names(&state), ["Loaded"]);
        assert!(state.start_edit(&themes()).unwrap_err().contains("isn't valid TOML"));
        assert!(state.start_new(&themes()).is_err());
    }

    /// What the read-only text says, and that a missing file isn't one.
    #[test]
    fn the_read_only_text_names_the_file_and_the_cause() {
        let f = Fixture::new("profiles = 3\n");
        let state = f.state();
        let why = state.read_only.clone().unwrap();
        assert!(why.starts_with("profiles in ") && why.ends_with("config.toml is not an array"), "{why}");

        // A file that can't be read at all.
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let state = ProfilesState::new(path(), &config_edit::text_from(path(), Err(denied)), Vec::new(), None);
        let why = state.read_only.clone().unwrap();
        assert!(why.starts_with("reading /c/config.toml: "), "{why}");

        // No file reads as an empty document: the implicit profile, editable.
        let mut state = Fixture { text: None }.state();
        assert_eq!(state.read_only, None);
        assert_eq!(names(&state), [IMPLICIT_PROFILE]);
        assert!(state.start_edit(&themes()).is_ok());
    }

    #[test]
    fn a_word_with_nul_is_unquotable() {
        assert_eq!(join_words(&["-c".into(), "a b".into()]).unwrap(), "-c 'a b'");
        let nul = "a\0b".to_string();
        assert_eq!(quote(&nul), Err(Unquotable { word: nul.clone() }));
        assert_eq!(join_words(&["-c".into(), nul.clone()]), Err(Unquotable { word: nul }));
        assert!(quote("a\0b").unwrap_err().to_string().contains("can't be written as a shell word"));
    }

    /// Arguments from the file that can't be written as shell words are
    /// marked invalid, saying so, and block Save until the field is edited:
    /// the text shown wouldn't be what the file has.
    #[test]
    fn an_unquotable_argument_blocks_save() {
        let mut f = Fixture::new(
            "[[profiles]]\nname = \"Odd\"\nargs = [\"-c\", \"a\\u0000b\"]\nenv = { K = \"x\\u0000y\" }\n",
        );
        let mut state = f.state();
        edit(&mut state, "Odd");
        assert_eq!(invalid(&state), [Field::Args, Field::Env]);
        let Err(errors) = state.editor_result().unwrap() else { panic!("saving must be refused") };
        let args = errors.iter().find(|e| e.at == At::Field(Field::Args)).expect("the arguments are marked");
        assert!(args.why.contains("can't be written as a shell word"), "{errors:?}");
        let value = errors.iter().find(|e| matches!(e.at, At::Var(Field::Env, _, VarPart::Value))).expect("the NUL value is marked");
        assert!(value.why.contains("NUL"), "{errors:?}");
        // The file is untouched by a refused save.
        let before = f.text();
        assert!(f.save(&mut state).is_err());
        assert_eq!(f.text(), before);
        // Editing the field replaces the words, so it is valid again.
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::Args, "-c ok");
        assert_eq!(invalid(&state), [Field::Env]);
        let editor = state.editor_mut().unwrap();
        set_rows(editor, Field::Env, &[("K", "v")]);
        assert_eq!(invalid(&state), []);
    }

    #[test]
    fn fields_as_shell_words_round_trip() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        let editor = edit(&mut state, "Work");
        assert_eq!(rows_of(editor, Field::Env), [("PAGER".to_string(), "less -R".to_string())]);
        assert_eq!(editor.text(Field::Args), "-c 'echo hi; exec bash'");
        assert_eq!(editor.theme(), Some("gone"));
        // A missing theme stays choosable, after the known ones.
        assert_eq!(editor.theme_choices.last().unwrap().as_deref(), Some("gone"));
        assert!(editor.is_default() && editor.default_locked());
        // Saving without changes keeps every value.
        f.save(&mut state).unwrap();
        let work = f.config().profiles[2].clone();
        assert_eq!(work.args, ["-c", "echo hi; exec bash"]);
        assert_eq!(work.env["PAGER"], "less -R");
        assert_eq!(work.theme.as_deref(), Some("gone"));
        assert!(f.text().contains("# my work profile\n[[profiles]]\nname = \"Work\""), "{}", f.text());
    }

    #[test]
    fn validation() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        let editor = edit(&mut state, "Work");
        editor.set_text(Field::Name, "shell");
        assert_eq!(invalid(&state), [Field::Name]);
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::Name, "  ");
        editor.set_text(Field::Args, "-c \"echo hi");
        set_rows(editor, Field::Env, &[("EDITOR", "nvim"), ("EDITOR", "vi")]);
        editor.set_text(Field::FontSize, "200");
        assert_eq!(invalid(&state), [Field::Name, Field::Args, Field::Env, Field::FontSize]);
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::Name, "Work");
        editor.set_text(Field::Args, "");
        set_rows(editor, Field::Env, &[("1X", "a")]);
        editor.set_text(Field::FontSize, "x");
        assert_eq!(invalid(&state), [Field::Env, Field::FontSize]);
        let before = f.text();
        assert!(f.save(&mut state).is_err());
        assert_eq!(f.text(), before);
        // Keeping its own name, in another case, is fine.
        let editor = state.editor_mut().unwrap();
        set_rows(editor, Field::Env, &[]);
        editor.set_text(Field::FontSize, "13.5");
        editor.set_text(Field::Name, "WORK");
        assert!(invalid(&state).is_empty());
    }

    /// "Add a variable", "Value with spaces and quotes" and "Empty row": a
    /// row added and typed is written as a plain `env` entry, a value as typed
    /// with no shell quoting, and a row left empty writes nothing.
    #[test]
    fn environment_rows_are_written_as_typed() {
        let mut f = Fixture::new("[[profiles]]\nname = \"Work\"\n");
        let mut state = f.state();
        let editor = edit(&mut state, "Work");
        set_rows(editor, Field::Env, &[("PAGER", "less -R"), ("GREETING", "it's \"here\"")]);
        editor.var_rows_mut(Field::Env).unwrap().add();
        assert!(invalid(&state).is_empty(), "an empty row is valid");
        f.save(&mut state).unwrap();
        let work = f.config().profiles[0].clone();
        assert_eq!(work.env["PAGER"], "less -R");
        assert_eq!(work.env["GREETING"], "it's \"here\"");
        assert_eq!(work.env.len(), 2, "the empty row wrote no variable");
        assert!(f.text().contains(r#"GREETING = "it's \"here\"""#), "{}", f.text());
    }

    /// "Remove a mapping" and "Map a secret in a profile": a Secrets row
    /// writes the profile's `secrets` table, and removing the last row
    /// writes no `secrets` key.
    #[test]
    fn secrets_rows_write_and_remove_the_secrets_table() {
        let mut f = Fixture::new("[[profiles]]\nname = \"codex\"\n");
        let mut state = f.state();
        let editor = edit(&mut state, "codex");
        set_rows(editor, Field::Secrets, &[("OPENAI_API_KEY", "openai")]);
        f.save(&mut state).unwrap();
        assert!(f.text().contains("secrets = { OPENAI_API_KEY = \"openai\" }"), "{}", f.text());
        let editor = edit(&mut state, "codex");
        assert_eq!(rows_of(editor, Field::Secrets), [("OPENAI_API_KEY".to_string(), "openai".to_string())]);
        let id = editor.var_rows(Field::Secrets).unwrap().rows()[0].id;
        editor.var_rows_mut(Field::Secrets).unwrap().remove(id);
        f.save(&mut state).unwrap();
        assert!(!f.text().contains("secrets"), "{}", f.text());
    }

    /// "Duplicate variable", "Bad environment word" and "Clash with
    /// Environment": each bad row is marked at its own part, and blocks Save.
    #[test]
    fn a_bad_row_is_marked_where_it_is_and_blocks_save() {
        let mut f = Fixture::new("[[profiles]]\nname = \"codex\"\n");
        let mut state = f.state();
        let editor = edit(&mut state, "codex");
        set_rows(editor, Field::Env, &[("EDITOR", "vi"), ("EDITOR", "nano"), ("MY VAR", "x")]);
        set_rows(editor, Field::Secrets, &[("EDITOR", "ed"), ("TOKEN", "")]);
        let ids = |editor: &ProfileEditor, field| -> Vec<RowId> {
            editor.var_rows(field).unwrap().rows().iter().map(|row| row.id).collect()
        };
        let (env, secrets) = (ids(editor, Field::Env), ids(editor, Field::Secrets));
        let Err(errors) = state.editor_result().unwrap() else { panic!("saving must be refused") };
        let at = |at: At| errors.iter().find(|e| e.at == at).map(|e| e.why.as_str()).unwrap_or("");
        assert!(at(At::Var(Field::Env, env[0], VarPart::Var)).is_empty(), "the first EDITOR is fine");
        assert_eq!(at(At::Var(Field::Env, env[1], VarPart::Var)), "EDITOR is already in this list");
        assert!(at(At::Var(Field::Env, env[2], VarPart::Var)).contains("MY VAR"), "{errors:?}");
        assert!(at(At::Var(Field::Secrets, secrets[0], VarPart::Var)).contains("EDITOR is also set in Environment"), "{errors:?}");
        assert!(at(At::Var(Field::Secrets, secrets[1], VarPart::Value)).contains("not empty"), "{errors:?}");
        let editor = state.editor().unwrap();
        let labels: Vec<_> = errors.iter().map(|e| editor.invalid_label(e).into_owned()).collect();
        assert!(labels.contains(&"Environment 2 variable".to_string()), "{labels:?}");
        assert!(labels.contains(&"Secrets 2 value".to_string()), "{labels:?}");
        let before = f.text();
        assert!(f.save(&mut state).is_err());
        assert_eq!(f.text(), before);
    }

    /// A local profile's fields end with the font size, then the default
    /// checkbox.
    #[test]
    fn local_fields_end_with_font_size_then_default() {
        let f = Fixture::new(CONFIG);
        let mut state = f.state();
        let editor = edit(&mut state, "Shell");
        let visible = editor.visible_fields();
        assert_eq!(visible[visible.len() - 2..], [Field::FontSize, Field::Default]);
    }

    /// The remotes the file defines, which a profile can name.
    const REMOTES: &str = r#"
[remotes.A8]
type = "ssh"
host = "A8"
connect_at_launch = true

[remotes.box]
type = "container"
container = "box"
"#;

    fn with_remotes(config: &str) -> String {
        format!("{config}{REMOTES}")
    }

    /// The Remote choice lists `none`, then the remotes the file defines
    /// that can be read, and a profile names one by its name alone.
    #[test]
    fn a_remote_is_chosen_by_name_and_written_as_one() {
        let mut f = Fixture::new(&with_remotes(CONFIG));
        let mut state = f.state();
        let editor = edit(&mut state, "Work");
        assert_eq!(editor.choice_labels(Field::Remote, &[]), ["none", "A8", "box"]);
        assert_eq!((editor.remote(), editor.choice_index(Field::Remote)), (&RemotePick::Local, Some(0)));
        assert_eq!(editor.remote_target(), None);
        assert!(editor.visible_fields().contains(&Field::Remote));
        editor.choose(Field::Remote, 1);
        assert_eq!((editor.remote_target(), editor.remote_to_edit()), (Some("ssh:A8"), Some("A8")));
        assert!(editor.dirty());
        f.save(&mut state).unwrap();
        assert_eq!(f.config().profiles[2].remote, Some(RemoteRef::Named("A8".into())));
        assert!(f.text().contains("remote = \"A8\""), "{}", f.text());
        // The remote's own table is untouched by the profile's save.
        assert!(f.text().contains("[remotes.A8]") && f.text().contains("connect_at_launch = true"), "{}", f.text());

        // Opened again it shows the remote, and choosing another then none.
        let editor = edit(&mut state, "Work");
        assert_eq!((editor.choice_index(Field::Remote), editor.remote_target()), (Some(1), Some("ssh:A8")));
        assert!(!editor.dirty());
        editor.choose(Field::Remote, 2);
        assert_eq!(editor.remote_target(), Some("container:box"));
        f.save(&mut state).unwrap();
        assert_eq!(f.config().profiles[2].remote, Some(RemoteRef::Named("box".into())));
        let editor = edit(&mut state, "Work");
        editor.choose(Field::Remote, 0);
        f.save(&mut state).unwrap();
        assert_eq!(f.config().profiles[2].remote, None);
        assert!(!f.text().contains("remote = "), "{}", f.text());
    }

    /// Saving another edit of a profile that names a remote keeps the
    /// remote, whether or not the file defines it.
    #[test]
    fn saving_an_edit_keeps_the_remote_a_profile_names() {
        let text = with_remotes(
            "[[profiles]]\nname = \"A8\"\nremote = \"A8\"\n[[profiles]]\nname = \"lab\"\nremote = \"lab\"\n",
        );
        let mut f = Fixture::new(&text);
        let mut state = f.state();
        for name in ["A8", "lab"] {
            edit(&mut state, name).set_text(Field::Cwd, "/srv");
            f.save(&mut state).unwrap();
        }
        let config = f.config();
        let named: Vec<(&str, Option<&RemoteRef>, Option<&str>)> =
            config.profiles.iter().map(|p| (p.name.as_str(), p.remote.as_ref(), p.cwd.as_deref())).collect();
        assert_eq!(
            named,
            [
                ("A8", Some(&RemoteRef::Named("A8".into())), Some("/srv")),
                ("lab", Some(&RemoteRef::Named("lab".into())), Some("/srv")),
            ]
        );
        assert_eq!(f.text().matches("[remotes.").count(), 2, "{}", f.text());
    }

    /// A name the file doesn't define stays chosen, marked, so the profile
    /// isn't changed by being opened; there is no remote to edit.
    #[test]
    fn a_remote_the_file_does_not_define_is_marked_and_kept() {
        let f = Fixture::new(&with_remotes("[[profiles]]\nname = \"lab\"\nremote = \"lab\"\n"));
        let mut state = f.state();
        let editor = edit(&mut state, "lab");
        assert_eq!(editor.choice_labels(Field::Remote, &[]), ["none", "A8", "box", "lab (not defined)"]);
        assert_eq!(editor.choice_index(Field::Remote), Some(3));
        assert_eq!((editor.remote_target(), editor.remote_to_edit()), (None, None));
        assert!(!editor.dirty());
        assert!(invalid(&state).is_empty());
        // The list says so too.
        let rows = state.rows();
        assert!(rows[0].detail.starts_with("lab (not defined) · "), "{}", rows[0].detail);
    }

    /// A profile that still has an inline remote table opens with no remote
    /// chosen and can't be saved until it has one; its table is not read.
    #[test]
    fn an_inline_remote_table_has_no_choice_and_blocks_save() {
        let text = with_remotes(
            "[[profiles]]\nname = \"old\"\nremote = { type = \"ssh\", host = \"A8\" }\n",
        );
        let mut f = Fixture::new(&text);
        let mut state = f.state();
        assert!(state.rows()[0].detail.contains("inline table (not read)"), "{}", state.rows()[0].detail);
        let editor = edit(&mut state, "old");
        assert_eq!((editor.remote(), editor.choice_index(Field::Remote)), (&RemotePick::Inline, None));
        assert_eq!(editor.remote_to_edit(), None);
        assert_eq!(invalid(&state), [Field::Remote]);
        let line = state.describe(&None, "Remote");
        assert!(line.contains("remote=inline-table") && line.contains("invalid=[\"Remote\"]"), "{line}");
        assert!(f.save(&mut state).is_err());
        // Choosing a defined remote replaces the table.
        let editor = state.editor_mut().unwrap();
        editor.choose(Field::Remote, 1);
        assert!(invalid(&state).is_empty());
        f.save(&mut state).unwrap();
        assert_eq!(f.config().profiles[0].remote, Some(RemoteRef::Named("A8".into())));
        assert!(!f.text().contains("type = \"ssh\", host"), "{}", f.text());
    }

    #[test]
    fn the_remote_shows_in_the_dump() {
        let f = Fixture::new(&with_remotes(CONFIG));
        let mut state = f.state();
        edit(&mut state, "Work");
        let line = state.describe(&None, "Remote");
        assert!(line.contains("remote=none kind=terminal"), "{line}");
        assert!(!line.contains("connect_at_launch"), "{line}");
        state.editor_mut().unwrap().choose(Field::Remote, 1);
        let line = state.describe(&None, "Remote");
        assert!(line.contains("remote=A8 kind=terminal"), "{line}");
    }

    /// A select's index is the option the editor shows, and choosing an
    /// index sets it.
    #[test]
    fn choice_indexes() {
        let f = Fixture::new(CONFIG);
        let mut state = f.state();
        let editor = edit(&mut state, "Work");
        // Follow global, the three themes, then the missing `gone`.
        assert_eq!(editor.choice_count(Field::Theme), 5);
        assert_eq!(editor.choice_index(Field::Theme), Some(4));
        editor.choose(Field::Theme, 0);
        assert_eq!((editor.theme(), editor.choice_index(Field::Theme)), (None, Some(0)));
        editor.choose(Field::Theme, 4);
        assert_eq!(editor.theme(), Some("gone"));
        editor.choose(Field::Theme, 2);
        assert_eq!(editor.theme(), Some("tokyo-night"));
        // Out of range changes nothing.
        editor.choose(Field::Theme, 9);
        assert_eq!(editor.theme(), Some("tokyo-night"));
        // With no remote defined, `none` is the only choice.
        assert_eq!((editor.choice_count(Field::Remote), editor.choice_index(Field::Remote)), (1, Some(0)));
        // Text fields aren't choices.
        assert_eq!((editor.choice_count(Field::Cwd), editor.choice_index(Field::Cwd)), (0, None));
    }

    #[test]
    fn theme_and_font_size_preview() {
        let f = Fixture::new(CONFIG);
        let mut state = f.state();
        assert!(state.preview().is_none());
        let editor = edit(&mut state, "Shell");
        // Shell follows the global theme (option 0); option 1 is brindle-dark.
        editor.choose(Field::Theme, 1);
        editor.set_text(Field::FontSize, "18");
        let (name, profile) = state.preview().unwrap();
        assert_eq!((name.as_str(), profile.theme.as_deref(), profile.font_size), ("Shell", Some("brindle-dark"), Some(18.0)));
        // An invalid size keeps the one it had.
        state.editor_mut().unwrap().set_text(Field::FontSize, "1");
        assert_eq!(state.preview().unwrap().1.font_size, None);
        state.discard();
        assert!(state.preview().is_none());
        assert_eq!(f.text(), CONFIG);
        // New profiles have no tabs to preview on.
        state.start_new(&themes()).unwrap();
        assert!(state.preview().is_none());
    }

    #[test]
    fn rename_the_default() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        edit(&mut state, "Work").set_text(Field::Name, "Job");
        assert_eq!(f.save(&mut state), Ok(true));
        let config = f.config();
        assert_eq!(config.default_profile.as_deref(), Some("Job"));
        assert_eq!(config.profiles[2].name, "Job");
        assert_eq!(state.take_renames(), [("Work".to_string(), "Job".to_string())]);
        assert!(state.take_renames().is_empty());
        assert_eq!(state.selected_entry().unwrap().name, "Job");
        assert!(matches!(state.mode, Mode::List));
    }

    #[test]
    fn make_default() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        let editor = edit(&mut state, "htop");
        assert!(!editor.is_default());
        editor.toggle_default();
        f.save(&mut state).unwrap();
        assert_eq!(f.config().default_profile.as_deref(), Some("htop"));
        // The default can't be unchecked.
        let editor = edit(&mut state, "htop");
        editor.toggle_default();
        assert!(editor.is_default());
    }

    #[test]
    fn new_and_duplicate() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        state.start_new(&themes()).unwrap();
        assert_eq!(state.editor().unwrap().text(Field::Name), "Profile 4");
        state.discard();
        state.select(2);
        state.start_duplicate(&themes()).unwrap();
        let editor = state.editor().unwrap();
        assert_eq!(editor.text(Field::Name), "Work copy");
        assert!(!editor.is_default());
        assert_eq!(editor.text(Field::Cwd), "~/src");
        f.save(&mut state).unwrap();
        assert_eq!(names(&state), ["Shell", "htop", "Work", "Work copy"]);
        assert_eq!(state.selected_entry().unwrap().name, "Work copy");
        assert_eq!(f.config().default_profile.as_deref(), Some("work"));
        state.select(2);
        state.start_duplicate(&themes()).unwrap();
        assert_eq!(state.editor().unwrap().text(Field::Name), "Work copy 2");
    }

    #[test]
    fn first_profile_on_an_empty_config() {
        let mut f = Fixture::new("# nothing\n");
        let mut state = f.state();
        state.start_new(&themes()).unwrap();
        state.editor_mut().unwrap().set_text(Field::Name, "Work");
        f.save(&mut state).unwrap();
        assert_eq!(names(&state), ["Shell", "Work"]);
    }

    #[test]
    fn deleting() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        state.select(2);
        state.request_delete().unwrap();
        assert!(state.delete_question().contains("default profile"));
        f.delete(&mut state).unwrap();
        assert_eq!(names(&state), ["Shell", "htop"]);
        assert_eq!(f.config().default_profile, None);
        assert!(f.text().starts_with("# test config\n"));
        state.select(0);
        assert_eq!(state.delete_question(), "Delete \"Shell\"?");
        f.delete(&mut state).unwrap();
        assert!(state.request_delete().unwrap_err().contains("last profile"));
        assert_eq!(names(&state), ["htop"]);
    }

    #[test]
    fn moving() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        state.select(2);
        assert_eq!(f.move_selected(&mut state, true), Ok(true));
        assert_eq!(names(&state), ["Shell", "Work", "htop"]);
        assert_eq!(state.selected_index(), Some(1));
        assert!(f.text().contains("# my work profile\n[[profiles]]\nname = \"Work\""));
        state.select(0);
        assert_eq!(f.move_selected(&mut state, true), Ok(false));
        assert_eq!(f.config().profiles[1].name, "Work");
    }

    /// Up and down step through the list and wrap; in the editor and the
    /// delete question they leave the selection alone.
    #[test]
    fn moving_the_selection_wraps_in_the_list_only() {
        let f = Fixture::new(CONFIG);
        let mut state = f.state();
        assert_eq!(state.selected_entry().unwrap().name, "Work");
        state.move_selection(true);
        assert_eq!(state.selected_entry().unwrap().name, "Shell");
        state.move_selection(false);
        assert_eq!(state.selected_entry().unwrap().name, "Work");
        state.move_selection(false);
        assert_eq!(state.selected_entry().unwrap().name, "htop");
        state.start_edit(&themes()).unwrap();
        state.move_selection(true);
        state.discard();
        assert_eq!(state.selected_entry().unwrap().name, "htop");
        state.request_delete().unwrap();
        state.move_selection(true);
        assert_eq!(state.selected_entry().unwrap().name, "htop");
    }

    #[test]
    fn the_delete_question_is_in_the_dump() {
        let f = Fixture::new(CONFIG);
        let mut state = f.state();
        state.select(1);
        state.request_delete().unwrap();
        assert_eq!(state.describe(&None, ""), "--- settings section=Profiles mode=confirm-delete profile=\"htop\"\n");
    }

    #[test]
    fn file_changed_underneath() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        edit(&mut state, "Work").set_text(Field::Cwd, "~");
        f.text = Some(CONFIG.replace("name = \"Work\"", "name = \"Other\""));
        let before = f.text();
        let err = f.save(&mut state).unwrap_err();
        assert!(err.contains("reopen the Profiles section"), "{err}");
        assert_eq!(f.text(), before);
        assert!(state.editor().is_some());
    }

    /// Each operation returns the edit to write, with the profile it acts
    /// on as the list has it, and touches nothing.
    #[test]
    fn operations_return_their_edits() {
        let f = Fixture::new(CONFIG);
        let mut state = f.state();
        let work = ProfileRef { index: 2, name: Some("Work".into()) };
        assert_eq!(state.move_selected(true), Ok(Step::Write(ConfigEdit::MoveProfile { at: work.clone(), up: true })));
        assert_eq!(state.move_selected(false), Ok(Step::Nothing), "at the end");
        state.request_delete().unwrap();
        assert_eq!(
            state.delete_selected(),
            Ok(Step::Write(ConfigEdit::DeleteProfile { at: work.clone(), name: "Work".into() }))
        );
        assert_eq!(state.list_mode(), ListMode::List);
        // A rename of the default renames `default_profile` with it.
        edit(&mut state, "Work").set_text(Field::Name, "Job");
        let Ok(Step::Write(ConfigEdit::SaveProfile { at, profile, default, .. })) = state.save() else { panic!("a save") };
        assert_eq!((at, profile.name.as_str()), (Some(work), "Job"));
        assert_eq!(default, DefaultChange::Rename { old: "Work".into(), new: "Job".into() });
        state.discard();
        // Another made the default; a new one is added.
        edit(&mut state, "htop").toggle_default();
        let Ok(Step::Write(ConfigEdit::SaveProfile { at, default, .. })) = state.save() else { panic!("a save") };
        assert_eq!((at, default), (Some(ProfileRef { index: 1, name: Some("htop".into()) }), DefaultChange::Set("htop".into())));
        state.discard();
        state.start_new(&themes()).unwrap();
        let Ok(Step::Write(ConfigEdit::SaveProfile { at, profile, default, .. })) = state.save() else { panic!("a save") };
        assert_eq!((at, profile.name.as_str(), default), (None, "Profile 4", DefaultChange::Keep));
        // A profile renamed that isn't the default.
        state.discard();
        edit(&mut state, "Shell").set_text(Field::Name, "Main");
        let Ok(Step::Write(ConfigEdit::SaveProfile { default, .. })) = state.save() else { panic!("a save") };
        assert_eq!(default, DefaultChange::Rename { old: "Shell".into(), new: "Main".into() });
        assert_eq!(f.text(), CONFIG);
    }

    /// A reload keeps the selection by its key wherever the profile moved,
    /// and a profile that is gone gives way to the one in its place.
    #[test]
    fn a_reload_keeps_the_selection_by_key() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        assert_eq!(state.selected_entry().unwrap().name, "Work");
        // Moved to the front, elsewhere; the key matches names in any case.
        f.text = Some(
            "default_profile = \"work\"\n[[profiles]]\nname = \"WORK\"\n[[profiles]]\nname = \"Shell\"\n[[profiles]]\nname = \"htop\"\n"
                .into(),
        );
        state.reload(path(), &f.read(), None);
        assert_eq!((state.selected_index(), state.selected_entry().unwrap().name.as_str()), (Some(0), "WORK"));
        // Gone: the profile now at its place.
        f.text = Some("[[profiles]]\nname = \"Shell\"\n[[profiles]]\nname = \"htop\"\n".into());
        state.reload(path(), &f.read(), None);
        assert_eq!(state.selected_entry().unwrap().name, "Shell");
        state.select(1);
        // Gone, and the list shorter than its place: the last.
        f.text = Some("[[profiles]]\nname = \"Shell\"\n".into());
        state.reload(path(), &f.read(), None);
        assert_eq!(state.selected_entry().unwrap().name, "Shell");
        // A deleted profile's place, after the write.
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        state.select(1);
        f.delete(&mut state).unwrap();
        assert_eq!(state.selected_entry().unwrap().name, "Work");
        // An edit discarded goes back to the profile it was opened on.
        edit(&mut state, "Shell");
        f.text = Some(CONFIG.replace("[[profiles]]\nname = \"Shell\"\n", ""));
        let text = f.read();
        state.reload(path(), &text, None);
        state.discard();
        assert_eq!(state.selected_entry().unwrap().name, "htop", "Shell went: the one in its place");
    }

    /// The list's rows: name, detail, shortcut digit, selection and the
    /// default, as the view draws them.
    #[test]
    fn rows_mark_the_selection_and_the_default() {
        let f = Fixture::new(&format!("{CONFIG}[[profiles]]\nfont_size = \"big\"\n"));
        let mut state = f.state();
        state.select(1);
        let rows = state.rows();
        assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Shell", "htop", "Work", "Profile 4"]);
        assert_eq!(rows.iter().map(|r| (r.selected, r.default)).collect::<Vec<_>>(), [
            (false, false),
            (true, false),
            (false, true),
            (false, false)
        ]);
        assert_eq!(rows[1].hint.as_deref(), Some("2"));
        assert_eq!(rows[1].detail, state.entries[1].profile.as_ref().unwrap().description());
        assert!(!rows[3].readable && !rows[3].detail.is_empty());
    }

    /// The editor's title, default note and theme labels.
    #[test]
    fn the_editors_texts() {
        let f = Fixture::new(CONFIG);
        let mut state = f.state();
        let editor = edit(&mut state, "Work");
        assert_eq!(editor.title(), "Edit \"Work\"");
        assert!(editor.default_note().starts_with("New tabs use this profile."));
        assert_eq!(editor.theme_labels(&themes()), ["follow global", "brindle-dark", "tokyo-night", "mine", "gone (missing)"]);
        assert_eq!(editor.choice_labels(Field::Theme, &themes()), editor.theme_labels(&themes()));
        assert_eq!(editor.choice_labels(Field::Remote, &themes()), ["none"]);
        assert!(editor.choice_labels(Field::Cwd, &themes()).is_empty());
        state.discard();
        let editor = edit(&mut state, "htop");
        assert_eq!(editor.default_note(), "Use this profile for new tabs and windows");
        state.discard();
        state.start_new(&themes()).unwrap();
        assert_eq!(state.editor().unwrap().title(), "New profile");
    }

    /// Which buttons the list and the editor can press.
    #[test]
    fn buttons_follow_the_selection_and_the_file() {
        let f = Fixture::new(&format!("{CONFIG}[[profiles]]\nfont_size = \"big\"\n"));
        let mut state = f.state();
        state.select(0);
        assert!(state.enabled(Btn::Edit) && state.enabled(Btn::Down) && !state.enabled(Btn::Up));
        state.select(3);
        assert!(!state.enabled(Btn::Edit) && !state.enabled(Btn::Duplicate), "unreadable");
        assert!(state.enabled(Btn::Delete) && state.enabled(Btn::Up) && !state.enabled(Btn::Down));
        let single = Fixture::new("[[profiles]]\nname = \"Only\"\n").state();
        assert!(!single.enabled(Btn::Delete));
    }

    /// `Shell`, then an agent profile `Agent` running `agent-acp`.
    const AGENT_CONFIG: &str = r#"[[profiles]]
name = "Shell"

# my agent
[[profiles]]
name = "Agent"
type = "agent"
command = "agent-acp"
args = ["--acp"]
"#;

    /// agents-profiles 8.1: an agent profile is listed with its agent
    /// description and marked; the others aren't.
    #[test]
    fn rows_mark_agent_profiles() {
        let mut state = Fixture::new(AGENT_CONFIG).state();
        state.select(1);
        let rows = state.rows();
        let shown: Vec<_> = rows.iter().map(|r| (r.name.as_str(), r.detail.as_str(), r.agent, r.readable)).collect();
        assert_eq!(shown[1], ("Agent", "agent · agent-acp", true, true));
        assert!(!rows[0].agent);
        assert_eq!(rows[1].hint.as_deref(), Some("2"));
        assert!(rows[1].selected);
        let line = state.describe(&None, "");
        assert!(line.contains(" profiles=[\"Shell\", \"Agent\"] agent=[\"Agent\"] error=None"), "{line}");
        // The default marker, when `default_profile` names it.
        let state = Fixture::new(&format!("default_profile = \"Agent\"\n{AGENT_CONFIG}")).state();
        assert_eq!(state.rows().iter().map(|r| r.default).collect::<Vec<_>>(), [false, true]);
        // An unreadable profile isn't marked.
        let state = Fixture::new("[[profiles]]\nname = \"A\"\ntype = \"agent\"\nfont_size = \"big\"\n").state();
        assert!(!state.rows()[0].agent && !state.rows()[0].readable);
    }

    /// `settings-agent-profiles` 3.4: Edit and Duplicate open an agent
    /// profile too; New makes a terminal profile unless its Type is
    /// chosen.
    #[test]
    fn agent_profiles_are_edited_and_duplicated() {
        let mut f = Fixture::new(AGENT_CONFIG);
        let mut state = f.state();
        state.select(1);
        assert!(state.enabled(Btn::Edit) && state.enabled(Btn::Duplicate));
        state.start_edit(&themes()).unwrap();
        let editor = state.editor().unwrap();
        assert_eq!((editor.kind(), editor.title()), (ProfileKind::Agent, "Edit agent \"Agent\"".to_string()));
        state.discard();
        state.start_duplicate(&themes()).unwrap();
        let editor = state.editor().unwrap();
        assert_eq!((editor.kind(), editor.text(Field::Name)), (ProfileKind::Agent, "Agent copy"));
        assert_eq!(editor.text(Field::Command), "agent-acp");
        state.discard();
        // New makes a terminal profile.
        state.start_new(&themes()).unwrap();
        assert_eq!(state.editor_result().unwrap().unwrap().kind(), ProfileKind::Terminal);
        state.discard();
        // Moved whole, then deleted.
        state.select(1);
        assert_eq!(f.move_selected(&mut state, true), Ok(true));
        assert_eq!(names(&state), ["Agent", "Shell"]);
        let moved = "# my agent\n[[profiles]]\nname = \"Agent\"\ntype = \"agent\"\ncommand = \"agent-acp\"\nargs = [\"--acp\"]\n";
        assert!(f.text().trim_start().starts_with(moved), "{}", f.text());
        assert_eq!(f.config().profiles[0].kind(), ProfileKind::Agent);
        assert_eq!(f.delete(&mut state), Ok(true));
        assert_eq!(names(&state), ["Shell"]);
    }

    // ---- settings-agent-profiles ----

    const RICH: &str = r#"[[profiles]]
name = "Shell"

# my agent
[[profiles]]
name = "Agent" # shown in the menu
type = "agent"
command = "agent-acp"
args = ["--acp"]
env = { LOG = "debug" }

[profiles.options]
# the model
model = "fast" # quick
"Fast mode" = true
quoted = "true"
"#;

    fn agent_editor(f: &Fixture) -> ProfilesState {
        let mut state = f.state();
        state.select(1);
        state.start_edit(&themes()).unwrap();
        state
    }

    /// 3.1: which fields show for a new and a saved profile of each type
    /// and remote kind; the type is fixed once saved.
    #[test]
    fn the_visible_fields_follow_the_type_and_the_target() {
        let f = Fixture::new(RICH);
        let mut state = f.state();
        state.start_new(&themes()).unwrap();
        let editor = state.editor_mut().unwrap();
        let shows = |editor: &ProfileEditor, field| editor.visible_fields().contains(&field);
        assert!(shows(editor, Field::Type));
        assert!(!shows(editor, Field::Options) && !shows(editor, Field::Terminals));
        assert!(!shows(editor, Field::ShareProcess), "a terminal profile has no Share agent process switch");
        editor.choose(Field::Type, 1);
        assert_eq!((editor.kind(), editor.title().as_str()), (ProfileKind::Agent, "New agent profile"));
        assert!(shows(editor, Field::Options) && shows(editor, Field::Terminals));
        let fields = editor.visible_fields();
        let at = |field| fields.iter().position(|f| *f == field);
        assert_eq!(at(Field::ShareProcess), at(Field::Terminals).map(|n| n + 1), "beside Run commands: {fields:?}");
        assert_eq!(editor.choice_index(Field::Type), Some(1));
        assert_eq!(editor.choice_labels(Field::Type, &[]), ["terminal", "agent"]);
        assert!(shows(editor, Field::Remote), "the remote is a profile's choice, whatever its type");
        editor.choose(Field::Type, 0);
        // A saved profile has no Type, and can't change it.
        let mut state = agent_editor(&f);
        let editor = state.editor_mut().unwrap();
        assert!(!shows(editor, Field::Type) && shows(editor, Field::Options));
        editor.choose_kind(ProfileKind::Terminal);
        editor.choose(Field::Type, 0);
        assert_eq!(editor.kind(), ProfileKind::Agent);
        state.discard();
        state.select(0);
        state.start_edit(&themes()).unwrap();
        let editor = state.editor().unwrap();
        assert!(!shows(editor, Field::Type) && !shows(editor, Field::Options));
        assert_eq!(editor.title(), "Edit \"Shell\"");
        assert!(editor.note().contains("new tabs only"));
    }

    /// 3.2: rows by id, in key order when opened.
    #[test]
    fn option_rows_are_added_edited_and_removed_by_id() {
        let f = Fixture::new(RICH);
        let mut state = agent_editor(&f);
        let editor = state.editor_mut().unwrap();
        let rows = |editor: &ProfileEditor| -> Vec<(u32, String, String)> {
            editor.option_rows().map(|(id, k, v)| (id.get(), k.to_string(), v.to_string())).collect()
        };
        assert_eq!(
            rows(editor),
            [
                (0, "Fast mode".into(), "true".into()),
                (1, "model".into(), "fast".into()),
                (2, "quoted".into(), "true".into())
            ]
        );
        let (first, middle) = (editor.option_rows().next().unwrap().0, editor.option_rows().nth(1).unwrap().0);
        editor.remove_option(middle);
        assert_eq!(rows(editor).iter().map(|r| r.0).collect::<Vec<_>>(), [0, 2], "the others keep their ids and text");
        let added = editor.add_option().unwrap();
        assert_eq!(added.get(), 3, "ids aren't reused");
        editor.set_option_key(added, "mode");
        editor.set_option_value(added, "plan");
        editor.set_option_value(first, "false");
        let profile = state.editor_result().unwrap().unwrap();
        assert_eq!(profile.options["Fast mode"], OptionSetting::Flag(false), "an edited `false` is a flag");
        assert_eq!(profile.options["quoted"], OptionSetting::Text("true".into()), "an untouched \"true\" stays text");
        assert_eq!(profile.options["mode"], OptionSetting::Text("plan".into()));
        assert!(!profile.options.contains_key("model"));
    }

    #[test]
    fn add_option_stops_at_the_most_and_a_blank_row_is_left_out() {
        let f = Fixture::new(RICH);
        let mut state = agent_editor(&f);
        let editor = state.editor_mut().unwrap();
        while editor.add_option().is_some() {}
        assert_eq!(editor.option_rows().count(), MAX_STARTING_OPTIONS);
        assert!(!editor.can_add_option() && editor.add_option().is_none());
        let blanks: Vec<_> = editor.option_rows().filter(|(_, k, v)| k.is_empty() && v.is_empty()).map(|r| r.0).collect();
        assert_eq!(blanks.len(), MAX_STARTING_OPTIONS - 3);
        // Blank rows don't count against Save.
        let profile = state.editor_result().unwrap().unwrap();
        assert_eq!(profile.options.len(), 3);
    }

    /// A hidden type's values are kept while the editor is open, and left
    /// out of what it gives.
    #[test]
    fn a_hidden_types_values_are_kept_and_not_saved() {
        let f = Fixture::new(RICH);
        let mut state = f.state();
        state.start_new(&themes()).unwrap();
        let editor = state.editor_mut().unwrap();
        editor.choose(Field::Type, 1);
        editor.set_text(Field::Command, "agent");
        let id = editor.add_option().unwrap();
        editor.set_option_key(id, "mode");
        editor.set_option_value(id, "plan");
        editor.toggle_terminals();
        assert!(!state.editor_result().unwrap().unwrap().terminals());
        let editor = state.editor_mut().unwrap();
        assert!(editor.share_process(), "sharing is the default");
        editor.toggle_share_process();
        assert!(!state.editor_result().unwrap().unwrap().share_process());
        let editor = state.editor_mut().unwrap();
        editor.choose(Field::Type, 0);
        let terminal = state.editor_result().unwrap().unwrap();
        assert_eq!(terminal.kind(), ProfileKind::Terminal);
        assert!(terminal.options.is_empty() && terminal.terminals());
        assert!(terminal.share_process_key.is_none(), "a terminal profile writes no share_process");
        assert!(terminal.brindle_tools_key.is_none(), "a terminal profile writes no brindle_tools");
        let editor = state.editor_mut().unwrap();
        editor.choose(Field::Type, 1);
        assert_eq!(editor.option_rows().count(), 1, "kept while open");
        assert_eq!(state.editor_result().unwrap().unwrap().options.len(), 1);
    }

    /// 3.3: each finding, at its place.
    #[test]
    fn each_finding_is_marked_at_its_field_or_row() {
        let f = Fixture::new(RICH);
        let mut state = f.state();
        state.start_new(&themes()).unwrap();
        let editor = state.editor_mut().unwrap();
        editor.choose(Field::Type, 1);
        let findings = |state: &ProfilesState| match state.editor_result().unwrap() {
            Ok(_) => Vec::new(),
            Err(errors) => errors,
        };
        assert_eq!(findings(&state), [Invalid::field(Field::Command, "an agent profile needs a command")]);
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::Command, "agent");
        let (a, b, c, d) = (
            editor.add_option().unwrap(),
            editor.add_option().unwrap(),
            editor.add_option().unwrap(),
            editor.add_option().unwrap(),
        );
        editor.set_option_value(a, "plan");
        editor.set_option_key(b, "mode");
        editor.set_option_key(c, "mode");
        editor.set_option_value(c, "build");
        editor.set_option_value(b, "plan");
        editor.set_option_key(d, "bad");
        editor.set_option_value(d, &"x".repeat(1025));
        let found: Vec<(At, String)> = findings(&state).into_iter().map(|i| (i.at, i.why)).collect();
        assert_eq!(
            found,
            [
                (At::Option(a, OptionPart::Key), "give the option's key".to_string()),
                (At::Option(c, OptionPart::Key), "\"mode\" is set above".to_string()),
                (At::Option(d, OptionPart::Value), "the value is over 1 KiB".to_string()),
            ]
        );
        let editor = state.editor_mut().unwrap();
        editor.set_option_key(a, "k");
        editor.set_option_value(a, "");
        assert!(findings(&state).iter().any(|i| i.at == At::Option(a, OptionPart::Value)
            && i.why == "give a value: a choice, or true or false"));
        let editor = state.editor().unwrap();
        let labels: Vec<_> = findings(&state).iter().map(|i| editor.invalid_label(i).into_owned()).collect();
        assert_eq!(labels, ["option 1 value", "option 3 key", "option 4 value"]);
    }

    /// 3.3: a profile the config refuses opens, marked.
    #[test]
    fn a_profile_the_config_refuses_opens_with_its_problems_marked() {
        let many: Vec<String> = (0..33).map(|n| format!("k{n} = \"v\"")).collect();
        let text = format!(
            "[[profiles]]\nname = \"A\"\ntype = \"agent\"\n[[profiles]]\nname = \"B\"\ntype = \"agent\"\ncommand = \"x\"\n[profiles.options]\n{}\n",
            many.join("\n")
        );
        let f = Fixture::new(&text);
        let mut state = f.state();
        state.start_edit(&themes()).unwrap();
        assert_eq!(invalid(&state), [Field::Command]);
        state.discard();
        state.select(1);
        state.start_edit(&themes()).unwrap();
        assert_eq!(invalid(&state), [Field::Options]);
    }

    /// 3.4: a save of an agent profile carries what was opened, writes only
    /// what changed, and a new agent profile is written with its type.
    #[test]
    fn an_agent_save_writes_only_what_changed() {
        let mut f = Fixture::new(RICH);
        let mut state = agent_editor(&f);
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::Args, "--acp --verbose");
        let Ok(Step::Write(ConfigEdit::SaveProfile { opened, .. })) = state.save() else { panic!("a save") };
        assert_eq!(opened.map(|p| p.name), Some("Agent".to_string()));
        assert_eq!(f.save(&mut state), Ok(true));
        assert_eq!(f.text(), RICH.replace("args = [\"--acp\"]", "args = [\"--acp\", \"--verbose\"]"));
        let profile = f.config().profiles.remove(1);
        assert_eq!(profile.args, ["--acp", "--verbose"]);
        // New: an agent, Save unavailable until it has a command.
        let mut state = f.state();
        state.start_new(&themes()).unwrap();
        let editor = state.editor_mut().unwrap();
        editor.choose(Field::Type, 1);
        assert!(!state.enabled(Btn::Save));
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::Command, "codex-acp");
        let id = editor.add_option().unwrap();
        editor.set_option_key(id, "mode");
        editor.set_option_value(id, "plan");
        editor.toggle_terminals();
        assert!(state.enabled(Btn::Save));
        assert_eq!(f.save(&mut state), Ok(true));
        let saved = f.config().profiles.remove(2);
        assert_eq!((saved.kind(), saved.command.as_deref(), saved.terminals()), (ProfileKind::Agent, Some("codex-acp"), false));
        assert_eq!(saved.options["mode"], OptionSetting::Text("plan".into()));
    }

    /// `profiles-ask-directory` 4.3: Ask for directory, after the
    /// directory on either type, saves `always` as `ask_cwd = true`,
    /// `never` as `false`, and `default` as no key; its description says
    /// what `default` does for the type.
    #[test]
    fn ask_for_directory_writes_ask_cwd_or_removes_it() {
        let mut f = Fixture::new(RICH);
        let mut state = f.state();
        state.start_edit(&themes()).unwrap();
        let editor = state.editor().unwrap();
        let fields = editor.visible_fields();
        let at = |field| fields.iter().position(|f| *f == field);
        assert_eq!(at(Field::AskCwd), at(Field::Cwd).map(|n| n + 1), "after the directory: {fields:?}");
        assert_eq!(editor.choice_labels(Field::AskCwd, &[]), ["default", "always", "never"]);
        assert_eq!(editor.choice_index(Field::AskCwd), Some(0));
        assert_eq!(editor.ask_description(), "default never asks");
        let save_as = |ix: usize, f: &mut Fixture, state: &mut ProfilesState| {
            if state.editor().is_none() {
                state.select(0);
                state.start_edit(&themes()).unwrap();
            }
            state.editor_mut().unwrap().choose(Field::AskCwd, ix);
            assert_eq!(f.save(state), Ok(true));
            f.config().profiles.remove(0).ask_cwd
        };
        assert_eq!(save_as(1, &mut f, &mut state), AskCwd::Always);
        assert!(f.text().contains("name = \"Shell\"\nask_cwd = true\n"), "{}", f.text());
        assert_eq!(save_as(2, &mut f, &mut state), AskCwd::Never);
        assert!(f.text().contains("ask_cwd = false"), "{}", f.text());
        assert_eq!(save_as(0, &mut f, &mut state), AskCwd::KindDefault);
        assert_eq!(f.text(), RICH, "default writes no key");
        // An agent's default asks when it sets no directory.
        let state = agent_editor(&f);
        let editor = state.editor().unwrap();
        assert_eq!(editor.ask_description(), "default asks when no directory is set");
        assert!(editor.visible_fields().contains(&Field::AskCwd));
    }

    /// `agents-billing-plan` 5.1: Billing, after Share agent process on an
    /// agent's editor only, saves `subscription` and `api` as `billing`,
    /// Automatic as no key, and a table's other lines are left alone; a
    /// value the file has that isn't one reads as Automatic and is kept
    /// until the choice changes.
    #[test]
    fn billing_writes_billing_or_removes_it() {
        let mut f = Fixture::new(RICH);
        let mut state = f.state();
        state.start_edit(&themes()).unwrap();
        let editor = state.editor().unwrap();
        assert!(!editor.visible_fields().contains(&Field::Billing), "a terminal profile has none");
        let state = agent_editor(&f);
        let editor = state.editor().unwrap();
        let fields = editor.visible_fields();
        let at = |field| fields.iter().position(|f| *f == field);
        assert_eq!(at(Field::BrindleTools), at(Field::ShareProcess).map(|n| n + 1), "after Share agent process: {fields:?}");
        assert_eq!(at(Field::Billing), at(Field::BrindleTools).map(|n| n + 1), "after Brindle tools: {fields:?}");
        assert_eq!(editor.choice_labels(Field::Billing, &[]), ["Automatic", "Subscription", "API, billed per use"]);
        assert_eq!((editor.choice_index(Field::Billing), editor.billing()), (Some(0), ProfileBilling::Auto));
        assert_eq!(editor.choice_count(Field::Billing), 3);
        assert!(BILLING_NOTE.starts_with("Automatic follows what the agent reports of its login"));

        let save_as = |ix: usize, f: &mut Fixture| {
            let mut state = agent_editor(f);
            state.editor_mut().unwrap().choose(Field::Billing, ix);
            assert_eq!(f.save(&mut state), Ok(true));
            f.config().profiles.remove(1).billing()
        };
        assert_eq!(save_as(2, &mut f), ProfileBilling::Api);
        assert!(f.text().contains("env = { LOG = \"debug\" }\nbilling = \"api\"\n"), "{}", f.text());
        assert_eq!(f.text(), RICH.replace("env = { LOG = \"debug\" }\n", "env = { LOG = \"debug\" }\nbilling = \"api\"\n"));
        assert_eq!(save_as(1, &mut f), ProfileBilling::Subscription);
        assert!(f.text().contains("billing = \"subscription\""), "{}", f.text());
        assert_eq!(save_as(0, &mut f), ProfileBilling::Auto);
        assert_eq!(f.text(), RICH, "automatic writes no key");
        assert_eq!(save_as(9, &mut f), ProfileBilling::Auto, "an index out of range changes nothing");

        // A wrong value reads as Automatic; saving another change keeps it.
        let mut f = Fixture::new(&RICH.replace("env = { LOG = \"debug\" }\n", "env = { LOG = \"debug\" }\nbilling = \"free\"\n"));
        let mut state = agent_editor(&f);
        let editor = state.editor_mut().unwrap();
        assert_eq!(editor.billing(), ProfileBilling::Auto);
        editor.set_text(Field::Args, "--acp --verbose");
        assert_eq!(f.save(&mut state), Ok(true));
        assert!(f.text().contains("billing = \"free\""), "kept as written: {}", f.text());
        let mut state = agent_editor(&f);
        state.editor_mut().unwrap().choose(Field::Billing, 1);
        assert_eq!(f.save(&mut state), Ok(true));
        assert!(f.text().contains("billing = \"subscription\"") && !f.text().contains("free"), "{}", f.text());
    }

    /// `agents-mcp-server` 5.2: the "Brindle tools" switch is on for a
    /// profile with no key, shows for an agent's editor alone, saves
    /// `brindle_tools = false`, and writes no key when on again.
    #[test]
    fn brindle_tools_writes_false_or_removes_the_key() {
        let mut f = Fixture::new(RICH);
        let mut shell = f.state();
        shell.start_edit(&themes()).unwrap();
        assert!(!shell.editor().unwrap().visible_fields().contains(&Field::BrindleTools), "a terminal profile has none");
        let mut state = agent_editor(&f);
        let editor = state.editor_mut().unwrap();
        assert!(editor.brindle_tools(), "on when the file has no key");
        assert!(editor.visible_fields().contains(&Field::BrindleTools));
        assert_eq!(Field::BrindleTools.label(), "Brindle tools");
        editor.toggle_brindle_tools();
        assert!(!state.editor_result().unwrap().unwrap().brindle_tools());
        assert_eq!(f.save(&mut state), Ok(true));
        assert!(f.text().contains("brindle_tools = false"), "{}", f.text());
        let mut state = agent_editor(&f);
        let editor = state.editor_mut().unwrap();
        assert!(!editor.brindle_tools(), "off as saved");
        editor.toggle_brindle_tools();
        assert_eq!(f.save(&mut state), Ok(true));
        assert!(!f.text().contains("brindle_tools"), "{}", f.text());
    }

    /// 3.5: the editor's dump line.
    #[test]
    fn the_dump_line_names_the_type_terminals_and_options() {
        let f = Fixture::new(RICH);
        let mut state = agent_editor(&f);
        let line = state.describe(&None, "option 1 key");
        assert!(
            line.contains("kind=agent terminals=on options=[Fast mode=true, model=fast, quoted=true] share=on invalid=[]"),
            "{line}"
        );
        let editor = state.editor_mut().unwrap();
        editor.toggle_terminals();
        editor.toggle_share_process();
        let id = editor.add_option().unwrap();
        editor.set_option_value(id, "x");
        let line = state.describe(&None, "");
        assert!(line.contains("terminals=off") && line.contains("share=off") && line.contains("invalid=[\"option 4 key\"]"), "{line}");
        state.discard();
        state.select(0);
        state.start_edit(&themes()).unwrap();
        let line = state.describe(&None, "");
        assert!(line.contains("kind=terminal terminals=- options=- share=- invalid=[]"), "{line}");
    }
}
