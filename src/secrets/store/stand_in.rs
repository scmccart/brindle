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
//! accepted, holding nothing (`"secrets": {}` is the store that holds no
//! Brindle secret). Each prompt takes the next outcome of `prompts`, and
//! the last one repeats. Writes go to memory, never back to the file. As
//! Windows' store, it lists names while locked; with
//! `"lists_while_locked": false`, as the Linux store, a locked one answers
//! locked instead (review S5). It counts its prompts, so a test can assert
//! none showed.

use std::collections::BTreeMap;
use std::path::PathBuf;

use parking_lot::Mutex;
use serde::Deserialize;

use super::key_slot::KeySlot;
use super::{Cancel, StoreError};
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
    /// The store fails the unlock, as a provider that errs does.
    Fail,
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
    /// Whether it lists its names while locked, as Windows' store does
    /// (the default); `false` is the Linux store, which never searches a
    /// locked collection (review S5) and answers locked.
    pub lists_while_locked: bool,
}

impl Default for Fixture {
    fn default() -> Self {
        Self {
            unavailable: None,
            locked: true,
            prompts: vec![Outcome::Accept],
            secrets: BTreeMap::new(),
            lists_while_locked: true,
        }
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
    /// Open while it holds the unit "key": a workstation lock's forget
    /// wins against a prompt under way, as on Windows ([`KeySlot`]).
    open: KeySlot<()>,
    prompts: Vec<Outcome>,
    secrets: BTreeMap<SecretName, SecretValue>,
    lists_while_locked: bool,
    /// How many prompts showed.
    shown: usize,
    /// How many unlocks a workstation lock cancelled, before their prompt
    /// showed or while it did.
    cancelled: usize,
    /// A test's: the next prompt's answer comes after a workstation lock's
    /// forget ran, as it can on a real store.
    forget_during_prompt: bool,
    /// A test's: a workstation lock's forget leaves the store open, as
    /// gnome-keyring's login collection stays open while the screen is
    /// locked.
    forget_keeps_open: bool,
    /// How many times a start's read asked for a value ([`StandIn::get_quietly`]).
    quiet_reads: usize,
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
            open: if fixture.locked { KeySlot::empty() } else { KeySlot::holding(()) },
            prompts: fixture.prompts,
            secrets,
            lists_while_locked: fixture.lists_while_locked,
            shown: 0,
            cancelled: 0,
            forget_during_prompt: false,
            forget_keeps_open: false,
            quiet_reads: 0,
        }))
    }

    /// How many values were asked for without a prompt: what a test bounds
    /// to show no read loop runs.
    #[cfg(test)]
    pub fn quiet_reads(&self) -> usize {
        self.0.lock().quiet_reads
    }

    /// A workstation lock leaves the store open from now on: the Linux
    /// provider whose collection the screen lock doesn't lock.
    #[cfg(test)]
    pub fn keep_open_through_forget(&self) {
        self.0.lock().forget_keeps_open = true;
    }

    /// The next prompt answers only after a workstation lock's forget ran
    /// while it showed: the race B1 of the change's review names.
    #[cfg(test)]
    pub fn forget_during_next_prompt(&self) {
        self.0.lock().forget_during_prompt = true;
    }

    /// How many unlock prompts showed: what the dump's `--- secret-store`
    /// line says, and what a test asserts.
    pub fn prompts_shown(&self) -> usize {
        self.0.lock().shown
    }

    /// How many prompts a workstation lock cancelled.
    #[cfg(test)]
    pub fn prompts_cancelled(&self) -> usize {
        self.0.lock().cancelled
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
        self.0.lock().open.forget();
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

    /// The prompt: the fixture's next outcome. A `cancel` that fired before
    /// it showed dismisses it unshown (as the Windows and Linux stores
    /// check theirs before each prompting call); one that fired, or a
    /// workstation lock's forget that ran, while it showed dismisses it and
    /// keeps the store locked ([`KeySlot::finish`]).
    pub fn unlock(&self, mut cancel: Cancel) -> Result<(), StoreError> {
        let (ticket, outcome, forget_during) = {
            let mut state = self.0.lock();
            Self::missing(&state).map_err(StoreError::Unavailable)?;
            let Some(ticket) = state.open.begin() else { return Ok(()) };
            if cancel.has_fired() {
                state.cancelled += 1;
                return Err(StoreError::Dismissed);
            }
            state.shown += 1;
            let outcome =
                if state.prompts.len() > 1 { state.prompts.remove(0) } else { state.prompts.first().copied().unwrap_or(Outcome::Accept) };
            (ticket, outcome, std::mem::take(&mut state.forget_during_prompt))
        };
        // The prompt shows with the state's lock released, so a workstation
        // lock's forget can run meanwhile.
        if forget_during {
            self.forget();
        }
        let mut state = self.0.lock();
        match outcome {
            Outcome::Accept => {
                let cancelled = cancel.has_fired();
                let kept = state.open.finish(ticket, (), cancelled);
                if kept.is_err() {
                    state.cancelled += 1;
                }
                kept
            }
            Outcome::Dismiss => Err(StoreError::Dismissed),
            Outcome::Fail => Err(StoreError::Failed("the stand-in failed".into())),
        }
    }

    /// The state an unlocked call needs.
    fn open(&self) -> Result<parking_lot::MutexGuard<'_, State>, StoreError> {
        let state = self.0.lock();
        Self::missing(&state).map_err(StoreError::Unavailable)?;
        if !state.open.is_held() {
            return Err(StoreError::Locked);
        }
        Ok(state)
    }

    /// Names while locked too, as Windows' store gives them; or, as the
    /// Linux store, locked while locked.
    pub fn list(&self) -> Result<Vec<SecretName>, StoreError> {
        let state = self.0.lock();
        Self::missing(&state).map_err(StoreError::Unavailable)?;
        if !state.lists_while_locked && !state.open.is_held() {
            return Err(StoreError::Locked);
        }
        Ok(state.secrets.keys().cloned().collect())
    }

    pub fn is_open(&self) -> Result<bool, StoreError> {
        let state = self.0.lock();
        Self::missing(&state).map_err(StoreError::Unavailable)?;
        Ok(state.open.is_held())
    }

    pub fn get_quietly(&self, name: &SecretName) -> Result<Option<SecretValue>, StoreError> {
        self.0.lock().quiet_reads += 1;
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
    /// its key, and a prompt under way keeps nothing.
    pub fn forget(&self) {
        let mut state = self.0.lock();
        if state.unavailable.is_none() && !state.forget_keeps_open {
            state.open.forget();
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
        assert_eq!(store.list(), Ok(Vec::new()));
        assert_eq!(store.get_quietly(&name("openai")), Err(StoreError::Locked));
        assert_eq!(store.unlock(Cancel::never()), Ok(()));
        assert_eq!(store.prompts_shown(), 1);
        assert_eq!(store.list(), Ok(Vec::new()));
        // Open now: no second prompt.
        assert_eq!(store.unlock(Cancel::never()), Ok(()));
        assert_eq!(store.prompts_shown(), 1);
    }

    /// Names and whether it holds a secret read while locked, with no
    /// prompt; values and writes need it open.
    #[test]
    fn a_locked_store_lists_names_and_refuses_values_and_writes_without_a_prompt() {
        let store = StandIn::new(Fixture::parse(r#"{"secrets": {"openai": "sk-1"}}"#).unwrap());
        assert_eq!(store.list(), Ok(vec![name("openai")]));
        assert_eq!(store.get_quietly(&name("openai")), Err(StoreError::Locked));
        assert_eq!(store.set(&name("x"), &SecretValue::new("v".into())), Err(StoreError::Locked));
        assert_eq!(store.delete(&name("openai")), Err(StoreError::Locked));
        assert_eq!(store.prompts_shown(), 0);
    }

    /// As the Linux store (review S5): a locked one isn't listed, and
    /// answers locked; open, it lists.
    #[test]
    fn a_store_that_doesnt_list_while_locked_answers_locked() {
        let fixture = Fixture::parse(r#"{"lists_while_locked": false, "secrets": {"openai": "sk-1"}}"#).unwrap();
        let store = StandIn::new(fixture);
        assert_eq!(store.list(), Err(StoreError::Locked));
        assert_eq!(store.unlock(Cancel::never()), Ok(()));
        assert_eq!(store.list(), Ok(vec![name("openai")]));
        store.forget();
        assert_eq!(store.list(), Err(StoreError::Locked));
    }

    #[test]
    fn prompts_take_their_outcomes_in_turn_and_the_last_repeats() {
        let fixture = Fixture::parse(r#"{"prompts": ["dismiss", "accept"], "secrets": {"openai": "sk-1"}}"#).unwrap();
        let store = StandIn::new(fixture);
        assert_eq!(store.unlock(Cancel::never()), Err(StoreError::Dismissed));
        assert_eq!(store.unlock(Cancel::never()), Ok(()));
        assert_eq!(store.get_quietly(&name("openai")).unwrap().map(|v| v.expose().to_string()), Some("sk-1".into()));
        store.forget();
        assert_eq!(store.unlock(Cancel::never()), Ok(()));
        assert_eq!(store.prompts_shown(), 3);
    }

    /// An unlock whose cancel fired (or whose canceller went) before its
    /// prompt showed is dismissed without showing one, and the store stays
    /// locked.
    #[test]
    fn a_cancel_before_the_prompt_shows_dismisses_it_unshown() {
        let store = StandIn::new(Fixture::parse(r#"{"prompts": ["accept"]}"#).unwrap());
        let (canceller, cancel) = Cancel::pair();
        canceller.cancel();
        assert_eq!(store.unlock(cancel), Err(StoreError::Dismissed));
        let (canceller, cancel) = Cancel::pair();
        drop(canceller);
        assert_eq!(store.unlock(cancel), Err(StoreError::Dismissed));
        assert_eq!((store.prompts_shown(), store.prompts_cancelled()), (0, 2), "no prompt showed");
        assert_eq!(store.is_open(), Ok(false));
        let (_canceller, cancel) = Cancel::pair();
        assert_eq!(store.unlock(cancel), Ok(()), "not fired: the prompt answers");
        assert_eq!(store.prompts_shown(), 1);
    }

    /// B1 of the change's review: a workstation lock's forget that runs
    /// while an accepted prompt is answering wins, and the store stays
    /// locked.
    #[test]
    fn a_forget_while_the_prompt_shows_keeps_the_store_locked() {
        let store = StandIn::new(Fixture::parse(r#"{"prompts": ["accept"], "secrets": {"openai": "sk-1"}}"#).unwrap());
        store.forget_during_next_prompt();
        let (_canceller, cancel) = Cancel::pair();
        assert_eq!(store.unlock(cancel), Err(StoreError::Dismissed));
        assert_eq!((store.prompts_shown(), store.prompts_cancelled()), (1, 1));
        assert_eq!(store.is_open(), Ok(false));
        assert_eq!(store.get_quietly(&name("openai")), Err(StoreError::Locked));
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
        assert_eq!(store.unlock(Cancel::never()), Err(StoreError::Unavailable(Unavailable::NoSecretService)));
        assert_eq!(store.list(), Err(StoreError::Unavailable(Unavailable::NoSecretService)));
    }

    #[test]
    fn a_fixture_that_isnt_one_is_refused() {
        assert!(Fixture::parse(r#"{"secrets": {"bad name": "x"}}"#).is_err());
        assert!(Fixture::parse(r#"{"color": 1}"#).is_err());
        assert!(Fixture::parse("not json").is_err());
    }
}
