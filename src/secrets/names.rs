//! The words of a secret mapping (OpenSpec change `env-secrets`, decision
//! 2): an environment variable's name ([`EnvVar`]), a secret's name
//! ([`SecretName`]), a scope's mappings ([`SecretMap`]) and a secret's value
//! ([`SecretValue`]), each parsed once where it is given (`types R6`).
//!
//! Pure: no clock, environment, file or store.

use std::collections::BTreeMap;
use std::fmt;

use zeroize::Zeroizing;

/// The longest secret name, in characters.
pub const MAX_SECRET_NAME: usize = 64;

/// A secret's name: 1 to [`MAX_SECRET_NAME`] characters, each an ASCII
/// letter, digit, `.`, `_` or `-`, compared exactly, case included.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SecretName(String);

/// Why a text is no secret name, as the config line, a settings field and
/// the command line say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameProblem {
    Empty,
    TooLong,
    /// A character other than a letter, a digit, `.`, `_` or `-`.
    Character,
}

impl fmt::Display for NameProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("a secret's name is not empty"),
            Self::TooLong => write!(f, "a secret's name is at most {MAX_SECRET_NAME} characters"),
            Self::Character => f.write_str("a secret's name may only hold letters, digits, `.`, `_` and `-`"),
        }
    }
}

impl SecretName {
    /// The name `text` is, or why it isn't one.
    pub fn parse(text: &str) -> Result<Self, NameProblem> {
        if text.is_empty() {
            return Err(NameProblem::Empty);
        }
        if text.chars().count() > MAX_SECRET_NAME {
            return Err(NameProblem::TooLong);
        }
        if !text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')) {
            return Err(NameProblem::Character);
        }
        Ok(Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SecretName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An environment variable's name: not empty, and holding no `=` or NUL,
/// which no environment can carry.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EnvVar(String);

/// Why a text is no variable name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarProblem {
    Empty,
    /// It holds `=` or a NUL.
    Character,
}

impl fmt::Display for VarProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("a variable's name is not empty"),
            Self::Character => f.write_str("a variable's name holds no `=` or NUL"),
        }
    }
}

impl EnvVar {
    /// The name `text` is, or why it isn't one.
    pub fn parse(text: &str) -> Result<Self, VarProblem> {
        if text.is_empty() {
            return Err(VarProblem::Empty);
        }
        if text.contains(['=', '\0']) {
            return Err(VarProblem::Character);
        }
        Ok(Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EnvVar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One scope's mappings, variable to secret: the global `[secrets]`, a
/// remote's or a profile's `secrets`. Built only from valid names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SecretMap(BTreeMap<EnvVar, SecretName>);

/// Why a scope's table as written isn't mappings: the first entry that
/// isn't one, by its variable as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapProblem {
    Var { var: String, problem: VarProblem },
    /// The value is a table, a number or another type, not a secret's
    /// name; `kind` says which, as TOML names it.
    NotAName { var: String, kind: &'static str },
    Name { var: String, problem: NameProblem },
}

impl fmt::Display for MapProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Var { var, problem } => write!(f, "{var:?}: {problem}"),
            Self::NotAName { var, kind } => {
                write!(f, "`{var}` maps to a {kind}, not a secret's name: the config holds names only")
            }
            Self::Name { var, problem } => write!(f, "`{var}`: {problem}"),
        }
    }
}

/// A mapping's value as the file wrote it, before it is checked: a string,
/// or the kind of value it is instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    Text(String),
    Other(&'static str),
}

impl SecretMap {
    /// The mappings `written` holds, or the first entry (in the table's
    /// sorted order) that isn't one.
    pub fn parse(written: &BTreeMap<String, Written>) -> Result<Self, MapProblem> {
        let mut map = BTreeMap::new();
        for (var, value) in written {
            let parsed = EnvVar::parse(var).map_err(|problem| MapProblem::Var { var: var.clone(), problem })?;
            let name = match value {
                Written::Text(text) => {
                    SecretName::parse(text).map_err(|problem| MapProblem::Name { var: var.clone(), problem })?
                }
                Written::Other(kind) => return Err(MapProblem::NotAName { var: var.clone(), kind }),
            };
            map.insert(parsed, name);
        }
        Ok(Self(map))
    }

    /// The mappings of `pairs`, which are valid already.
    pub fn of(pairs: impl IntoIterator<Item = (EnvVar, SecretName)>) -> Self {
        Self(pairs.into_iter().collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&EnvVar, &SecretName)> {
        self.0.iter()
    }

    pub fn get(&self, var: &str) -> Option<&SecretName> {
        self.0.iter().find(|(name, _)| name.as_str() == var).map(|(_, secret)| secret)
    }

    /// The mappings as the config file writes them: variable to name.
    pub fn to_strings(&self) -> BTreeMap<String, String> {
        self.0.iter().map(|(var, name)| (var.as_str().to_string(), name.as_str().to_string())).collect()
    }
}

/// A secret's value: kept in memory that is wiped when it is dropped, and
/// printed by `Debug` as `SecretValue(..)`. It has no `Display`, and leaves
/// this type only where a start's environment is built
/// ([`SecretValue::expose`]).
#[derive(Clone, PartialEq, Eq)]
pub struct SecretValue(Zeroizing<String>);

impl SecretValue {
    pub fn new(text: String) -> Self {
        Self(Zeroizing::new(text))
    }

    /// The value itself, for the start's environment or the store's write,
    /// and nothing else.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretValue(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_name_takes_letters_digits_dots_underscores_and_dashes() {
        for good in ["openai", "OpenAI", "gh.token_2-x", "a", &"x".repeat(64)] {
            assert_eq!(SecretName::parse(good).map(|n| n.as_str().to_string()), Ok(good.to_string()));
        }
        assert_eq!(SecretName::parse(""), Err(NameProblem::Empty));
        assert_eq!(SecretName::parse(&"x".repeat(65)), Err(NameProblem::TooLong));
        for bad in ["my key", "a/b", "é", "a=b", "tab\t", "a:b"] {
            assert_eq!(SecretName::parse(bad), Err(NameProblem::Character), "{bad:?}");
        }
    }

    #[test]
    fn secret_names_compare_case_included() {
        assert_ne!(SecretName::parse("OpenAI").unwrap(), SecretName::parse("openai").unwrap());
    }

    #[test]
    fn the_name_problem_says_which_characters_a_name_may_hold() {
        assert_eq!(
            NameProblem::Character.to_string(),
            "a secret's name may only hold letters, digits, `.`, `_` and `-`"
        );
    }

    #[test]
    fn a_variable_is_not_empty_and_holds_no_equals_or_nul() {
        for good in ["OPENAI_API_KEY", "path", "a b", "ü"] {
            assert!(EnvVar::parse(good).is_ok(), "{good:?}");
        }
        assert_eq!(EnvVar::parse(""), Err(VarProblem::Empty));
        assert_eq!(EnvVar::parse("A=B"), Err(VarProblem::Character));
        assert_eq!(EnvVar::parse("A\0"), Err(VarProblem::Character));
    }

    fn written(pairs: &[(&str, Written)]) -> BTreeMap<String, Written> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    #[test]
    fn a_table_of_names_is_mappings() {
        let map = SecretMap::parse(&written(&[("GITHUB_TOKEN", Written::Text("github".into()))])).unwrap();
        assert_eq!(map.get("GITHUB_TOKEN").map(SecretName::as_str), Some("github"));
        assert_eq!(map.to_strings(), BTreeMap::from([("GITHUB_TOKEN".to_string(), "github".to_string())]));
    }

    #[test]
    fn a_table_with_a_value_or_a_bad_name_names_its_variable() {
        let table = SecretMap::parse(&written(&[("GITHUB_TOKEN", Written::Other("table"))])).unwrap_err();
        assert_eq!(table, MapProblem::NotAName { var: "GITHUB_TOKEN".into(), kind: "table" });
        assert!(table.to_string().contains("GITHUB_TOKEN"), "{table}");
        let name = SecretMap::parse(&written(&[("X", Written::Text("my key".into()))])).unwrap_err();
        assert_eq!(name, MapProblem::Name { var: "X".into(), problem: NameProblem::Character });
        let var = SecretMap::parse(&written(&[("A=B", Written::Text("ok".into()))])).unwrap_err();
        assert_eq!(var, MapProblem::Var { var: "A=B".into(), problem: VarProblem::Character });
    }

    #[test]
    fn a_secret_value_prints_no_value() {
        let value = SecretValue::new("sk-123".into());
        assert_eq!(format!("{value:?}"), "SecretValue(..)");
        assert!(!format!("{:#?}", Some(value.clone())).contains("sk-123"));
        assert_eq!(value.expose(), "sk-123");
    }
}
