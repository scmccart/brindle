//! The settings dialog's Remotes section: the list of the file's
//! `[remotes.<name>]` tables, and an editor for one (its name, its target,
//! `connect_at_launch`, `attachments_dir` and `cwd`, the default directory).
//!
//! [`RemotesState`] holds the state and every rule about it and has no GPUI
//! dependency: it reads the remotes, and which profiles name each, from the
//! config file's text it is given, and returns the [`ConfigEdit`] to write,
//! never touching the file. The view half is `remotes_view.rs`.
//!
//! A remote's name is its identity (`remotes-named`, decision 4): what
//! restored tabs, recent directories and remembered agent options record.
//! Saving a saved remote under another name is therefore held for a
//! warning ([`SaveCheck::Rename`]) until the user confirms it.

use std::path::Path;

use crate::config::{Remote, RemoteTarget, is_remote_dir};
use crate::config_edit::{self, ConfigEdit, FileText};

use super::profiles::{Unquotable, join_words, split_words, var_part_label};
use super::var_rows::{Context as RowContext, RowCheck, RowId, VarPart, VarRows};
use super::{Btn, ListMode, Step};

/// A remote in the list.
#[derive(Clone, Debug)]
pub struct RemoteEntry {
    pub name: String,
    /// A remote that can't be read carries its error.
    pub remote: Result<Remote, String>,
    /// The profiles that name it, as `profile "name"` (the file's order).
    pub used_by: Vec<String>,
}

/// A row of the list, as the view draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteRow {
    pub name: String,
    /// The target (`ssh:A8`, `container:devbox`), or why it can't be read.
    pub detail: String,
    /// `used by 2 profiles`; empty when none names it.
    pub used: String,
    pub readable: bool,
    pub selected: bool,
}

/// `used by N profile(s)`, or nothing for none.
pub fn used_text(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => "used by 1 profile".to_string(),
        n => format!("used by {n} profiles"),
    }
}

/// A setting the remote editor edits, in the editor's (and tab) order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Type,
    Host,
    User,
    Port,
    Identity,
    SshArgs,
    Engine,
    Container,
    ContainerUser,
    ConnectAtLaunch,
    Attachments,
    DefaultDir,
    /// `VAR=secret-name …` (`secrets`, OpenSpec change `env-secrets`).
    Secrets,
}

pub const FIELDS: [Field; 14] = [
    Field::Name,
    Field::Type,
    Field::Host,
    Field::User,
    Field::Port,
    Field::Identity,
    Field::SshArgs,
    Field::Engine,
    Field::Container,
    Field::ContainerUser,
    Field::ConnectAtLaunch,
    Field::Attachments,
    Field::DefaultDir,
    Field::Secrets,
];

/// The fields edited as text, in [`Values::texts`] order.
pub const TEXT_FIELDS: [Field; 10] = [
    Field::Name,
    Field::Host,
    Field::User,
    Field::Port,
    Field::Identity,
    Field::SshArgs,
    Field::Container,
    Field::ContainerUser,
    Field::Attachments,
    Field::DefaultDir,
];

/// The fields shown as a select.
pub const SELECT_FIELDS: [Field; 2] = [Field::Type, Field::Engine];

pub const ENGINES: [&str; 2] = ["docker", "podman"];

/// What kind of endpoint a remote reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ssh,
    Container,
}

pub const KINDS: [Kind; 2] = [Kind::Ssh, Kind::Container];

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Ssh => "ssh",
            Kind::Container => "container",
        }
    }
}

impl Field {
    pub fn label(self) -> &'static str {
        match self {
            Field::Name => "Name",
            Field::Type => "Type",
            Field::Host => "Host",
            Field::User | Field::ContainerUser => "User",
            Field::Port => "Port",
            Field::Identity => "Identity file",
            Field::SshArgs => "ssh arguments",
            Field::Engine => "Engine",
            Field::Container => "Container",
            Field::ConnectAtLaunch => "Connect at launch",
            Field::Attachments => "Attachments",
            Field::DefaultDir => "Default directory",
            Field::Secrets => "Secrets",
        }
    }

    /// The note under a field, when it has one.
    pub fn description(self) -> Option<&'static str> {
        match self {
            Field::DefaultDir => Some("Blank means the home directory"),
            Field::Secrets => Some("A variable and the secret it takes its value from, kept in the secret store: every program on this remote gets them"),
            Field::Name
            | Field::Type
            | Field::Host
            | Field::User
            | Field::Port
            | Field::Identity
            | Field::SshArgs
            | Field::Engine
            | Field::Container
            | Field::ContainerUser
            | Field::ConnectAtLaunch
            | Field::Attachments => None,
        }
    }

    /// Placeholder text: what a blank field means.
    pub fn placeholder(self) -> &'static str {
        match self {
            Field::Name => "letters, digits, - _ .",
            Field::Host => "hostname or ssh config alias",
            Field::User | Field::ContainerUser => "default user",
            Field::Port => "22",
            Field::Identity => "default key",
            Field::SshArgs => "shell words, e.g. -J bastion",
            Field::Container => "name or id",
            Field::Attachments => "the remote user's cache directory",
            Field::DefaultDir => "~",
            Field::Type | Field::Engine | Field::ConnectAtLaunch | Field::Secrets => "",
        }
    }

    fn ssh_only(self) -> bool {
        matches!(self, Field::Host | Field::User | Field::Port | Field::Identity | Field::SshArgs)
    }

    fn container_only(self) -> bool {
        matches!(self, Field::Engine | Field::Container | Field::ContainerUser)
    }

    pub fn text_index(self) -> Option<usize> {
        TEXT_FIELDS.iter().position(|f| *f == self)
    }
}

/// What a remote's Secrets rows are checked against: a remote has no
/// Environment, and its variables are the remote's own, so case counts.
const SECRET_CONTEXT: RowContext<'static> = RowContext { env_vars: &[], ignore_case: false };

/// A problem with the editor's values, shown at its field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid {
    pub field: Field,
    pub why: String,
    /// The part of a Secrets row the problem is at; `None` for a field's.
    pub row: Option<(RowId, VarPart)>,
}

impl Invalid {
    fn at(field: Field, why: impl Into<String>) -> Self {
        Self { field, why: why.into(), row: None }
    }
}

/// What the editor holds; compared with the starting values to tell
/// whether there are unsaved edits.
#[derive(Clone, Debug, PartialEq)]
struct Values {
    texts: [String; TEXT_FIELDS.len()],
    /// The Secrets list (`secrets`).
    secrets: VarRows,
    kind: Kind,
    /// `docker` or `podman`.
    engine: String,
    connect_at_launch: bool,
}

impl Values {
    /// The values `remote` shows, and the fields whose words can't be
    /// written as shell words.
    fn from_remote(name: &str, remote: &Remote) -> (Self, Vec<(Field, Unquotable)>) {
        let mut texts: [String; TEXT_FIELDS.len()] = Default::default();
        let mut unquotable = Vec::new();
        let at = |field: Field| field.text_index().expect("a text field");
        texts[at(Field::Name)] = name.to_string();
        texts[at(Field::Attachments)] = remote.attachments_dir().map(str::to_owned).unwrap_or_default();
        // As written, so a relative value shows marked rather than blank.
        texts[at(Field::DefaultDir)] = remote.cwd.clone().unwrap_or_default();
        let mut engine = ENGINES[0].to_string();
        let kind = match &remote.target {
            RemoteTarget::Ssh { host, user, port, identity_file, ssh_args } => {
                texts[at(Field::Host)] = host.clone();
                texts[at(Field::User)] = user.clone().unwrap_or_default();
                texts[at(Field::Port)] = port.map(|p| p.to_string()).unwrap_or_default();
                texts[at(Field::Identity)] = identity_file.clone().unwrap_or_default();
                texts[at(Field::SshArgs)] = match join_words(ssh_args) {
                    Ok(words) => words,
                    Err(reason) => {
                        unquotable.push((Field::SshArgs, reason));
                        ssh_args.join(" ")
                    }
                };
                Kind::Ssh
            }
            RemoteTarget::Container { engine: e, container, user } => {
                engine = e.clone();
                texts[at(Field::Container)] = container.clone();
                texts[at(Field::ContainerUser)] = user.clone().unwrap_or_default();
                Kind::Container
            }
        };
        let secrets = VarRows::from_secrets(remote.secrets.map());
        (Self { texts, secrets, kind, engine, connect_at_launch: remote.connects_at_launch() }, unquotable)
    }

    fn text(&self, field: Field) -> &str {
        field.text_index().map_or("", |ix| &self.texts[ix])
    }
}

/// Why `name` can't name a remote, or `None` when it can. `others` are the
/// other remotes' names.
pub fn name_problem(name: &str, others: &[&str]) -> Option<String> {
    if name.is_empty() {
        return Some("the name can't be empty".into());
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
        return Some("use only letters, digits, - _ and .".into());
    }
    others.contains(&name).then(|| format!("a remote named {name:?} already exists"))
}

/// A rename held for the user's word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rename {
    pub from: String,
    pub to: String,
}

/// The warning shown before a rename is written: what won't carry over.
pub fn rename_warning(from: &str, to: &str) -> String {
    format!(
        "Renaming {from:?} to {to:?} changes the name its restored tabs, recent directories and remembered agent \
         options are recorded under: tabs on {from:?} won't restore after a restart, and its recent directories \
         and remembered agent options won't carry over to {to:?}. Profiles naming {from:?} are changed to {to:?}; \
         open tabs keep running."
    )
}

/// The remote editor.
#[derive(Clone, Debug)]
pub struct RemoteEditor {
    /// The saved remote's name as the editor opened it; `None` for a new
    /// remote.
    saved: Option<String>,
    /// The list selection to go back to on discard.
    return_to: Option<String>,
    initial: Values,
    values: Values,
    /// The fields whose words from the file can't be written as shell
    /// words, until edited; each blocks saving.
    unquotable: Vec<(Field, Unquotable)>,
    /// A rename waiting for the user's word.
    pending: Option<Rename>,
}

impl RemoteEditor {
    fn new(name: &str, remote: &Remote, saved: Option<String>, return_to: Option<String>) -> Self {
        let (values, unquotable) = Values::from_remote(name, remote);
        Self { saved, return_to, initial: values.clone(), values, unquotable, pending: None }
    }

    /// The saved remote's name, as the editor opened it.
    pub fn saved_name(&self) -> Option<&str> {
        self.saved.as_deref()
    }

    /// The editor's heading.
    pub fn title(&self) -> String {
        match &self.saved {
            Some(name) => format!("Edit remote {name:?}"),
            None => "New remote".to_string(),
        }
    }

    pub fn text(&self, field: Field) -> &str {
        self.values.text(field)
    }

    /// The Secrets list's rows.
    pub fn secrets(&self) -> &VarRows {
        &self.values.secrets
    }

    /// The Secrets list, to edit: an edit takes back a rename's warning,
    /// as editing a field does.
    pub fn secrets_mut(&mut self) -> &mut VarRows {
        self.pending = None;
        &mut self.values.secrets
    }

    /// The Secrets rows' checks: a remote has no Environment to clash with.
    pub fn secret_checks(&self) -> Vec<RowCheck> {
        self.values.secrets.validate(SECRET_CONTEXT)
    }

    /// What `invalid` is called in the dump: a field's label, or
    /// `Secrets N variable|value` by the row's place.
    pub fn invalid_label(&self, invalid: &Invalid) -> String {
        match invalid.row {
            None => invalid.field.label().to_string(),
            Some((id, part)) => {
                format!("{} {} {}", invalid.field.label(), self.values.secrets.place(id).unwrap_or(0), var_part_label(part))
            }
        }
    }

    /// Sets a text field. Editing a field whose words couldn't be written
    /// as shell words replaces them, so it is valid again.
    pub fn set_text(&mut self, field: Field, text: &str) {
        if let Some(ix) = field.text_index() {
            if self.values.texts[ix] != text {
                self.unquotable.retain(|(unquotable, _)| *unquotable != field);
                self.pending = None;
            }
            self.values.texts[ix] = text.to_string();
        }
    }

    pub fn kind(&self) -> Kind {
        self.values.kind
    }

    #[cfg(test)]
    pub fn engine(&self) -> &str {
        &self.values.engine
    }

    pub fn connect_at_launch(&self) -> bool {
        self.values.connect_at_launch
    }

    pub fn toggle_connect_at_launch(&mut self) {
        self.values.connect_at_launch = !self.values.connect_at_launch;
        self.pending = None;
    }

    pub fn dirty(&self) -> bool {
        self.values != self.initial
    }

    /// The fields shown: the target's fields only for its kind.
    pub fn visible_fields(&self) -> Vec<Field> {
        FIELDS
            .into_iter()
            .filter(|f| !f.ssh_only() || self.values.kind == Kind::Ssh)
            .filter(|f| !f.container_only() || self.values.kind == Kind::Container)
            .collect()
    }

    /// The options of select field `field`; none for another field.
    pub fn choice_labels(&self, field: Field) -> Vec<String> {
        match field {
            Field::Type => KINDS.iter().map(|k| k.label().to_string()).collect(),
            Field::Engine => ENGINES.iter().map(|e| e.to_string()).collect(),
            Field::Name
            | Field::Host
            | Field::User
            | Field::Port
            | Field::Identity
            | Field::SshArgs
            | Field::Container
            | Field::ContainerUser
            | Field::ConnectAtLaunch
            | Field::Attachments
            | Field::Secrets
            | Field::DefaultDir => Vec::new(),
        }
    }

    /// The option select field `field` shows, as an index into its options.
    pub fn choice_index(&self, field: Field) -> Option<usize> {
        match field {
            Field::Type => KINDS.iter().position(|k| *k == self.values.kind),
            Field::Engine => ENGINES.iter().position(|e| *e == self.values.engine),
            Field::Name
            | Field::Host
            | Field::User
            | Field::Port
            | Field::Identity
            | Field::SshArgs
            | Field::Container
            | Field::ContainerUser
            | Field::ConnectAtLaunch
            | Field::Attachments
            | Field::Secrets
            | Field::DefaultDir => None,
        }
    }

    /// Chooses option `ix` of select field `field`. An index out of range
    /// changes nothing. Like any edit, it drops a rename held for the
    /// user's word: the warning was about the fields as they were.
    pub fn choose(&mut self, field: Field, ix: usize) {
        self.pending = None;
        match field {
            Field::Type => {
                if let Some(&kind) = KINDS.get(ix) {
                    self.values.kind = kind;
                }
            }
            Field::Engine => {
                if let Some(engine) = ENGINES.get(ix) {
                    self.values.engine = engine.to_string();
                }
            }
            Field::Name
            | Field::Host
            | Field::User
            | Field::Port
            | Field::Identity
            | Field::SshArgs
            | Field::Container
            | Field::ContainerUser
            | Field::ConnectAtLaunch
            | Field::Attachments
            | Field::Secrets
            | Field::DefaultDir => {}
        }
    }

    /// The rename waiting for the user's word.
    pub fn pending(&self) -> Option<&Rename> {
        self.pending.as_ref()
    }

    /// The remote the fields describe, with its name, or each invalid
    /// field's problem. `others` are the other remotes' names. Only the
    /// chosen kind's fields are read: the other kind's values are kept in
    /// the editor, not saved.
    pub fn result(&self, others: &[&str]) -> Result<(String, Remote), Vec<Invalid>> {
        let mut errors = Vec::new();
        let text = |f: Field| self.values.text(f).trim();
        let optional = |f: Field| Some(text(f).to_string()).filter(|t| !t.is_empty());
        let name = text(Field::Name);
        if let Some(why) = name_problem(name, others) {
            errors.push(Invalid::at(Field::Name, why));
        }
        let target = match self.values.kind {
            Kind::Ssh => {
                let host = text(Field::Host);
                if host.is_empty() {
                    errors.push(Invalid::at(Field::Host, "the host can't be empty"));
                }
                let port = match optional(Field::Port) {
                    None => None,
                    Some(t) => match t.parse::<u16>() {
                        Ok(port) if port >= 1 => Some(port),
                        _ => {
                            errors.push(Invalid::at(Field::Port, "use a number from 1 to 65535"));
                            None
                        }
                    },
                };
                let ssh_args = match self.unquotable.iter().find(|(field, _)| *field == Field::SshArgs) {
                    Some((_, reason)) => {
                        errors.push(Invalid::at(Field::SshArgs, reason.to_string()));
                        Vec::new()
                    }
                    None => match split_words(self.values.text(Field::SshArgs)) {
                        Ok(words) => words,
                        Err(e) => {
                            errors.push(Invalid::at(Field::SshArgs, e));
                            Vec::new()
                        }
                    },
                };
                RemoteTarget::Ssh {
                    host: host.to_string(),
                    user: optional(Field::User),
                    port,
                    identity_file: optional(Field::Identity),
                    ssh_args,
                }
            }
            Kind::Container => {
                let container = text(Field::Container);
                if container.is_empty() {
                    errors.push(Invalid::at(Field::Container, "the container can't be empty"));
                }
                RemoteTarget::Container {
                    engine: self.values.engine.clone(),
                    container: container.to_string(),
                    user: optional(Field::ContainerUser),
                }
            }
        };
        let cwd = optional(Field::DefaultDir);
        if let Some(dir) = cwd.as_deref().filter(|dir| !is_remote_dir(dir)) {
            errors.push(Invalid::at(Field::DefaultDir, format!("{dir:?} must start with / or ~")));
        }
        for (row, check) in self.values.secrets.rows().iter().zip(self.secret_checks()) {
            for (part, why) in [(VarPart::Var, check.var), (VarPart::Value, check.value)] {
                if let Some(why) = why {
                    errors.push(Invalid { field: Field::Secrets, why, row: Some((row.id, part)) });
                }
            }
        }
        let secrets: crate::config::SecretsTable = self.values.secrets.to_secrets(SECRET_CONTEXT).map(Into::into).unwrap_or_default();
        if !errors.is_empty() {
            return Err(errors);
        }
        let remote = Remote {
            target,
            connect_at_launch: self.values.connect_at_launch,
            attachments_dir: optional(Field::Attachments),
            cwd,
            secrets,
        };
        Ok((name.to_string(), remote))
    }
}

/// What a save asks for.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant, reason = "returned and taken at once, never stored")]
pub enum SaveCheck {
    /// Write this edit now.
    Save(ConfigEdit),
    /// The name changed: the warning is shown, and `edit` is written only
    /// when the user confirms ([`RemotesState::confirm_rename`]).
    Rename { from: String, to: String, edit: ConfigEdit },
}

/// What a delete asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeleteCheck {
    /// Nothing names the remote: ask the user to confirm.
    Delete,
    /// These profiles name it: refuse.
    InUse(Vec<String>),
}

#[derive(Clone, Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "one value, the Remotes section's mode, held by the open dialog; boxing the editor adds an indirection to every field read"
)]
enum Mode {
    List,
    Editor(RemoteEditor),
    /// Asking whether to delete the selected remote.
    ConfirmDelete,
}

/// A delete the section refused because profiles name the remote. The list
/// shows it until the user does anything else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InUse {
    pub remote: String,
    /// The profiles naming it, in config order.
    pub profiles: Vec<String>,
}

impl InUse {
    /// What the refusal says: `"A8" is used by profile "A8 shell", …`.
    pub fn text(&self) -> String {
        format!("{:?} is used by {}", self.remote, self.profiles.join(", "))
    }
}

/// The Remotes section's state: the list, its selection by name, and the
/// editor or the delete question when one shows.
pub struct RemotesState {
    entries: Vec<RemoteEntry>,
    selected: Option<String>,
    mode: Mode,
    /// The delete that was just refused, until the next thing the user does.
    in_use: Option<InUse>,
    /// Why the list can't be edited (the file isn't valid TOML, or its
    /// `remotes` isn't a table).
    pub read_only: Option<String>,
}

impl RemotesState {
    /// The list read from `text` (the file at `path`).
    pub fn new(path: &Path, text: &FileText) -> Self {
        let mut state = Self { entries: Vec::new(), selected: None, mode: Mode::List, in_use: None, read_only: None };
        state.reload(path, text);
        state
    }

    /// Rereads the remotes from the file's text: a file that doesn't exist
    /// reads as one with none. The selection is kept by name, else it is
    /// the first remote.
    pub fn reload(&mut self, path: &Path, text: &FileText) {
        self.in_use = None;
        let read = config_edit::document_in(path, text).and_then(|doc| {
            let remotes = config_edit::named_remotes(&doc).map_err(|shape| shape.describe(path))?;
            Ok((remotes, config_edit::profile_remotes(&doc)))
        });
        match read {
            Ok((remotes, users)) => {
                self.read_only = None;
                self.entries = remotes
                    .into_iter()
                    .map(|(name, remote)| {
                        let used_by = users
                            .iter()
                            .filter(|(_, named)| named.as_deref() == Some(name.as_str()))
                            .map(|(profile, _)| profile.clone())
                            .collect();
                        RemoteEntry { name, remote, used_by }
                    })
                    .collect();
            }
            Err(e) => {
                self.read_only = Some(e);
                self.entries.clear();
            }
        }
        self.entries.sort_by(|a, b| a.name.cmp(&b.name));
        if self.selected_index().is_none() {
            self.selected = self.entries.first().map(|e| e.name.clone());
        }
    }

    fn names(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[cfg(test)]
    pub fn entries(&self) -> &[RemoteEntry] {
        &self.entries
    }

    pub fn selected_index(&self) -> Option<usize> {
        let selected = self.selected.as_deref()?;
        self.entries.iter().position(|e| e.name == selected)
    }

    pub fn selected_entry(&self) -> Option<&RemoteEntry> {
        self.entries.get(self.selected_index()?)
    }

    pub fn list_mode(&self) -> ListMode {
        match &self.mode {
            Mode::List => ListMode::List,
            Mode::Editor(editor) if editor.pending.is_some() => ListMode::ConfirmRename,
            Mode::Editor(_) => ListMode::Editor,
            Mode::ConfirmDelete => ListMode::ConfirmDelete,
        }
    }

    /// The list's rows, in order.
    pub fn rows(&self) -> Vec<RemoteRow> {
        let selected = self.selected_index();
        self.entries
            .iter()
            .enumerate()
            .map(|(ix, entry)| RemoteRow {
                name: entry.name.clone(),
                detail: match &entry.remote {
                    Ok(remote) => remote.target.text(),
                    Err(e) => e.clone(),
                },
                used: used_text(entry.used_by.len()),
                readable: entry.remote.is_ok(),
                selected: selected == Some(ix),
            })
            .collect()
    }

    pub fn move_selection(&mut self, forward: bool) {
        if matches!(self.mode, Mode::List) && !self.entries.is_empty() {
            let n = self.entries.len();
            let ix = self.selected_index().unwrap_or(0);
            self.select(if forward { (ix + 1) % n } else { (ix + n - 1) % n });
        }
    }

    pub fn select(&mut self, ix: usize) {
        if matches!(self.mode, Mode::List)
            && let Some(entry) = self.entries.get(ix)
        {
            self.in_use = None;
            self.selected = Some(entry.name.clone());
        }
    }

    /// Selects the remote called `name`, when there is one.
    pub fn select_name(&mut self, name: &str) {
        if matches!(self.mode, Mode::List) && self.entries.iter().any(|e| e.name == name) {
            self.in_use = None;
            self.selected = Some(name.to_string());
        }
    }

    /// The delete just refused because profiles name the remote, if the
    /// list still shows it.
    pub fn in_use(&self) -> Option<&InUse> {
        self.in_use.as_ref()
    }

    /// Home and end: the first remote, or the `last`.
    pub fn edge(&self, last: bool) -> Option<usize> {
        if self.entries.is_empty() {
            None
        } else if last {
            Some(self.entries.len() - 1)
        } else {
            Some(0)
        }
    }

    fn editable(&self) -> Result<(), String> {
        match &self.read_only {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }

    /// New: an empty SSH remote.
    pub fn start_new(&mut self) -> Result<(), String> {
        self.editable()?;
        self.in_use = None;
        let remote = Remote::new(RemoteTarget::Ssh {
            host: String::new(),
            user: None,
            port: None,
            identity_file: None,
            ssh_args: Vec::new(),
        });
        self.mode = Mode::Editor(RemoteEditor::new("", &remote, None, self.selected.clone()));
        Ok(())
    }

    /// Edit: the selected remote.
    pub fn start_edit(&mut self) -> Result<(), String> {
        self.editable()?;
        self.in_use = None;
        let entry = self.selected_entry().ok_or("no remote selected")?;
        let remote = entry.remote.as_ref().map_err(|e| format!("{:?} can't be read: {e}", entry.name))?;
        self.mode = Mode::Editor(RemoteEditor::new(&entry.name, remote, Some(entry.name.clone()), self.selected.clone()));
        Ok(())
    }

    pub fn editor(&self) -> Option<&RemoteEditor> {
        match &self.mode {
            Mode::Editor(editor) => Some(editor),
            Mode::List | Mode::ConfirmDelete => None,
        }
    }

    pub fn editor_mut(&mut self) -> Option<&mut RemoteEditor> {
        match &mut self.mode {
            Mode::Editor(editor) => Some(editor),
            Mode::List | Mode::ConfirmDelete => None,
        }
    }

    /// The editor's validation, with the other remotes' names.
    pub fn editor_result(&self) -> Option<Result<(String, Remote), Vec<Invalid>>> {
        let editor = self.editor()?;
        let others: Vec<&str> = self.names().into_iter().filter(|n| Some(*n) != editor.saved_name()).collect();
        Some(editor.result(&others))
    }

    /// The editor's name field's problem, if any.
    #[cfg(test)]
    pub fn name_error(&self) -> Option<String> {
        match self.editor_result()? {
            Ok(_) => None,
            Err(errors) => errors.into_iter().find(|i| i.field == Field::Name).map(|i| i.why),
        }
    }

    /// Save: the remote's edit, or, for a changed name, the rename held
    /// for the user's word. The editor stays open until it is written
    /// ([`Self::written`]).
    pub fn save(&mut self) -> Result<SaveCheck, String> {
        let Some(Ok((name, remote))) = self.editor_result() else {
            return Err("Fix the fields marked invalid first".into());
        };
        let Some(editor) = self.editor_mut() else { return Err("no remote is being edited".into()) };
        let original = editor.saved.clone();
        let edit = ConfigEdit::SaveRemote { original: original.clone(), name: name.clone(), remote };
        match original {
            Some(from) if from != name => {
                editor.pending = Some(Rename { from: from.clone(), to: name.clone() });
                Ok(SaveCheck::Rename { from, to: name, edit })
            }
            Some(_) | None => Ok(SaveCheck::Save(edit)),
        }
    }

    /// The held rename was confirmed: the edit to write.
    pub fn confirm_rename(&mut self) -> Result<Step, String> {
        let pending = self.editor().and_then(|e| e.pending.clone()).ok_or("no rename is waiting")?;
        let Some(Ok((name, remote))) = self.editor_result() else {
            return Err("Fix the fields marked invalid first".into());
        };
        // An edit drops the held rename ([`RemoteEditor::set_text`]), so the
        // name is the one the warning showed; if it isn't, nothing is
        // written under a name nobody was warned about.
        if name != pending.to {
            if let Some(editor) = self.editor_mut() {
                editor.pending = None;
            }
            return Err("The name changed after the warning: save again".into());
        }
        Ok(Step::Write(ConfigEdit::SaveRemote { original: Some(pending.from), name, remote }))
    }

    /// The held rename was cancelled: nothing is written, and the editor
    /// keeps the new name, unsaved.
    pub fn cancel_rename(&mut self) {
        if let Some(editor) = self.editor_mut() {
            editor.pending = None;
        }
    }

    /// Discard: back to the list as it was.
    pub fn discard(&mut self) {
        if let Mode::Editor(editor) = &self.mode {
            self.selected = editor.return_to.clone();
        }
        self.mode = Mode::List;
        if self.selected_index().is_none() {
            self.selected = self.entries.first().map(|e| e.name.clone());
        }
    }

    /// Escape: nothing in the list (but the refusal it shows),
    /// discards in the editor (cancelling a held rename first), keeps the remote when asked about deleting it.
    pub fn cancel(&mut self) -> Step {
        // The refusal the list shows goes first.
        if matches!(self.mode, Mode::List) && self.in_use.take().is_some() {
            return Step::Nothing;
        }
        match &self.mode {
            Mode::List => Step::Nothing,
            Mode::Editor(editor) if editor.pending.is_some() => {
                self.cancel_rename();
                Step::Nothing
            }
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

    /// What deleting the selected remote asks for.
    pub fn delete(&self) -> DeleteCheck {
        match self.selected_entry() {
            Some(entry) if !entry.used_by.is_empty() => DeleteCheck::InUse(entry.used_by.clone()),
            Some(_) | None => DeleteCheck::Delete,
        }
    }

    /// Delete: asks for confirmation, or, when profiles name the remote,
    /// refuses and keeps who names it ([`Self::in_use`]) for the list to show.
    pub fn request_delete(&mut self) -> Result<(), String> {
        self.editable()?;
        self.in_use = None;
        let remote = self.selected_entry().map(|e| e.name.clone()).ok_or("no remote selected")?;
        match self.delete() {
            DeleteCheck::Delete => {
                self.mode = Mode::ConfirmDelete;
            }
            DeleteCheck::InUse(profiles) => self.in_use = Some(InUse { remote, profiles }),
        }
        Ok(())
    }

    /// The confirmation question.
    pub fn delete_question(&self) -> String {
        format!("Delete remote {:?}?", self.selected_entry().map(|e| e.name.as_str()).unwrap_or(""))
    }

    /// Delete, confirmed: back to the list, deleting the selected remote.
    pub fn delete_selected(&mut self) -> Result<Step, String> {
        self.mode = Mode::List;
        let name = self.selected_entry().map(|e| e.name.clone()).ok_or("no remote selected")?;
        Ok(Step::Write(ConfigEdit::DeleteRemote { name }))
    }

    /// The edit this section asked for was written, and the file now reads
    /// `text`: back to the list, with the saved remote selected.
    pub fn written(&mut self, edit: &ConfigEdit, path: &Path, text: &FileText) {
        match edit {
            ConfigEdit::SaveRemote { name, .. } => {
                self.mode = Mode::List;
                self.reload(path, text);
                self.select_name(name);
            }
            ConfigEdit::DeleteRemote { .. } => {
                self.mode = Mode::List;
                self.selected = None;
                self.reload(path, text);
            }
            ConfigEdit::SetGlobalTheme { .. }
            | ConfigEdit::SaveTheme { .. }
            | ConfigEdit::DeleteTheme { .. }
            | ConfigEdit::SaveProfile { .. }
            | ConfigEdit::DeleteProfile { .. }
            | ConfigEdit::MoveProfile { .. }
            | ConfigEdit::SetFonts(_)
            | ConfigEdit::SetClipboard(_)
            | ConfigEdit::SetGlobalSecret { .. }
            | ConfigEdit::AddRule { .. } => {}
        }
    }

    /// Whether button `b` can be pressed (and focused) in this section.
    pub fn enabled(&self, b: Btn) -> bool {
        let editable = self.read_only.is_none();
        let readable = self.selected_entry().is_some_and(|e| e.remote.is_ok());
        match b {
            Btn::New => editable,
            Btn::Edit => editable && readable,
            Btn::Delete => editable && self.selected_entry().is_some(),
            Btn::Save => matches!(self.editor_result(), Some(Ok(_))),
            Btn::Rename => self.editor().is_some_and(|e| e.pending.is_some()),
            Btn::Duplicate
            | Btn::Up
            | Btn::Down
            | Btn::Cancel
            | Btn::Apply
            | Btn::Keep
            | Btn::ConfirmDelete
            | Btn::Clear
            | Btn::Discard => true,
        }
    }

    /// Whether the editor has unsaved edits.
    pub fn dirty(&self) -> bool {
        self.editor().is_some_and(|e| e.dirty())
    }

    /// Debug description for `--dump-screen-after`. `field` names the
    /// focused control, reported as the editor's `field=`.
    pub fn describe(&self, error: &Option<String>, field: &str) -> String {
        let section = "Remotes";
        match &self.mode {
            Mode::List => format!(
                "--- settings section={section} mode=list selected={:?} remotes={:?} in_use={:?} refused={:?} error={:?}\n",
                self.selected_entry().map(|e| e.name.as_str()).unwrap_or(""),
                self.names(),
                self.entries.iter().filter(|e| !e.used_by.is_empty()).map(|e| e.name.as_str()).collect::<Vec<_>>(),
                self.in_use.as_ref().map(InUse::text),
                error
            ),
            Mode::Editor(editor) => {
                let invalid = match self.editor_result() {
                    Some(Err(errors)) => errors.iter().map(|i| editor.invalid_label(i)).collect::<Vec<_>>(),
                    Some(Ok(_)) | None => Vec::new(),
                };
                let (mode, rename) = match editor.pending() {
                    Some(rename) => ("confirm-rename", format!("{}->{}", rename.from, rename.to)),
                    None => ("editor", "-".to_string()),
                };
                format!(
                    "--- settings section={section} mode={mode} name={:?} field={:?} type={} connect_at_launch={} rename={:?} invalid={:?} can_save={} error={:?} secrets=[{}]\n",
                    editor.text(Field::Name),
                    field,
                    editor.kind().label(),
                    editor.connect_at_launch(),
                    rename,
                    invalid,
                    invalid.is_empty(),
                    error,
                    editor.secrets().describe(SECRET_CONTEXT)
                )
            }
            Mode::ConfirmDelete => format!(
                "--- settings section={section} mode=confirm-delete remote={:?}\n",
                self.selected_entry().map(|e| e.name.as_str()).unwrap_or("")
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    const CONFIG: &str = r#"# test config
[[profiles]]
name = "Shell"

[[profiles]]
name = "A8 shell"
remote = "A8"

[[profiles]]
name = "Claude on A8"
type = "agent"
command = "claude-acp"
remote = "A8"

# the lab box
[remotes.box]
type = "container"
container = "devbox"
engine = "podman"

[remotes.A8]
type = "ssh"
host = "A8"
user = "ubuntu"
port = 2222
"#;

    fn path() -> &'static Path {
        Path::new("/c/config.toml")
    }

    /// The config file as text: the state reads it, and each edit the state
    /// asks for is written to it as the view writes it, then reported back.
    struct Fixture {
        text: String,
    }

    impl Fixture {
        fn new(text: &str) -> Self {
            Self { text: text.to_string() }
        }

        fn read(&self) -> FileText {
            Ok(Some(self.text.clone()))
        }

        fn state(&self) -> RemotesState {
            RemotesState::new(path(), &self.read())
        }

        fn config(&self) -> Config {
            Config::parse(&self.text).unwrap().config
        }

        /// Writes `step`'s edit, if it has one, and reports it.
        fn take(&mut self, state: &mut RemotesState, step: Result<Step, String>) -> Result<bool, String> {
            match step? {
                Step::Nothing => Ok(false),
                Step::Write(edit) => self.write(state, &edit).map(|()| true),
            }
        }

        fn write(&mut self, state: &mut RemotesState, edit: &ConfigEdit) -> Result<(), String> {
            let (text, _) = config_edit::edited(Some(&self.text), |doc| edit.apply(doc))?;
            self.text = text;
            state.written(edit, path(), &self.read());
            Ok(())
        }

        /// Save, writing the edit when the check gives one at once.
        fn save(&mut self, state: &mut RemotesState) -> Result<SaveCheck, String> {
            let check = state.save()?;
            if let SaveCheck::Save(edit) = &check {
                self.write(state, edit)?;
            }
            Ok(check)
        }
    }

    fn names(state: &RemotesState) -> Vec<&str> {
        state.entries().iter().map(|e| e.name.as_str()).collect()
    }

    fn edit<'a>(state: &'a mut RemotesState, name: &str) -> &'a mut RemoteEditor {
        state.select_name(name);
        state.start_edit().unwrap();
        state.editor_mut().unwrap()
    }

    fn invalid(state: &RemotesState) -> Vec<Field> {
        match state.editor_result().unwrap() {
            Ok(_) => Vec::new(),
            Err(errors) => errors.into_iter().map(|i| i.field).collect(),
        }
    }

    #[test]
    fn the_list_has_each_remote_in_name_order_with_its_target_and_users() {
        let state = Fixture::new(CONFIG).state();
        assert_eq!(names(&state), ["A8", "box"]);
        let rows: Vec<(String, String, String)> = state.rows().into_iter().map(|r| (r.name, r.detail, r.used)).collect();
        assert_eq!(
            rows,
            [
                ("A8".to_string(), "ssh:A8".to_string(), "used by 2 profiles".to_string()),
                ("box".to_string(), "container:devbox".to_string(), String::new()),
            ]
        );
        assert_eq!(state.selected_index(), Some(0));
        assert_eq!(state.entries()[0].used_by, ["profile \"A8 shell\"", "profile \"Claude on A8\""]);
        assert_eq!(used_text(1), "used by 1 profile");
    }

    /// A bad remote is listed with its error and can't be edited; an error
    /// elsewhere in the file doesn't hide the others.
    #[test]
    fn an_unreadable_remote_is_listed_with_its_error_and_the_rest_still_read() {
        let f = Fixture::new("[remotes.bad]\ntype = \"carrier-pigeon\"\n[remotes.good]\ntype = \"ssh\"\nhost = \"h\"\n[theme.nope]\nx = 1\n[[profiles]]\nname = 3\n");
        let mut state = f.state();
        assert_eq!(names(&state), ["bad", "good"]);
        let rows = state.rows();
        assert!(!rows[0].readable && rows[1].readable);
        state.select_name("bad");
        assert!(state.start_edit().unwrap_err().contains("can't be read"));
        assert!(!state.enabled(Btn::Edit));
        state.select_name("good");
        assert!(state.enabled(Btn::Edit));
    }

    #[test]
    fn no_remotes_is_an_empty_list_that_offers_new() {
        for text in ["", "[[profiles]]\nname = \"Shell\"\n"] {
            let mut state = Fixture::new(text).state();
            assert!(state.entries().is_empty() && state.rows().is_empty());
            assert!(state.enabled(Btn::New) && !state.enabled(Btn::Edit) && !state.enabled(Btn::Delete));
            assert!(state.start_new().is_ok());
        }
        let missing = RemotesState::new(path(), &Ok(None));
        assert!(missing.entries().is_empty() && missing.read_only.is_none());
    }

    #[test]
    fn a_file_that_cant_be_read_makes_the_list_read_only() {
        let mut state = RemotesState::new(path(), &Ok(Some("not [toml".to_string())));
        assert!(state.read_only.is_some() && state.entries().is_empty());
        assert!(state.start_new().is_err() && !state.enabled(Btn::New));
        let state = RemotesState::new(path(), &Ok(Some("remotes = 3\n".to_string())));
        assert!(state.read_only.is_some());
    }

    #[test]
    fn a_new_ssh_remote_is_written_as_typed() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        state.start_new().unwrap();
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::Name, "lab");
        editor.set_text(Field::Host, "A8");
        editor.set_text(Field::User, "ubuntu");
        assert_eq!(f.save(&mut state).map(|c| matches!(c, SaveCheck::Save(_))), Ok(true));
        let config = f.config();
        let lab = config.remotes.get("lab").expect("the remote");
        assert_eq!(
            lab.target,
            RemoteTarget::Ssh { host: "A8".into(), user: Some("ubuntu".into()), port: None, identity_file: None, ssh_args: Vec::new() }
        );
        assert!(!f.text.contains("connect_at_launch") && !f.text.contains("attachments_dir"), "{}", f.text);
        assert_eq!(state.list_mode(), ListMode::List);
        assert_eq!(state.selected_entry().map(|e| e.name.as_str()), Some("lab"));
    }

    #[test]
    fn a_container_remote_with_the_switch_and_attachments_is_written() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        state.start_new().unwrap();
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::Name, "pod");
        editor.choose(Field::Type, 1);
        assert_eq!(editor.kind(), Kind::Container);
        assert!(editor.visible_fields().contains(&Field::Container) && !editor.visible_fields().contains(&Field::Host));
        editor.choose(Field::Engine, 1);
        editor.set_text(Field::Container, "my-box");
        editor.toggle_connect_at_launch();
        editor.set_text(Field::Attachments, "/data/brindle");
        f.save(&mut state).unwrap();
        let pod = f.config().remotes.get("pod").cloned().unwrap();
        assert_eq!(pod.target, RemoteTarget::Container { engine: "podman".into(), container: "my-box".into(), user: None });
        assert!(pod.connects_at_launch());
        assert_eq!(pod.attachments_dir(), Some("/data/brindle"));
    }

    /// `remotes-default-directory` 3.1: blank is `~` and writes no key, a
    /// relative value is marked and blocks saving, and a set one is written.
    #[test]
    fn the_default_directory_is_blank_for_home_and_must_be_absolute_or_home_led() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        let editor = edit(&mut state, "A8");
        assert_eq!(editor.text(Field::DefaultDir), "", "blank means the home directory");
        assert!(editor.visible_fields().contains(&Field::DefaultDir));
        assert_eq!(Field::DefaultDir.label(), "Default directory");
        assert_eq!(Field::DefaultDir.description(), Some("Blank means the home directory"));
        editor.set_text(Field::DefaultDir, "src");
        let errors = editor.result(&[]).unwrap_err();
        assert_eq!(errors.iter().map(|e| e.field).collect::<Vec<_>>(), [Field::DefaultDir]);
        assert!(errors[0].why.contains("must start with / or ~"), "{}", errors[0].why);
        assert!(f.save(&mut state).is_err(), "Save is unavailable");
        assert!(!f.text.contains("cwd"), "{}", f.text);
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::DefaultDir, "/srv/app");
        assert!(f.save(&mut state).is_ok());
        assert_eq!(f.config().remotes.get("A8").and_then(Remote::default_dir), Some("/srv/app"));
        assert!(f.text.contains("cwd = \"/srv/app\""), "{}", f.text);
        // Reopened it shows what was saved, and clearing it removes the key.
        let editor = edit(&mut state, "A8");
        assert_eq!(editor.text(Field::DefaultDir), "/srv/app");
        editor.set_text(Field::DefaultDir, "  ");
        assert!(f.save(&mut state).is_ok());
        assert!(!f.text.contains("cwd"), "{}", f.text);
        assert_eq!(f.config().remotes.get("A8").and_then(Remote::default_dir), None);
    }

    #[test]
    fn opening_a_remote_shows_what_it_has_and_a_clean_editor_isnt_dirty() {
        let f = Fixture::new(CONFIG);
        let mut state = f.state();
        let editor = edit(&mut state, "A8");
        assert_eq!((editor.text(Field::Host), editor.text(Field::User), editor.text(Field::Port)), ("A8", "ubuntu", "2222"));
        assert_eq!(editor.kind(), Kind::Ssh);
        assert!(!editor.dirty());
        editor.set_text(Field::Port, "22");
        assert!(editor.dirty());
        editor.set_text(Field::Port, "2222");
        assert!(!editor.dirty());
        state.discard();
        let editor = edit(&mut state, "box");
        assert_eq!((editor.kind(), editor.engine(), editor.text(Field::Container)), (Kind::Container, "podman", "devbox"));
    }

    #[test]
    fn a_blank_host_a_bad_port_a_taken_name_and_a_space_each_block_saving() {
        let f = Fixture::new(CONFIG);
        let mut state = f.state();
        state.start_new().unwrap();
        // A blank name and host.
        assert_eq!(invalid(&state), [Field::Name, Field::Host]);
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::Name, "A8");
        editor.set_text(Field::Host, "h");
        assert_eq!(invalid(&state), [Field::Name]);
        assert_eq!(state.name_error().as_deref(), Some("a remote named \"A8\" already exists"));
        assert!(!state.enabled(Btn::Save));
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::Name, "my lab");
        assert_eq!(state.name_error().as_deref(), Some("use only letters, digits, - _ and ."));
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::Name, "my-lab_1.x");
        assert!(invalid(&state).is_empty() && state.enabled(Btn::Save));
        for port in ["70000", "0", "x"] {
            state.editor_mut().unwrap().set_text(Field::Port, port);
            assert_eq!(invalid(&state), [Field::Port], "{port}");
        }
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::Port, "");
        editor.set_text(Field::SshArgs, "-J 'unclosed");
        assert_eq!(invalid(&state), [Field::SshArgs]);
        assert!(state.save().is_err());
        let editor = state.editor_mut().unwrap();
        editor.set_text(Field::SshArgs, "-J bastion");
        editor.choose(Field::Type, 1);
        assert_eq!(invalid(&state), [Field::Container], "the other kind's values are not read");
    }

    /// Opening a remote and saving it unchanged is no warning and no change
    /// in the file's text; keeping the name while changing the host plans a
    /// plain save.
    #[test]
    fn saving_with_the_same_name_plans_a_save_with_no_warning() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        let editor = edit(&mut state, "A8");
        editor.set_text(Field::Host, "B9");
        let before = f.text.clone();
        let check = f.save(&mut state).unwrap();
        let SaveCheck::Save(ConfigEdit::SaveRemote { original, name, .. }) = check else { panic!("{check:?}") };
        assert_eq!((original.as_deref(), name.as_str()), (Some("A8"), "A8"));
        assert_ne!(f.text, before);
        assert!(f.text.contains("# the lab box") && f.text.contains("host = \"B9\""), "{}", f.text);
        assert_eq!(state.list_mode(), ListMode::List);
    }

    /// A changed name is held: no write until Rename; Cancel keeps the
    /// editor with the new name, unsaved; Rename writes the table and
    /// rewrites the profiles in one write.
    #[test]
    fn a_rename_is_held_for_a_warning_and_written_only_when_confirmed() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        let editor = edit(&mut state, "A8");
        editor.set_text(Field::Name, "lab");
        let before = f.text.clone();
        let check = f.save(&mut state).unwrap();
        let SaveCheck::Rename { from, to, edit: planned } = check else { panic!("{check:?}") };
        assert_eq!((from.as_str(), to.as_str()), ("A8", "lab"));
        assert!(matches!(planned, ConfigEdit::SaveRemote { .. }));
        assert_eq!(f.text, before, "nothing is written before the word");
        assert_eq!(state.list_mode(), ListMode::ConfirmRename);
        assert!(state.enabled(Btn::Rename));
        let line = state.describe(&None, "");
        assert!(line.contains("mode=confirm-rename") && line.contains("rename=\"A8->lab\""), "{line}");

        // Cancel: nothing written, the editor still holds the new name.
        assert_eq!(state.cancel(), Step::Nothing);
        assert_eq!(state.list_mode(), ListMode::Editor);
        assert_eq!(state.editor().unwrap().text(Field::Name), "lab");
        assert!(state.dirty());
        assert_eq!(f.text, before);

        // Save again, then confirm.
        f.save(&mut state).unwrap();
        let step = state.confirm_rename();
        assert_eq!(f.take(&mut state, step), Ok(true));
        let config = f.config();
        assert!(config.remotes.contains_key("lab") && !config.remotes.contains_key("A8"));
        let named: Vec<_> = config.profiles.iter().map(|p| p.remote.clone()).collect();
        assert_eq!(
            named,
            [None, Some(crate::config::RemoteRef::Named("lab".into())), Some(crate::config::RemoteRef::Named("lab".into()))]
        );
        assert_eq!(state.selected_entry().map(|e| e.name.as_str()), Some("lab"));
        assert!(f.text.contains("# the lab box"), "comments stay: {}", f.text);
    }

    /// The fields stay editable while a rename is held, so an edit drops the
    /// hold: the warning was about the fields as they were, and Rename
    /// writes nothing under a name nobody was warned about (no panic in a
    /// debug build, no silent write in a release one).
    #[test]
    fn an_edit_during_the_rename_warning_drops_it_and_writes_nothing() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        edit(&mut state, "A8").set_text(Field::Name, "lab");
        let before = f.text.clone();
        f.save(&mut state).unwrap();
        assert_eq!(state.list_mode(), ListMode::ConfirmRename);

        state.editor_mut().unwrap().set_text(Field::Name, "lab2");
        assert_eq!(state.list_mode(), ListMode::Editor, "the warning was about \"lab\"");
        assert_eq!(state.confirm_rename(), Err("no rename is waiting".to_string()));
        assert_eq!(f.text, before, "nothing written");

        // The same for a field other than the name, and for a switch.
        for edit_it in [
            (|e: &mut RemoteEditor| e.set_text(Field::Host, "elsewhere")) as fn(&mut RemoteEditor),
            |e| e.toggle_connect_at_launch(),
        ] {
            f.save(&mut state).unwrap();
            assert_eq!(state.list_mode(), ListMode::ConfirmRename);
            edit_it(state.editor_mut().unwrap());
            assert_eq!(state.list_mode(), ListMode::Editor);
        }
        // Saving again warns about the name now in the field.
        let check = f.save(&mut state).unwrap();
        let SaveCheck::Rename { to, .. } = check else { panic!("{check:?}") };
        assert_eq!(to, "lab2");
    }

    #[test]
    fn the_rename_warning_names_what_wont_carry_over() {
        let text = rename_warning("A8", "lab");
        for part in ["tabs on \"A8\" won't restore after a restart", "recent directories", "remembered agent options", "Profiles naming \"A8\" are changed to \"lab\""] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }

    #[test]
    fn deleting_an_unused_remote_asks_and_one_in_use_names_its_profiles() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        state.select_name("A8");
        assert_eq!(state.delete(), DeleteCheck::InUse(vec!["profile \"A8 shell\"".into(), "profile \"Claude on A8\"".into()]));
        state.request_delete().unwrap();
        let refused = state.in_use().expect("the refusal").clone();
        assert_eq!(refused.profiles, ["profile \"A8 shell\"", "profile \"Claude on A8\""]);
        assert_eq!(refused.text(), "\"A8\" is used by profile \"A8 shell\", profile \"Claude on A8\"");
        assert_eq!(state.list_mode(), ListMode::List, "no edit and no question");
        assert!(state.describe(&None, "").contains("refused=Some(\"\\\"A8\\\" is used by profile"), "the dump says so");
        // The refusal stays until the user does something else: Esc takes it
        // away first, and so does moving the selection. Escape never closes.
        assert_eq!(state.cancel(), Step::Nothing);
        assert_eq!(state.in_use(), None);
        assert_eq!(state.cancel(), Step::Nothing);
        state.request_delete().unwrap();
        state.select_name("box");
        assert_eq!(state.in_use(), None, "another remote is selected");
        state.select_name("A8");
        state.request_delete().unwrap();
        state.reload(path(), &f.read());
        assert_eq!(state.in_use(), None, "the file was read again");
        state.select_name("box");
        assert_eq!(state.delete(), DeleteCheck::Delete);
        state.request_delete().unwrap();
        assert_eq!(state.list_mode(), ListMode::ConfirmDelete);
        assert_eq!(state.delete_question(), "Delete remote \"box\"?");
        assert_eq!(state.cancel(), Step::Nothing);
        assert_eq!(state.list_mode(), ListMode::List);
        state.request_delete().unwrap();
        let step = state.delete_selected();
        assert_eq!(f.take(&mut state, step), Ok(true));
        assert_eq!(names(&state), ["A8"]);
        assert!(!f.config().remotes.contains_key("box"));
        assert_eq!(state.selected_entry().map(|e| e.name.as_str()), Some("A8"));
    }

    #[test]
    fn the_dump_lines_for_the_list_and_the_editor() {
        let f = Fixture::new(CONFIG);
        let mut state = f.state();
        let line = state.describe(&None, "");
        assert_eq!(
            line,
            "--- settings section=Remotes mode=list selected=\"A8\" remotes=[\"A8\", \"box\"] in_use=[\"A8\"] refused=None error=None\n"
        );
        edit(&mut state, "box");
        let line = state.describe(&None, "Name");
        assert!(
            line.starts_with("--- settings section=Remotes mode=editor name=\"box\" field=\"Name\" type=container connect_at_launch=false rename=\"-\" invalid=[] can_save=true"),
            "{line}"
        );
        state.editor_mut().unwrap().set_text(Field::Container, "");
        let line = state.describe(&Some("e".into()), "");
        assert!(line.contains("invalid=[\"Container\"] can_save=false error=Some(\"e\")"), "{line}");
        state.discard();
        state.request_delete().unwrap();
        assert_eq!(state.describe(&None, ""), "--- settings section=Remotes mode=confirm-delete remote=\"box\"\n");
    }

    #[test]
    fn the_selection_follows_a_remote_by_name_across_a_reload() {
        let mut f = Fixture::new(CONFIG);
        let mut state = f.state();
        state.select_name("box");
        f.text.push_str("[remotes.aaa]\ntype = \"ssh\"\nhost = \"x\"\n");
        state.reload(path(), &f.read());
        assert_eq!(names(&state), ["A8", "aaa", "box"]);
        assert_eq!(state.selected_entry().map(|e| e.name.as_str()), Some("box"));
        state.move_selection(true);
        assert_eq!(state.selected_index(), Some(0), "wraps");
        assert_eq!(state.edge(true), Some(2));
    }
}
