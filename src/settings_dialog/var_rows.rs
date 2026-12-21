//! The variable lists of the profile and remote editors (OpenSpec change
//! `secrets-editors-and-global-switch`, decision 6): the rows of an
//! Environment list (a variable and its value) or a Secrets list (a
//! variable and the secret it takes its value from), what makes a row
//! invalid, and the table a list writes. GPUI-free: the view
//! ([`super::var_list`]) only draws it and applies its edits (`fcis R1`).
//!
//! Each row is checked alone ([`VarRows::validate`]), so one bad row marks
//! itself and not the rest. A row with both fields empty is no row at all:
//! it is dropped when the list is written. The shell-word one-line format
//! the editors used to take is gone, so a value is written as typed, with
//! no quoting.

use std::collections::BTreeMap;

use crate::secrets::names::{EnvVar, SecretMap, SecretName};

/// Which list this is: an Environment list's rows hold a value, a Secrets
/// list's the name of a secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Env,
    Secret,
}

/// The identity of one row, minted by its list and never reused: the view
/// keeps its controls by it, so removing a row can't hand its neighbour's
/// controls to another (`types R3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RowId(u32);

impl RowId {
    /// The id as a number, for an element id.
    pub fn get(self) -> u32 {
        self.0
    }
}

/// Which field of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarPart {
    Var,
    Value,
}

/// One row: the variable, and its value or its secret's name, as typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarRow {
    pub id: RowId,
    pub var: String,
    pub value: String,
}

impl VarRow {
    /// Whether both fields are empty: such a row is dropped on save.
    fn blank(&self) -> bool {
        self.var.trim().is_empty() && self.value.is_empty()
    }
}

/// What is wrong with one row, as its fields' errors say it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowCheck {
    /// Why the variable is invalid.
    pub var: Option<String>,
    /// Why the value (or the secret's name) is invalid.
    pub value: Option<String>,
}

impl RowCheck {
    #[cfg(test)]
    pub fn is_valid(&self) -> bool {
        self.var.is_none() && self.value.is_none()
    }

    /// The row's reasons in one line, for the dump.
    pub fn reason(&self) -> Option<String> {
        let reasons: Vec<&str> = [self.var.as_deref(), self.value.as_deref()].into_iter().flatten().collect();
        (!reasons.is_empty()).then(|| reasons.join("; "))
    }
}

/// Whether `key` is a variable name an Environment row can have: a letter
/// or `_`, then letters, digits and `_`, as the Environment field has always
/// required. A Secrets row's variable is only an [`EnvVar`], as the config
/// reads a `secrets` table.
fn is_env_name(key: &str) -> bool {
    let mut chars = key.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A list of rows.
#[derive(Clone, Debug)]
pub struct VarRows {
    kind: RowKind,
    rows: Vec<VarRow>,
    /// The next row's id.
    next: u32,
}

/// Lists are equal when their rows are: adding a row and removing it again
/// leaves the list as it was.
impl PartialEq for VarRows {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.rows == other.rows
    }
}

/// The variables of a scope's other list, and whether this machine's
/// variables ignore case, which decides what counts as the same variable.
#[derive(Clone, Copy, Debug)]
pub struct Context<'a> {
    /// The scope's Environment variables, for a Secrets list to clash with;
    /// none for an Environment list and for a remote.
    pub env_vars: &'a [String],
    pub ignore_case: bool,
}

impl Context<'_> {
    fn same(&self, a: &str, b: &str) -> bool {
        if self.ignore_case { a.eq_ignore_ascii_case(b) } else { a == b }
    }
}

impl VarRows {
    /// No rows.
    pub fn new(kind: RowKind) -> Self {
        Self { kind, rows: Vec::new(), next: 0 }
    }

    /// A list of `kind` showing `pairs`, in order.
    fn of(kind: RowKind, pairs: impl Iterator<Item = (String, String)>) -> Self {
        let mut list = Self::new(kind);
        for (var, value) in pairs {
            let id = list.add();
            list.set_var(id, &var);
            list.set_value(id, &value);
        }
        list
    }

    /// An Environment list showing `env`.
    pub fn from_env(env: &BTreeMap<String, String>) -> Self {
        Self::of(RowKind::Env, env.iter().map(|(var, value)| (var.clone(), value.clone())))
    }

    /// A Secrets list showing `secrets`.
    pub fn from_secrets(secrets: &SecretMap) -> Self {
        Self::of(RowKind::Secret, secrets.iter().map(|(var, name)| (var.to_string(), name.to_string())))
    }

    pub fn rows(&self) -> &[VarRow] {
        &self.rows
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Add: appends an empty row, and says which it is.
    pub fn add(&mut self) -> RowId {
        let id = RowId(self.next);
        self.next = self.next.saturating_add(1);
        self.rows.push(VarRow { id, var: String::new(), value: String::new() });
        id
    }

    /// Remove: drops the row `id` names, if the list has it.
    pub fn remove(&mut self, id: RowId) {
        self.rows.retain(|row| row.id != id);
    }

    pub fn set_var(&mut self, id: RowId, text: &str) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.id == id) {
            row.var = text.to_string();
        }
    }

    pub fn set_value(&mut self, id: RowId, text: &str) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.id == id) {
            row.value = text.to_string();
        }
    }

    /// The row's place, counted from 1, as the dump numbers it.
    pub fn place(&self, id: RowId) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id).map(|ix| ix + 1)
    }

    /// The rows' variables, trimmed, blank rows left out: what another
    /// list of the scope clashes with.
    pub fn vars(&self) -> Vec<String> {
        self.rows.iter().filter(|row| !row.blank()).map(|row| row.var.trim().to_string()).collect()
    }

    /// Each row's check, in order. A blank row is valid (it is dropped on
    /// save). A row is marked for an empty or invalid variable, a variable
    /// an earlier row of the list has, and, for a Secrets row, an empty or
    /// invalid secret name or a variable the scope's Environment also has.
    pub fn validate(&self, context: Context<'_>) -> Vec<RowCheck> {
        let mut seen: Vec<&str> = Vec::new();
        self.rows
            .iter()
            .map(|row| {
                if row.blank() {
                    return RowCheck::default();
                }
                let var = row.var.trim();
                let mut check = RowCheck::default();
                match EnvVar::parse(var) {
                    Err(problem) => check.var = Some(problem.to_string()),
                    Ok(_) if seen.iter().any(|earlier| context.same(earlier, var)) => {
                        check.var = Some(format!("{var} is already in this list"));
                    }
                    Ok(_) if !is_env_name(var) => {
                        check.var = Some(format!("{var:?} isn't a valid variable name"));
                    }
                    Ok(_) if self.kind == RowKind::Secret && context.env_vars.iter().any(|env| context.same(env, var)) => {
                        check.var = Some(format!("{var} is also set in Environment: a variable has one source"));
                    }
                    Ok(_) => {}
                }
                if !var.is_empty() {
                    seen.push(var);
                }
                check.value = match self.kind {
                    RowKind::Env => row.value.contains('\0').then(|| "a value holds no NUL".to_string()),
                    RowKind::Secret => SecretName::parse(row.value.trim()).err().map(|problem| problem.to_string()),
                };
                check
            })
            .collect()
    }

    /// Whether every row is valid.
    #[cfg(test)]
    pub fn is_valid(&self, context: Context<'_>) -> bool {
        self.validate(context).iter().all(RowCheck::is_valid)
    }

    /// The `env` table the list writes: its rows but the blank ones, or the
    /// first row's reason when one is invalid.
    pub fn to_env(&self, context: Context<'_>) -> Result<BTreeMap<String, String>, String> {
        self.checked(context)?;
        Ok(self.rows.iter().filter(|row| !row.blank()).map(|row| (row.var.trim().to_string(), row.value.clone())).collect())
    }

    /// The `secrets` table the list writes, as [`VarRows::to_env`].
    pub fn to_secrets(&self, context: Context<'_>) -> Result<SecretMap, String> {
        self.checked(context)?;
        let pairs = self.rows.iter().filter(|row| !row.blank()).filter_map(|row| {
            let var = EnvVar::parse(row.var.trim()).ok()?;
            let name = SecretName::parse(row.value.trim()).ok()?;
            Some((var, name))
        });
        Ok(SecretMap::of(pairs))
    }

    fn checked(&self, context: Context<'_>) -> Result<(), String> {
        match self.validate(context).into_iter().find_map(|check| check.reason()) {
            Some(reason) => Err(reason),
            None => Ok(()),
        }
    }

    /// The dump's words for the list: each non-blank row as `VAR` (a value
    /// is never an Environment's secret, but an Environment value may be
    /// private, so only its length is said), with `!reason` when invalid.
    pub fn describe(&self, context: Context<'_>) -> String {
        let checks = self.validate(context);
        let rows: Vec<String> = self
            .rows
            .iter()
            .zip(checks)
            .map(|(row, check)| {
                let value = match self.kind {
                    RowKind::Env => format!("value({})", row.value.chars().count()),
                    RowKind::Secret => row.value.clone(),
                };
                let reason = check.reason().map(|reason| format!(" !{reason}")).unwrap_or_default();
                format!("{}={value}{reason}", row.var)
            })
            .collect();
        rows.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Context<'static> = Context { env_vars: &[], ignore_case: false };

    fn rows(kind: RowKind, pairs: &[(&str, &str)]) -> VarRows {
        VarRows::of(kind, pairs.iter().map(|(var, value)| (var.to_string(), value.to_string())))
    }

    /// `settings-dialog`'s "Existing values shown as shell words": a table's
    /// entries are rows, one each, a value as it is.
    #[test]
    fn a_table_is_shown_as_rows_and_written_back_as_it_was() {
        let env = BTreeMap::from([("PAGER".to_string(), "less -R".to_string()), ("GREETING".to_string(), "it's \"here\"".to_string())]);
        let list = VarRows::from_env(&env);
        assert_eq!(list.len(), 2);
        assert_eq!(list.to_env(NONE), Ok(env));
        let secrets = SecretMap::of([(EnvVar::parse("OPENAI_API_KEY").unwrap(), SecretName::parse("openai").unwrap())]);
        let list = VarRows::from_secrets(&secrets);
        let shown: Vec<(&str, &str)> = list.rows().iter().map(|row| (row.var.as_str(), row.value.as_str())).collect();
        assert_eq!(shown, [("OPENAI_API_KEY", "openai")]);
        assert_eq!(list.to_secrets(NONE), Ok(secrets));
    }

    /// "Add a variable" and "Remove a mapping".
    #[test]
    fn add_appends_an_empty_row_and_remove_drops_one() {
        let mut list = VarRows::new(RowKind::Env);
        let first = list.add();
        assert_eq!(list.place(first), Some(1));
        list.set_var(first, "PAGER");
        list.set_value(first, "less -R");
        assert_eq!(list.to_env(NONE), Ok(BTreeMap::from([("PAGER".to_string(), "less -R".to_string())])));
        let second = list.add();
        assert_eq!(list.place(second), Some(2), "at the end, the file's order kept");
        list.remove(first);
        assert_eq!(list.len(), 1);
        assert_eq!(list.place(second), Some(1), "a row keeps its identity as the one before it goes");
        list.remove(first);
        assert_eq!(list.len(), 1);
        assert!(list.to_env(NONE).unwrap().is_empty(), "the empty row writes nothing");
        let third = list.add();
        assert_ne!(third, first, "ids are never reused");
    }

    /// Adding a row and removing it again leaves nothing unsaved.
    #[test]
    fn adding_and_removing_a_row_leaves_the_list_equal() {
        let mut list = rows(RowKind::Env, &[("A", "1")]);
        let before = list.clone();
        let added = list.add();
        assert_ne!(list, before);
        list.remove(added);
        assert_eq!(list, before);
    }

    /// "Empty row": both fields empty is dropped, valid, and no clash.
    #[test]
    fn an_empty_row_is_dropped_on_save() {
        let list = rows(RowKind::Env, &[("", ""), ("A", "1"), ("  ", "")]);
        assert!(list.is_valid(NONE));
        assert_eq!(list.to_env(NONE).unwrap().len(), 1);
        assert_eq!(list.vars(), ["A"]);
    }

    /// "Bad environment word" and "Duplicate variable".
    #[test]
    fn a_row_is_marked_for_a_bad_name_or_a_duplicate() {
        let list = rows(RowKind::Env, &[("EDITOR", "vi"), ("MY=VAR", "x"), ("EDITOR", "nano"), ("", "orphan")]);
        let checks = list.validate(NONE);
        assert!(checks[0].is_valid());
        assert!(checks[1].var.as_deref().is_some_and(|why| why.contains("`=`")), "{:?}", checks[1]);
        assert_eq!(checks[2].var.as_deref(), Some("EDITOR is already in this list"));
        assert!(checks[3].var.as_deref().is_some_and(|why| why.contains("not empty")), "{:?}", checks[3]);
        assert!(!list.is_valid(NONE));
        assert!(list.to_env(NONE).unwrap_err().contains("`=`"));
        let words = rows(RowKind::Env, &[("MY VAR", "x"), ("1X", "x"), ("_ok1", "x")]);
        let checks = words.validate(NONE);
        assert_eq!(checks[0].var.as_deref(), Some("\"MY VAR\" isn't a valid variable name"));
        assert!(checks[1].var.is_some() && checks[2].is_valid());
        let secrets = rows(RowKind::Secret, &[("MY VAR", "github"), ("1X", "github"), ("_ok1", "github")]).validate(NONE);
        assert_eq!(secrets[0].var.as_deref(), Some("\"MY VAR\" isn't a valid variable name"), "the same rule as Environment");
        assert!(secrets[1].var.is_some() && secrets[2].is_valid());
        let nul = rows(RowKind::Env, &[("A", "x\0y")]);
        assert!(nul.validate(NONE)[0].value.as_deref().is_some_and(|why| why.contains("NUL")));
    }

    /// Where this machine's variables ignore case, `path` and `PATH` are one.
    #[test]
    fn a_duplicate_ignores_case_where_variables_do() {
        let list = rows(RowKind::Env, &[("Path", "a"), ("PATH", "b")]);
        assert!(list.is_valid(NONE));
        let ignoring = Context { env_vars: &[], ignore_case: true };
        assert!(!list.validate(ignoring)[1].is_valid());
    }

    /// "Pick a secret" and the Secrets rows' own checks: a name that is empty
    /// or not a secret name, and a variable the Environment also sets.
    #[test]
    fn a_secrets_row_needs_a_secret_name_and_no_clash_with_environment() {
        let env = vec!["OPENAI_API_KEY".to_string()];
        let context = Context { env_vars: &env, ignore_case: false };
        let list = rows(RowKind::Secret, &[("OPENAI_API_KEY", "openai"), ("GITHUB_TOKEN", ""), ("OTHER", "bad name"), ("FINE", " github ")]);
        let checks = list.validate(context);
        assert!(checks[0].var.as_deref().is_some_and(|why| why.contains("OPENAI_API_KEY is also set in Environment")), "{:?}", checks[0]);
        assert!(checks[1].value.as_deref().is_some_and(|why| why.contains("not empty")), "{:?}", checks[1]);
        assert!(checks[2].value.as_deref().is_some_and(|why| why.contains("may only hold")), "{:?}", checks[2]);
        assert!(checks[3].is_valid());
        let lower = Context { env_vars: &["openai_api_key".to_string()], ignore_case: true };
        assert!(!rows(RowKind::Secret, &[("OPENAI_API_KEY", "openai")]).is_valid(lower));
        let ok = rows(RowKind::Secret, &[("FINE", " github ")]);
        let table = ok.to_secrets(NONE).unwrap();
        assert_eq!(table.get("FINE").map(SecretName::as_str), Some("github"), "the name is trimmed");
    }

    /// The dump names each row, and says only the length of an Environment
    /// value.
    #[test]
    fn the_dump_says_a_values_length_and_a_secrets_name() {
        let env = rows(RowKind::Env, &[("TOKEN", "hunter2"), ("X=Y", "")]);
        let text = env.describe(NONE);
        assert!(text.starts_with("TOKEN=value(7), X=Y=value(0) !"), "{text}");
        assert!(!text.contains("hunter2"));
        let secrets = rows(RowKind::Secret, &[("K", "github")]);
        assert_eq!(secrets.describe(NONE), "K=github");
    }
}
