//! The settings dialog's Secrets section, the model half (OpenSpec change
//! `env-secrets`, decisions 1 and 2 of the settings-dialog delta): the
//! secrets in the store and the names the config maps, as the rows of one
//! list, what each button may do, the "Global mappings" field, and which
//! dialog is open. The view ([`super::secrets`]) gathers the store's
//! names off the UI thread and the config's text, and applies what this
//! decides (`fcis R1`).
//!
//! No secret value is ever in it: a value lives in the form's masked input
//! until it is written to the store, and nowhere else.
//!
//! The mappings of a profile or a remote are edited in their editors
//! ([`parse_mappings`] is the field both use).

use std::collections::BTreeSet;
use std::path::Path;

use super::{Btn, Step};
use crate::config::SecretsTable;
use crate::config_edit::{self, ConfigEdit, FileText};
use crate::secrets::lock::{Held, LockState, Unavailable};
use crate::secrets::names::{EnvVar, GlobalSecret, NOT_A_VARIABLE, SecretMap, SecretName, SecretValue};
use crate::secrets::notices::unavailable_reason;
use crate::secrets::store::StoreError;

// ---- the mappings field -----------------------------------------------------

/// The mappings `text` writes as `VAR=secret-name …` (shell words, as the
/// Environment field is written), or why it isn't: the first entry that is
/// no mapping, a variable named twice.
pub fn parse_mappings(text: &str) -> Result<SecretMap, String> {
    let words = shlex::split(text).ok_or_else(|| "not valid shell words (an unclosed quote?)".to_string())?;
    let mut pairs: Vec<(EnvVar, SecretName)> = Vec::new();
    for word in words {
        let Some((var, name)) = word.split_once('=') else {
            return Err(format!("{word:?} has no `=`: write VAR=secret-name"));
        };
        let var = EnvVar::parse(var).map_err(|problem| format!("{var:?}: {problem}"))?;
        let name = SecretName::parse(name).map_err(|problem| format!("{name:?}: {problem}"))?;
        if pairs.iter().any(|(seen, _)| *seen == var) {
            return Err(format!("`{var}` is mapped twice"));
        }
        pairs.push((var, name));
    }
    Ok(SecretMap::of(pairs))
}

/// `map` as the field shows it: `VAR=secret-name …`, a variable quoted
/// when it needs it.
pub fn show_mappings(map: &SecretMap) -> String {
    let word = |var: &EnvVar, name: &SecretName| {
        let var = shlex::try_quote(var.as_str()).map_or_else(|_| var.to_string(), |quoted| quoted.into_owned());
        format!("{var}={name}")
    };
    map.iter().map(|(var, name)| word(var, name)).collect::<Vec<_>>().join(" ")
}

/// The `secrets` table the Secrets field of a profile or remote editor writes:
/// its text parsed, with no variable that `env` (the Environment field's
/// variables, none for a remote) also sets: one scope names a variable's
/// source once.
pub fn secrets_field<'e>(text: &str, env: impl IntoIterator<Item = &'e str>, ignore_case: bool) -> Result<SecretsTable, String> {
    let map = parse_mappings(text)?;
    let clash: Vec<String> = clashes(&map, env, ignore_case).iter().map(|var| var.to_string()).collect();
    match clash.as_slice() {
        [] => Ok(map.into()),
        [one] => Err(format!("{one} is also set in Environment: a variable has one source")),
        several => Err(format!("{} are also set in Environment: a variable has one source", several.join(", "))),
    }
}

/// The variables of `map` that `env` also sets: a variable can't come
/// from both a plain value and a secret in one scope. With `ignore_case`
/// (this machine's variables on Windows) `key` and `KEY` are one.
pub fn clashes<'m, 'e>(map: &'m SecretMap, env: impl IntoIterator<Item = &'e str>, ignore_case: bool) -> Vec<&'m EnvVar> {
    let env: Vec<&str> = env.into_iter().collect();
    let same = |a: &str, b: &str| if ignore_case { a.eq_ignore_ascii_case(b) } else { a == b };
    map.iter().map(|(var, _)| var).filter(|var| env.iter().any(|key| same(key, var.as_str()))).collect()
}

// ---- the Set and Replace form -----------------------------------------------

/// What is wrong with a form's fields, as each field's error says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormProblem {
    pub name: Option<String>,
    pub value: Option<String>,
}

/// What the Set or Replace form saves: the secret's name (`fixed` for
/// Replace, whose name field is not typed) and its value, or what is wrong
/// with the fields. An empty value is refused: it would store a secret
/// that sets a variable to nothing.
pub fn submission(fixed: Option<&SecretName>, name: &str, value: &str) -> Result<(SecretName, SecretValue), FormProblem> {
    let name = match fixed {
        Some(name) => Ok(name.clone()),
        None => SecretName::parse(name.trim()).map_err(|problem| problem.to_string()),
    };
    let value_problem = value.is_empty().then(|| "Type the secret's value".to_string());
    match (name, value_problem) {
        (Ok(name), None) => Ok((name, SecretValue::new(value.to_string()))),
        (name, value) => Err(FormProblem { name: name.err(), value }),
    }
}

// ---- where a name is mapped -------------------------------------------------

/// Whose `secrets` table a mapping is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Global,
    Remote(String),
    Profile(String),
}

/// One mapping of a secret: the scope and the variable it fills.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    pub scope: Scope,
    pub var: String,
}

impl Use {
    /// `global`, `remote NAME VAR` or `profile NAME VAR`.
    pub fn text(&self) -> String {
        match &self.scope {
            Scope::Global => "global".to_string(),
            Scope::Remote(name) => format!("remote {name} {}", self.var),
            Scope::Profile(name) => format!("profile {name} {}", self.var),
        }
    }
}

/// The config's uses of secrets: the global list, each remote's mappings
/// and each profile's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mappings {
    global: Vec<SecretName>,
    remotes: Vec<(String, SecretMap)>,
    profiles: Vec<(String, SecretMap)>,
}

impl Mappings {
    /// The mappings in the config file at `path`, read as `text`, or why
    /// they can't be read. Each remote and profile is read on its own, so
    /// one that can't be read hides only its own.
    pub fn read(path: &Path, text: &FileText) -> Result<Self, String> {
        let doc = config_edit::document_in(path, text)?;
        let global = config_edit::global_secrets(&doc)?.list().iter().map(|global| global.name().clone()).collect();
        let remotes = config_edit::named_remotes(&doc)
            .map_err(|shape| shape.describe(path))?
            .into_iter()
            .filter_map(|(name, remote)| Some((name, remote.ok()?.secrets.map().clone())))
            .collect();
        let profiles = config_edit::profiles(&doc)
            .map_err(|shape| shape.describe(path))?
            .into_iter()
            .filter_map(|(_, profile)| profile.ok().map(|profile| (profile.name.clone(), profile.secrets.map().clone())))
            .collect();
        Ok(Self { global, remotes, profiles })
    }

    /// Whether `name` is a global secret.
    pub fn is_global(&self, name: &SecretName) -> bool {
        self.global.contains(name)
    }

    /// Every use of `name`: global, then each remote's mappings, then each
    /// profile's, in the file's order.
    pub fn uses(&self, name: &SecretName) -> Vec<Use> {
        let of = |scope: Scope, map: &SecretMap| -> Vec<Use> {
            map.iter()
                .filter(|(_, mapped)| *mapped == name)
                .map(|(var, _)| Use { scope: scope.clone(), var: var.to_string() })
                .collect()
        };
        let mut uses: Vec<Use> =
            self.is_global(name).then(|| Use { scope: Scope::Global, var: name.to_string() }).into_iter().collect();
        for (remote, map) in &self.remotes {
            uses.extend(of(Scope::Remote(remote.clone()), map));
        }
        for (profile, map) in &self.profiles {
            uses.extend(of(Scope::Profile(profile.clone()), map));
        }
        uses
    }

    /// Every name the config lists as global or any scope maps.
    pub fn names(&self) -> BTreeSet<SecretName> {
        let remotes = self.remotes.iter().map(|(_, map)| map);
        let profiles = self.profiles.iter().map(|(_, map)| map);
        let mapped = remotes.chain(profiles).flat_map(|map| map.iter().map(|(_, name)| name.clone()));
        self.global.iter().cloned().chain(mapped).collect()
    }
}

// ---- the store, as the section knows it -------------------------------------

/// What the section knows of the store.
#[derive(Clone, Debug, PartialEq)]
pub enum StoreView {
    /// The names are being read.
    Reading,
    /// The store's names, sorted, while it is open.
    Listed(Vec<SecretName>),
    /// Locked: the store's names, read without an unlock. While it holds
    /// any, Set, Replace and Delete wait for the Unlock it offers; while it
    /// holds none, Set's Save asks for the unlock itself.
    Locked(Vec<SecretName>),
    /// Locked, and not listed: where listing a locked store could prompt
    /// (Linux), it isn't searched (review S5). Whether it holds a Brindle
    /// secret is the lock's ([`Held`], from the saved flag or the config):
    /// with one, writes wait for the Unlock it offers; with none, or not
    /// known, Set's Save asks for the unlock itself.
    Unlisted(Held),
    /// The unlock prompt shows, or the store is checked for an Unlock.
    Unlocking,
    /// There is no store: the reason, and nothing to set.
    Unavailable(Unavailable),
    /// The names couldn't be read.
    Failed(String),
}

/// Which lock a listing of the store is for: names read while it is open,
/// or while it is locked (which reads them without an unlock).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListFor {
    Open,
    Locked,
}

/// What the section does when the lock's state changes.
#[derive(Clone, Debug, PartialEq)]
pub enum StoreSync {
    /// Show this, dropping any listing under way.
    Show(StoreView),
    /// Not listed for this lock yet: show [`StoreView::Reading`] and list
    /// the store.
    List(ListFor),
    /// Listed for this lock, or a listing for it under way: as it is.
    Keep,
}

/// What the section does with the lock's `state`, given what it `shown`
/// and which listing is under way.
pub fn store_sync(state: &LockState, shown: &StoreView, listing: Option<ListFor>) -> StoreSync {
    let list = |wanted: ListFor, listed: bool| {
        if listed || listing == Some(wanted) { StoreSync::Keep } else { StoreSync::List(wanted) }
    };
    match state {
        // Not listed while locked: as the lock learns whether it holds a
        // secret, so does the view.
        LockState::Locked { held } if listing.is_none() && matches!(shown, StoreView::Unlisted(was) if was != held) => {
            StoreSync::Show(StoreView::Unlisted(*held))
        }
        LockState::Locked { .. } => {
            list(ListFor::Locked, matches!(shown, StoreView::Locked(_) | StoreView::Unlisted(_)) && listing.is_none())
        }
        LockState::Unlocked { .. } => list(ListFor::Open, matches!(shown, StoreView::Listed(_)) && listing.is_none()),
        LockState::Unlocking { .. } | LockState::Finding(_) | LockState::CheckingFirst => StoreSync::Show(StoreView::Unlocking),
        LockState::Unavailable(why) => StoreSync::Show(StoreView::Unavailable(why.clone())),
    }
}

/// The view a listing `of` the store gives, `held` being what the lock
/// knows of whether it holds a Brindle secret.
pub fn after_listing(of: ListFor, listed: Result<Vec<SecretName>, StoreError>, held: Held) -> StoreView {
    match (of, listed) {
        (ListFor::Open, Ok(names)) => StoreView::Listed(names),
        (ListFor::Locked, Ok(names)) => StoreView::Locked(names),
        // Locked, and not listed (review S5), or a store that locked itself
        // while being listed: no names known.
        (ListFor::Open | ListFor::Locked, Err(StoreError::Locked)) => StoreView::Unlisted(held),
        (ListFor::Open | ListFor::Locked, Err(StoreError::Unavailable(why))) => StoreView::Unavailable(why),
        (ListFor::Open | ListFor::Locked, Err(error @ (StoreError::Dismissed | StoreError::Undecryptable | StoreError::Failed(_)))) => {
            StoreView::Failed(format!("The store's secrets couldn't be listed: {error}"))
        }
    }
}

impl StoreView {
    /// The word the dump says.
    fn word(&self) -> &'static str {
        match self {
            StoreView::Reading => "reading",
            StoreView::Listed(_) => "listed",
            StoreView::Locked(_) => "locked",
            StoreView::Unlisted(_) => "locked-unlisted",
            StoreView::Unlocking => "unlocking",
            StoreView::Unavailable(_) => "unavailable",
            StoreView::Failed(_) => "failed",
        }
    }
}

/// One row of the list: a secret by name, and where the config maps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: SecretName,
    pub uses: Vec<Use>,
    /// Mapped or listed as global, and not in the store (known only while
    /// the store is listed).
    pub missing: bool,
    /// Whether the config lists it in `global_secrets`.
    pub global: bool,
    /// Whether the store holds it (known only while the store is listed).
    pub stored: bool,
}

impl Row {
    /// Why the row's Global switch is disabled, or `None` when it works: a
    /// name that isn't a variable name can't be global, unless the config
    /// lists it already (then the switch is on, and turns it off).
    pub fn global_blocked(&self) -> Option<&'static str> {
        (!self.global && !GlobalSecret::allows(&self.name)).then_some(NOT_A_VARIABLE)
    }

    /// Where the name is used, or that it isn't.
    pub fn mapped(&self) -> String {
        if self.uses.is_empty() {
            "not used".to_string()
        } else {
            self.uses.iter().map(Use::text).collect::<Vec<_>>().join(", ")
        }
    }
}

/// Which dialog the section has open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dialog {
    None,
    /// Set: a new secret, its name asked.
    Set,
    /// Replace: the value of this secret, its name fixed.
    Replace(SecretName),
    /// The delete confirmation for this secret.
    Delete(SecretName),
}

/// The Secrets section.
#[derive(Clone, Debug)]
pub struct SecretsState {
    mappings: Mappings,
    /// Why the config's mappings can't be read, which also makes the
    /// section read-only for them.
    read_only: Option<String>,
    store: StoreView,
    /// The selected row, by its name: it survives the list changing.
    selected: Option<SecretName>,
    dialog: Dialog,
}

impl SecretsState {
    /// The section over the config at `path`, read as `text`, with the
    /// store not yet read.
    pub fn new(path: &Path, text: &FileText) -> Self {
        let mut state = Self {
            mappings: Mappings::default(),
            read_only: None,
            store: StoreView::Reading,
            selected: None,
            dialog: Dialog::None,
        };
        state.reload(path, text);
        state
    }

    /// Rereads the config's mappings from `text`. The selection stays on its
    /// name while it is listed.
    pub fn reload(&mut self, path: &Path, text: &FileText) {
        match Mappings::read(path, text) {
            Ok(mappings) => {
                self.read_only = None;
                self.mappings = mappings;
            }
            Err(why) => {
                self.read_only = Some(why);
                self.mappings = Mappings::default();
            }
        }
        if self.selected_index().is_none() {
            self.selected = self.rows().first().map(|row| row.name.clone());
        }
    }

    pub fn store(&self) -> &StoreView {
        &self.store
    }

    /// The store changed (an unlock, a lock, a read): its view, and the
    /// selection moved to a row that still exists.
    pub fn set_store(&mut self, store: StoreView) {
        self.store = store;
        if self.selected_index().is_none() {
            self.selected = self.rows().first().map(|row| row.name.clone());
        }
    }

    /// Why the store can't be used, when it can't be.
    pub fn unavailable(&self) -> Option<String> {
        match &self.store {
            StoreView::Unavailable(why) => Some(unavailable_reason(why)),
            StoreView::Reading
            | StoreView::Listed(_)
            | StoreView::Locked(_)
            | StoreView::Unlisted(_)
            | StoreView::Unlocking
            | StoreView::Failed(_) => None,
        }
    }

    /// The config's read-only reason, when it has one.
    pub fn read_only(&self) -> Option<&str> {
        self.read_only.as_deref()
    }

    /// The rows: the store's names (while it is listed, locked or not) and
    /// every name the config maps, sorted, each with where it is mapped. A
    /// mapped name the listed store lacks is missing.
    pub fn rows(&self) -> Vec<Row> {
        let stored: Option<&[SecretName]> = match &self.store {
            StoreView::Listed(names) | StoreView::Locked(names) => Some(names),
            StoreView::Reading
            | StoreView::Unlisted(_)
            | StoreView::Unlocking
            | StoreView::Unavailable(_)
            | StoreView::Failed(_) => None,
        };
        let mut names = self.mappings.names();
        names.extend(stored.into_iter().flatten().cloned());
        names
            .into_iter()
            .map(|name| {
                let uses = self.mappings.uses(&name);
                let held = stored.map(|stored| stored.contains(&name));
                let global = self.mappings.is_global(&name);
                Row { missing: held == Some(false) && !uses.is_empty(), stored: held == Some(true), global, uses, name }
            })
            .collect()
    }

    pub fn selected_index(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.rows().iter().position(|row| row.name == *selected)
    }

    pub fn selected_row(&self) -> Option<Row> {
        let ix = self.selected_index()?;
        self.rows().into_iter().nth(ix)
    }

    pub fn select(&mut self, ix: usize) {
        if let Some(row) = self.rows().into_iter().nth(ix) {
            self.selected = Some(row.name);
        }
    }

    /// Up or down one row, wrapping.
    pub fn move_selection(&mut self, forward: bool) {
        let n = self.rows().len();
        if n == 0 {
            return;
        }
        let ix = self.selected_index().unwrap_or(0);
        self.select(if forward { (ix + 1) % n } else { (ix + n - 1) % n });
    }

    /// The first row's index, or the last's.
    pub fn edge(&self, last: bool) -> Option<usize> {
        let n = self.rows().len();
        (n > 0).then(|| if last { n - 1 } else { 0 })
    }

    // ---- what the buttons may do ----

    /// Whether Set and Replace may write the store: while it is open, and
    /// while it is locked holding no Brindle secret (the first secret's
    /// Save asks for the unlock). Not while locked holding one: the
    /// section's Unlock comes first.
    fn writable(&self) -> bool {
        match &self.store {
            StoreView::Locked(held) => held.is_empty(),
            StoreView::Unlisted(held) => *held != Held::Secrets,
            StoreView::Unlocking | StoreView::Unavailable(_) => false,
            StoreView::Reading | StoreView::Listed(_) | StoreView::Failed(_) => true,
        }
    }

    pub fn enabled(&self, b: Btn) -> bool {
        let row = self.selected_row();
        match b {
            Btn::New => self.writable(),
            // A name that is mapped and not stored can be given a value.
            Btn::Edit => self.writable() && row.is_some(),
            // Only while open, and a listed store that lacks the name has
            // nothing to delete; never with a prompt.
            Btn::Delete => match &self.store {
                StoreView::Listed(_) => row.is_some_and(|row| row.stored),
                StoreView::Reading | StoreView::Failed(_) => row.is_some(),
                StoreView::Locked(_) | StoreView::Unlisted(_) | StoreView::Unlocking | StoreView::Unavailable(_) => false,
            },
            Btn::Save
            | Btn::Duplicate
            | Btn::Up
            | Btn::Down
            | Btn::Cancel
            | Btn::Apply
            | Btn::Keep
            | Btn::ConfirmDelete
            | Btn::Clear
            | Btn::Discard
            | Btn::Rename => false,
        }
    }

    /// Whether the section offers Unlock (the alert's action): while
    /// locked holding a Brindle secret, or while the store is missing for a
    /// reason that can pass (Unlock then checks again, as Check again).
    #[cfg(test)]
    pub fn offers_unlock(&self) -> bool {
        match &self.store {
            StoreView::Locked(held) => !held.is_empty(),
            StoreView::Unlisted(held) => *held == Held::Secrets,
            StoreView::Unavailable(why) => why.passes(),
            StoreView::Reading | StoreView::Listed(_) | StoreView::Unlocking | StoreView::Failed(_) => false,
        }
    }

    // ---- the dialogs ----

    pub fn dialog(&self) -> &Dialog {
        &self.dialog
    }

    /// Opens the Set form, when the store can be used.
    pub fn open_set(&mut self) {
        if self.enabled(Btn::New) {
            self.dialog = Dialog::Set;
        }
    }

    /// Opens the Replace form for the selected row.
    pub fn open_replace(&mut self) {
        if self.enabled(Btn::Edit)
            && let Some(row) = self.selected_row()
        {
            self.dialog = Dialog::Replace(row.name);
        }
    }

    /// Opens the delete confirmation for the selected row.
    pub fn open_delete(&mut self) {
        if self.enabled(Btn::Delete)
            && let Some(row) = self.selected_row()
        {
            self.dialog = Dialog::Delete(row.name);
        }
    }

    pub fn close_dialog(&mut self) {
        self.dialog = Dialog::None;
    }

    /// What the delete confirmation says: the secret, and each use (global
    /// included) that will stay behind.
    pub fn delete_question(&self, name: &SecretName) -> String {
        let uses = self.mappings.uses(name);
        if uses.is_empty() {
            format!("Delete the secret {name}? It isn't used.")
        } else {
            let mapped = uses.iter().map(Use::text).collect::<Vec<_>>().join(", ");
            format!("Delete the secret {name}? It is used by {mapped}. The uses stay in the config, and show it as missing.")
        }
    }

    // ---- the Global switch ----

    /// Turning `name`'s Global switch `on` or off, written at once: the
    /// edit to `global_secrets`, or why not (the config can't be read, or
    /// the name isn't a variable name).
    pub fn set_global(&self, name: &SecretName, on: bool) -> Result<Step, String> {
        if let Some(why) = &self.read_only {
            return Err(why.clone());
        }
        let row = self.rows().into_iter().find(|row| row.name == *name);
        if on && !GlobalSecret::allows(name) {
            return Err(NOT_A_VARIABLE.to_string());
        }
        if row.is_some_and(|row| row.global == on) {
            return Ok(Step::Nothing);
        }
        Ok(Step::Write(ConfigEdit::SetGlobalSecret { name: name.to_string(), on }))
    }

    // ---- the dump ----

    /// The dump's `--- settings` line. `field` names the focused control;
    /// `dialog` is what the open form says of itself (its name, and how
    /// long its masked value is, never the value). No value is in it.
    pub fn describe(&self, error: &Option<String>, field: &str, dialog: Option<&str>) -> String {
        let rows = self
            .rows()
            .iter()
            .map(|row| format!("{}{} ({})", row.name, if row.missing { " missing" } else { "" }, row.mapped()))
            .collect::<Vec<_>>();
        let reason = match &self.store {
            StoreView::Unavailable(why) => Some(unavailable_reason(why)),
            StoreView::Failed(why) => Some(why.clone()),
            StoreView::Reading | StoreView::Listed(_) | StoreView::Locked(_) | StoreView::Unlisted(_) | StoreView::Unlocking => {
                None
            }
        };
        let dialog = match (&self.dialog, dialog) {
            (Dialog::None, _) => "none".to_string(),
            (Dialog::Set, form) => format!("set {}", form.unwrap_or("")),
            (Dialog::Replace(name), form) => format!("replace {name} {}", form.unwrap_or("")).trim_end().to_string(),
            (Dialog::Delete(name), _) => format!("delete {name}"),
        };
        format!(
            "--- settings section=Secrets mode=list state={} selected={:?} secrets=[{}] dialog={:?} reason={:?} read_only={:?} field={:?} error={:?}\n",
            self.store.word(),
            self.selected.as_ref().map(SecretName::as_str).unwrap_or(""),
            rows.join(", "),
            dialog,
            reason,
            self.read_only,
            field,
            error
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::secrets::lock::Held;

    fn name(text: &str) -> SecretName {
        SecretName::parse(text).unwrap()
    }

    const CONFIG: &str = "global_secrets = [\"GITHUB_TOKEN\"]\n\n[remotes.a8]\ntype = \"ssh\"\nhost = \"a8\"\nsecrets = { KEY = \"github\" }\n\n[[profiles]]\nname = \"codex\"\nsecrets = { OPENAI_API_KEY = \"openai-2\" }\n";

    fn state(text: &str) -> SecretsState {
        SecretsState::new(&PathBuf::from("/c/config.toml"), &Ok(Some(text.to_string())))
    }

    fn listed(state: &mut SecretsState, names: &[&str]) {
        state.set_store(StoreView::Listed(names.iter().map(|n| name(n)).collect()));
    }

    #[test]
    fn mappings_parse_as_shell_words_and_show_back() {
        let map = parse_mappings("OPENAI_API_KEY=openai GITHUB_TOKEN=github").unwrap();
        assert_eq!(map.to_strings().len(), 2);
        assert_eq!(show_mappings(&map), "GITHUB_TOKEN=github OPENAI_API_KEY=openai");
        assert_eq!(parse_mappings("").unwrap().iter().count(), 0);
        assert_eq!(parse_mappings("  ").unwrap().iter().count(), 0);
        assert!(parse_mappings("'A B'=x").is_ok(), "a variable with a space, quoted");
        assert_eq!(show_mappings(&parse_mappings("'A B'=x").unwrap()), "'A B'=x");
        for (bad, why) in [
            ("OPENAI", "has no `=`"),
            ("A=b c", "has no `=`"),
            ("A=bad/name", "a secret's name may only hold"),
            ("A=", "empty"),
            ("=x", "empty"),
            ("A=x A=y", "`A` is mapped twice"),
            ("A='x", "unclosed quote"),
        ] {
            let error = parse_mappings(bad).unwrap_err();
            assert!(error.contains(why), "{bad:?}: {error}");
        }
    }

    #[test]
    fn a_variable_in_both_environment_and_secrets_is_a_clash() {
        let map = parse_mappings("OPENAI_API_KEY=openai GITHUB_TOKEN=github").unwrap();
        let clash: Vec<String> = clashes(&map, ["OPENAI_API_KEY", "PATH"], false).iter().map(|v| v.to_string()).collect();
        assert_eq!(clash, ["OPENAI_API_KEY"]);
        assert!(clashes(&map, ["PATH"], false).is_empty());
        // N6: where variables ignore case, another case clashes too.
        assert!(clashes(&map, ["openai_api_key"], false).is_empty());
        assert_eq!(clashes(&map, ["openai_api_key"], true).len(), 1);
        assert!(secrets_field("OPENAI_API_KEY=openai", ["openai_api_key"], true).is_err());
        assert!(secrets_field("OPENAI_API_KEY=openai", ["openai_api_key"], false).is_ok());
    }

    /// The spec's "Listing": the store's names and every mapped name,
    /// sorted, each with where it is mapped, and the mapped one the store
    /// lacks marked missing.
    #[test]
    fn the_rows_are_the_stores_names_and_the_mapped_ones() {
        let mut s = state(CONFIG);
        assert_eq!(s.store(), &StoreView::Reading);
        listed(&mut s, &["github", "openai"]);
        let rows = s.rows();
        let shown: Vec<(String, bool, String)> = rows.iter().map(|r| (r.name.to_string(), r.missing, r.mapped())).collect();
        assert_eq!(
            shown,
            [
                ("GITHUB_TOKEN".to_string(), true, "global".to_string()),
                ("github".to_string(), false, "remote a8 KEY".to_string()),
                ("openai".to_string(), false, "not used".to_string()),
                ("openai-2".to_string(), true, "profile codex OPENAI_API_KEY".to_string()),
            ]
        );
        assert_eq!(rows.iter().map(|r| r.global).collect::<Vec<_>>(), [true, false, false, false]);
        let line = s.describe(&None, "list", None);
        assert!(line.contains("secrets=[GITHUB_TOKEN missing (global), github (remote a8 KEY), openai (not used), openai-2 missing (profile codex OPENAI_API_KEY)]"), "{line}");
        assert!(line.starts_with("--- settings section=Secrets mode=list state=listed selected=\"GITHUB_TOKEN\""), "{line}");
    }

    /// S10: the lock's state as the section shows it, and when it lists:
    /// the names for the lock as it is, locked or open.
    #[test]
    fn the_lock_decides_what_the_section_shows_and_when_it_lists() {
        let listed = StoreView::Listed(vec![name("a")]);
        let locked = StoreView::Locked(vec![name("a")]);
        for held in [Held::Unknown, Held::Empty, Held::Secrets] {
            let state = LockState::Locked { held };
            assert_eq!(store_sync(&state, &listed, None), StoreSync::List(ListFor::Locked));
            assert_eq!(store_sync(&state, &locked, None), StoreSync::Keep);
            assert_eq!(store_sync(&state, &StoreView::Reading, Some(ListFor::Locked)), StoreSync::Keep, "listing already");
            assert_eq!(store_sync(&state, &StoreView::Reading, Some(ListFor::Open)), StoreSync::List(ListFor::Locked));
            let open = LockState::Unlocked { held };
            assert_eq!(store_sync(&open, &listed, None), StoreSync::Keep);
            assert_eq!(store_sync(&open, &locked, None), StoreSync::List(ListFor::Open));
            assert_eq!(store_sync(&open, &StoreView::Reading, Some(ListFor::Open)), StoreSync::Keep, "listing already");
            assert_eq!(store_sync(&LockState::Unlocking { held }, &listed, None), StoreSync::Show(StoreView::Unlocking));
        }
        assert_eq!(store_sync(&LockState::CheckingFirst, &listed, None), StoreSync::Show(StoreView::Unlocking));
        assert_eq!(
            store_sync(&LockState::Finding(Unavailable::NoSecretService), &listed, None),
            StoreSync::Show(StoreView::Unlocking)
        );
        assert_eq!(
            store_sync(&LockState::Unavailable(Unavailable::NoSecretService), &listed, None),
            StoreSync::Show(StoreView::Unavailable(Unavailable::NoSecretService))
        );
    }

    /// S10: what a listing shows.
    #[test]
    fn a_listing_shows_the_names_or_why_not() {
        let held = Held::Secrets;
        assert_eq!(after_listing(ListFor::Open, Ok(vec![name("a")]), held), StoreView::Listed(vec![name("a")]));
        assert_eq!(after_listing(ListFor::Locked, Ok(vec![name("a")]), held), StoreView::Locked(vec![name("a")]));
        // Review S5: a locked store that wasn't listed shows what the lock
        // knows.
        for held in [Held::Unknown, Held::Empty, Held::Secrets] {
            assert_eq!(after_listing(ListFor::Locked, Err(StoreError::Locked), held), StoreView::Unlisted(held));
            assert_eq!(after_listing(ListFor::Open, Err(StoreError::Locked), held), StoreView::Unlisted(held));
        }
        assert_eq!(
            after_listing(ListFor::Locked, Err(StoreError::Unavailable(Unavailable::NoSecretService)), held),
            StoreView::Unavailable(Unavailable::NoSecretService)
        );
        let failed = after_listing(ListFor::Open, Err(StoreError::Failed("bus".into())), held);
        assert_eq!(failed, StoreView::Failed("The store's secrets couldn't be listed: bus".into()));
    }

    /// Review S5: a locked store that isn't listed (Linux) shows no names.
    /// With a secret held, by the saved flag or the config's fallback,
    /// writes wait for the Unlock it offers; with none, or not known, Set's
    /// Save asks for the unlock itself and no Unlock is offered. As the
    /// lock learns more, the view follows without listing again.
    #[test]
    fn a_locked_store_that_isnt_listed_follows_what_the_lock_knows() {
        let mut s = state(CONFIG);
        s.set_store(StoreView::Unlisted(Held::Secrets));
        let rows: Vec<(String, bool, bool)> = s.rows().iter().map(|r| (r.name.to_string(), r.stored, r.missing)).collect();
        assert_eq!(
            rows,
            [("GITHUB_TOKEN".into(), false, false), ("github".into(), false, false), ("openai-2".into(), false, false)],
            "the config's names only"
        );
        assert!(s.offers_unlock());
        assert!(!s.enabled(Btn::New) && !s.enabled(Btn::Edit) && !s.enabled(Btn::Delete));
        for held in [Held::Empty, Held::Unknown] {
            s.set_store(StoreView::Unlisted(held));
            assert!(!s.offers_unlock(), "{held:?}: nothing offered");
            assert!(s.enabled(Btn::New) && !s.enabled(Btn::Delete), "{held:?}: the first secret's Save");
        }
        let shown = StoreView::Unlisted(Held::Unknown);
        let locked = |held| LockState::Locked { held };
        assert_eq!(store_sync(&locked(Held::Unknown), &shown, None), StoreSync::Keep);
        assert_eq!(store_sync(&locked(Held::Secrets), &shown, None), StoreSync::Show(StoreView::Unlisted(Held::Secrets)));
        assert_eq!(store_sync(&locked(Held::Secrets), &shown, Some(ListFor::Locked)), StoreSync::Keep, "listing already");
        assert_eq!(store_sync(&LockState::Unlocked { held: Held::Secrets }, &shown, None), StoreSync::List(ListFor::Open));
        assert_eq!(StoreView::Unlisted(Held::Secrets).word(), "locked-unlisted");
    }

    /// `settings-dialog`'s "Locked store": the store's names show, read
    /// without an unlock; with one held, Set, Replace and Delete are off
    /// and Unlock is offered. With none held, Set and Replace stay on (the
    /// first secret's Save asks for the unlock) and Unlock isn't offered.
    #[test]
    fn while_locked_the_stores_names_show_and_writes_wait_for_unlock() {
        let mut s = state(CONFIG);
        s.set_store(StoreView::Locked(vec![name("github")]));
        let rows: Vec<(String, bool, bool)> = s.rows().iter().map(|r| (r.name.to_string(), r.stored, r.missing)).collect();
        assert_eq!(
            rows,
            [("GITHUB_TOKEN".into(), false, true), ("github".into(), true, false), ("openai-2".into(), false, true)]
        );
        assert!(s.offers_unlock());
        assert!(!s.enabled(Btn::New) && !s.enabled(Btn::Edit) && !s.enabled(Btn::Delete));
        s.open_set();
        s.open_replace();
        s.open_delete();
        assert_eq!(s.dialog(), &Dialog::None);
        s.set_store(StoreView::Locked(Vec::new()));
        assert!(!s.offers_unlock(), "no secret held: nothing to unlock");
        assert!(s.enabled(Btn::New) && s.enabled(Btn::Edit) && !s.enabled(Btn::Delete));
        s.set_store(StoreView::Unlocking);
        assert!(!s.offers_unlock() && !s.enabled(Btn::New), "the prompt shows");
        listed(&mut s, &["github", "zed"]);
        assert!(!s.offers_unlock() && s.enabled(Btn::New));
        assert_eq!(s.rows().len(), 4);
    }

    /// The spec's "No provider": the reason, and Set, Replace and Delete off,
    /// while the mappings still show and the field still saves.
    #[test]
    fn without_a_store_nothing_can_be_set_but_the_mappings_can() {
        let mut s = state(CONFIG);
        s.set_store(StoreView::Unavailable(Unavailable::NoSecretService));
        assert!(!s.enabled(Btn::New) && !s.enabled(Btn::Edit) && !s.enabled(Btn::Delete));
        assert!(s.offers_unlock(), "a reason that can pass: Unlock checks again");
        assert!(s.unavailable().is_some_and(|why| why.contains("Secret Service")));
        s.set_store(StoreView::Unavailable(Unavailable::Unsupported));
        assert!(!s.offers_unlock(), "no store on this platform: nothing to check");
        s.set_store(StoreView::Unavailable(Unavailable::NoSecretService));
        assert_eq!(s.rows().len(), 3);
        s.open_set();
        s.open_replace();
        s.open_delete();
        assert_eq!(s.dialog(), &Dialog::None);
        assert!(matches!(s.set_global(&name("OPENAI"), true), Ok(Step::Write(_))), "the config is still editable");
        assert!(s.describe(&None, "", None).contains("state=unavailable"));
    }

    /// Replace works on a missing name; Delete doesn't, with the store listed.
    #[test]
    fn replace_gives_a_missing_name_a_value_and_delete_needs_it_stored() {
        let mut s = state(CONFIG);
        listed(&mut s, &["github"]);
        s.select(2);
        assert_eq!(s.selected_row().map(|r| r.missing), Some(true));
        assert!(s.enabled(Btn::Edit) && !s.enabled(Btn::Delete));
        s.open_replace();
        assert_eq!(s.dialog(), &Dialog::Replace(name("openai-2")));
        s.close_dialog();
        s.select(1);
        s.open_delete();
        assert_eq!(s.dialog(), &Dialog::Delete(name("github")));
        let question = s.delete_question(&name("github"));
        assert!(question.contains("remote a8 KEY"), "{question}");
        // `settings-dialog`'s "Delete a mapped secret": a global use is named.
        let global = s.delete_question(&name("GITHUB_TOKEN"));
        assert!(global.contains("global"), "{global}");
        assert!(s.delete_question(&name("zed")).contains("isn't used"));
    }

    /// Up and down wrap, the selection stays on its name when the list
    /// changes under it, and falls to the first row when its name goes.
    #[test]
    fn the_selection_follows_its_name() {
        let mut s = state(CONFIG);
        listed(&mut s, &["github", "openai", "zed"]);
        s.move_selection(true);
        assert_eq!(s.selected_row().map(|r| r.name.to_string()).as_deref(), Some("github"));
        s.move_selection(false);
        s.move_selection(false);
        assert_eq!(s.selected_row().map(|r| r.name.to_string()).as_deref(), Some("zed"), "wrapped up from the first");
        assert_eq!(s.edge(false), Some(0));
        assert_eq!(s.edge(true), Some(s.rows().len() - 1));
        listed(&mut s, &["aaa", "github", "openai", "zed"]);
        assert_eq!(s.selected_row().map(|r| r.name.to_string()).as_deref(), Some("zed"));
        listed(&mut s, &["github"]);
        assert_eq!(s.selected_row().map(|r| r.name.to_string()).as_deref(), Some("GITHUB_TOKEN"), "its name went: the first row");
    }

    /// `settings-dialog`'s "Global switch per secret": turning it on writes
    /// `global_secrets` at once, off writes it again, a switch already in
    /// that state writes nothing, a name that isn't a variable can't be
    /// global, and an unreadable config refuses.
    #[test]
    fn the_global_switch_writes_global_secrets() {
        let mut s = state(CONFIG);
        listed(&mut s, &["GITHUB_TOKEN", "openai-work", "OPENAI_API_KEY"]);
        let row = |s: &SecretsState, n: &str| s.rows().into_iter().find(|r| r.name == name(n)).unwrap();
        assert!(row(&s, "GITHUB_TOKEN").global && row(&s, "GITHUB_TOKEN").global_blocked().is_none());
        assert!(!row(&s, "OPENAI_API_KEY").global && row(&s, "OPENAI_API_KEY").global_blocked().is_none());
        let on = s.set_global(&name("OPENAI_API_KEY"), true);
        assert_eq!(on, Ok(Step::Write(ConfigEdit::SetGlobalSecret { name: "OPENAI_API_KEY".into(), on: true })));
        let off = s.set_global(&name("GITHUB_TOKEN"), false);
        assert_eq!(off, Ok(Step::Write(ConfigEdit::SetGlobalSecret { name: "GITHUB_TOKEN".into(), on: false })));
        assert_eq!(s.set_global(&name("GITHUB_TOKEN"), true), Ok(Step::Nothing), "already on");
        // "Name that can't be global".
        let blocked = row(&s, "openai-work").global_blocked();
        assert!(blocked.is_some_and(|why| why.contains("variable name")), "{blocked:?}");
        assert!(s.set_global(&name("openai-work"), true).is_err());
        // A listed name stays switchable, so it can be turned off; a listed
        // secret the store lacks shows on.
        listed(&mut s, &[]);
        assert!(row(&s, "GITHUB_TOKEN").global && row(&s, "GITHUB_TOKEN").missing);
        let broken = state("global_secrets = [\"a b\"]\n");
        assert!(broken.read_only().is_some_and(|why| why.contains("a b")), "{:?}", broken.read_only());
        assert!(broken.set_global(&name("A"), true).is_err());
    }

    /// A reload takes the file's list and mappings.
    #[test]
    fn a_reload_rereads_the_mappings() {
        let mut s = state(CONFIG);
        s.reload(&PathBuf::from("/c/config.toml"), &Ok(Some("global_secrets = [\"A\"]\n".to_string())));
        assert_eq!(s.rows().iter().map(|r| (r.name.to_string(), r.global)).collect::<Vec<_>>(), [("A".to_string(), true)]);
    }

    /// A missing file reads as no mappings.
    #[test]
    fn no_file_is_no_mappings() {
        let s = SecretsState::new(&PathBuf::from("/c/config.toml"), &Ok(None));
        assert!(s.rows().is_empty() && s.read_only().is_none());
        assert_eq!(s.selected_index(), None);
    }

    /// What the form saves, and what it refuses.
    #[test]
    fn the_form_needs_a_valid_name_and_a_value() {
        let (name, value) = submission(None, " openai ", "sk-1").unwrap();
        assert_eq!((name.as_str(), value.expose()), ("openai", "sk-1"));
        let fixed = SecretName::parse("github").unwrap();
        let (name, _) = submission(Some(&fixed), "ignored name", "x").unwrap();
        assert_eq!(name.as_str(), "github", "Replace keeps its name");
        let refused = submission(None, "bad name", "").unwrap_err();
        assert!(refused.name.is_some() && refused.value.is_some(), "{refused:?}");
        assert_eq!(submission(Some(&fixed), "", "").unwrap_err(), FormProblem { name: None, value: Some("Type the secret's value".into()) });
    }

    /// Nothing the dump says can hold a value: the form's description is
    /// the view's, which says only a length.
    #[test]
    fn the_dump_names_the_form_without_its_value() {
        let mut s = state(CONFIG);
        listed(&mut s, &["github"]);
        s.open_set();
        let line = s.describe(&None, "Value", Some("name=\"zed\" value=masked(6)"));
        assert!(line.contains("dialog=\"set name=\\\"zed\\\" value=masked(6)\""), "{line}");
    }
}
