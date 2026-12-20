//! The test stand-in for the secret store (OpenSpec change `env-secrets`,
//! decision 10): `BRINDLE_TEST_SECRET_STORE=<file>` names a JSON fixture,
//! honoured only by builds that honour the `BRINDLE_TEST_*` switches
//! (`process R20`, `ports R10`); unit tests pass a [`Fixture`] instead.
//!
//! ```json
//! {"unavailable": "no-secret-service", "locked": true,
//!  "prompts": ["dismiss", "accept"], "secrets": {"openai": "sk-1"}}
//! ```
//!
//! Every key is optional: a store that is there, locked, whose prompts are
//! accepted, holding nothing. Each prompt takes the next outcome of
//! `prompts`, and the last one repeats. Writes go to memory, never back to
//! the file.

use std::collections::BTreeMap;
use std::path::PathBuf;

use parking_lot::Mutex;
use serde::Deserialize;

use super::StoreError;
use crate::secrets::lock::Unavailable;
use crate::secrets::names::{SecretName, SecretValue};

/// The switch's name, as `--list-fault-switches` prints it.
pub const SWITCH: &str = "BRINDLE_TEST_SECRET_STORE";

/// The fixture file the switch names, when the build `honours` the test
/// switches and the switch is set to something; `None` otherwise, so a
/// release build never reads it.
pub fn fixture_path(honours: bool, switch: Option<&str>) -> Option<PathBuf> {
    switch.filter(|path| honours && !path.is_empty()).map(PathBuf::from)
}

/// What a prompt does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Accept,
    Dismiss,
}

/// Why the fixture's store isn't there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Missing {
    NoSecretService,
    NoWindowsHello,
    Unsupported,
}

/// A fixture, as the file writes it.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fixture {
    pub unavailable: Option<Missing>,
    pub locked: bool,
    pub prompts: Vec<Outcome>,
    pub secrets: BTreeMap<String, String>,
}

impl Default for Fixture {
    fn default() -> Self {
        Self { unavailable: None, locked: true, prompts: vec![Outcome::Accept], secrets: BTreeMap::new() }
    }
}

impl Fixture {
    /// The fixture `text` writes, or why it isn't one.
    pub fn parse(text: &str) -> Result<Self, String> {
        let fixture: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if let Some(bad) = fixture.secrets.keys().find(|name| SecretName::parse(name).is_err()) {
            return Err(format!("{bad:?} is no secret name"));
        }
        Ok(fixture)
    }
}

/// The stand-in's state: the fixture as writes and prompts changed it.
struct State {
    unavailable: Option<Missing>,
    locked: bool,
    prompts: Vec<Outcome>,
    secrets: BTreeMap<SecretName, SecretValue>,
    /// How many prompts showed.
    shown: usize,
}

/// The stand-in store.
pub struct StandIn(Mutex<State>);

impl StandIn {
    pub fn new(fixture: Fixture) -> Self {
        let secrets = fixture
            .secrets
            .into_iter()
            .filter_map(|(name, value)| Some((SecretName::parse(&name).ok()?, SecretValue::new(value))))
            .collect();
        Self(Mutex::new(State {
            unavailable: fixture.unavailable,
            locked: fixture.locked,
            prompts: fixture.prompts,
            secrets,
            shown: 0,
        }))
    }

    /// How many unlock prompts showed.
    #[cfg(test)]
    pub fn prompts_shown(&self) -> usize {
        self.0.lock().shown
    }

    /// The secrets it holds, by name: what a test reads after a write.
    #[cfg(test)]
    pub fn names(&self) -> Vec<String> {
        self.0.lock().secrets.keys().map(|name| name.to_string()).collect()
    }

    /// The value held under `name`: what a test reads after a write.
    #[cfg(test)]
    pub fn value(&self, name: &str) -> Option<String> {
        let name = SecretName::parse(name).ok()?;
        self.0.lock().secrets.get(&name).map(|value| value.expose().to_string())
    }

    /// The store locks itself behind Brindle's back, as a provider's idle
    /// lock or a locker that bypasses logind does.
    #[cfg(test)]
    pub fn relock(&self) {
        self.0.lock().locked = true;
    }

    /// A store that wasn't there is now, as a provider started after
    /// Brindle is.
    #[cfg(test)]
    pub fn appear(&self) {
        self.0.lock().unavailable = None;
    }

    fn missing(state: &State) -> Result<(), Unavailable> {
        match state.unavailable {
            None => Ok(()),
            Some(Missing::NoSecretService) => Err(Unavailable::NoSecretService),
            Some(Missing::NoWindowsHello) => Err(Unavailable::NoWindowsHello),
            Some(Missing::Unsupported) => Err(Unavailable::Unsupported),
        }
    }

    pub fn available(&self) -> Result<(), Unavailable> {
        Self::missing(&self.0.lock())
    }

    pub fn unlock(&self) -> Result<(), StoreError> {
        let mut state = self.0.lock();
        Self::missing(&state).map_err(StoreError::Unavailable)?;
        if !state.locked {
            return Ok(());
        }
        state.shown += 1;
        let outcome = if state.prompts.len() > 1 { state.prompts.remove(0) } else { state.prompts.first().copied().unwrap_or(Outcome::Accept) };
        match outcome {
            Outcome::Accept => {
                state.locked = false;
                Ok(())
            }
            Outcome::Dismiss => Err(StoreError::Dismissed),
        }
    }

    /// The state an unlocked call needs.
    fn open(&self) -> Result<parking_lot::MutexGuard<'_, State>, StoreError> {
        let state = self.0.lock();
        Self::missing(&state).map_err(StoreError::Unavailable)?;
        if state.locked {
            return Err(StoreError::Locked);
        }
        Ok(state)
    }

    pub fn list(&self) -> Result<Vec<SecretName>, StoreError> {
        Ok(self.open()?.secrets.keys().cloned().collect())
    }

    pub fn get(&self, name: &SecretName) -> Result<Option<SecretValue>, StoreError> {
        Ok(self.open()?.secrets.get(name).cloned())
    }

    pub fn set(&self, name: &SecretName, value: &SecretValue) -> Result<(), StoreError> {
        self.open()?.secrets.insert(name.clone(), value.clone());
        Ok(())
    }

    pub fn delete(&self, name: &SecretName) -> Result<(), StoreError> {
        self.open()?.secrets.remove(name);
        Ok(())
    }

    /// The workstation locked: the stand-in locks again, as Windows forgets
    /// its key.
    pub fn forget(&self) {
        let mut state = self.0.lock();
        if state.unavailable.is_none() {
            state.locked = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str) -> SecretName {
        SecretName::parse(text).unwrap()
    }

    #[test]
    fn a_build_that_honours_no_switches_ignores_the_stand_in() {
        assert_eq!(fixture_path(false, Some("/tmp/fixture.json")), None);
        assert_eq!(fixture_path(true, Some("/tmp/fixture.json")), Some(PathBuf::from("/tmp/fixture.json")));
        assert_eq!(fixture_path(true, Some("")), None);
        assert_eq!(fixture_path(true, None), None);
    }

    #[test]
    fn an_empty_fixture_is_a_locked_store_that_accepts_and_holds_nothing() {
        let store = StandIn::new(Fixture::parse("{}").unwrap());
        assert_eq!(store.list(), Err(StoreError::Locked));
        assert_eq!(store.unlock(), Ok(()));
        assert_eq!(store.prompts_shown(), 1);
        assert_eq!(store.list(), Ok(Vec::new()));
        // Open now: no second prompt.
        assert_eq!(store.unlock(), Ok(()));
        assert_eq!(store.prompts_shown(), 1);
    }

    #[test]
    fn prompts_take_their_outcomes_in_turn_and_the_last_repeats() {
        let fixture = Fixture::parse(r#"{"prompts": ["dismiss", "accept"], "secrets": {"openai": "sk-1"}}"#).unwrap();
        let store = StandIn::new(fixture);
        assert_eq!(store.unlock(), Err(StoreError::Dismissed));
        assert_eq!(store.unlock(), Ok(()));
        assert_eq!(store.get(&name("openai")).unwrap().map(|v| v.expose().to_string()), Some("sk-1".into()));
        store.forget();
        assert_eq!(store.unlock(), Ok(()));
        assert_eq!(store.prompts_shown(), 3);
    }

    #[test]
    fn writes_stay_in_memory() {
        let store = StandIn::new(Fixture::parse(r#"{"locked": false}"#).unwrap());
        store.set(&name("github"), &SecretValue::new("ghp".into())).unwrap();
        assert_eq!(store.names(), ["github"]);
        store.delete(&name("github")).unwrap();
        store.delete(&name("github")).unwrap();
        assert!(store.names().is_empty());
    }

    #[test]
    fn a_missing_store_says_why() {
        let store = StandIn::new(Fixture::parse(r#"{"unavailable": "no-secret-service"}"#).unwrap());
        assert_eq!(store.available(), Err(Unavailable::NoSecretService));
        assert_eq!(store.unlock(), Err(StoreError::Unavailable(Unavailable::NoSecretService)));
    }

    #[test]
    fn a_fixture_that_isnt_one_is_refused() {
        assert!(Fixture::parse(r#"{"secrets": {"bad name": "x"}}"#).is_err());
        assert!(Fixture::parse(r#"{"color": 1}"#).is_err());
        assert!(Fixture::parse("not json").is_err());
    }
}
