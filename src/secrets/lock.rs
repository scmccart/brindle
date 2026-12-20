//! The one lock of an instance's secrets (OpenSpec changes `env-secrets`,
//! decision 2, and `secrets-unlock-on-request`): its state, the events
//! that move it and the effects each move asks of the shell ([`step`]),
//! and how the store's answers read to it ([`unlock_event`],
//! [`check_event`], [`after_read`]).
//!
//! A prompt follows only an asked unlock ([`LockEvent::UnlockAsked`]):
//! starts read the store without one ([`read_plan`]), and go without their
//! secrets when it is locked. No other event leads to [`Effect::Prompt`],
//! and the tests pin that.
//!
//! Pure and GPUI-free: the `Secrets` entity feeds it events and applies
//! the effects (`fcis R1`). Every state handles every event, with no
//! wildcard arm (`railway R3`).

use std::collections::BTreeMap;

use super::names::{EnvVar, SecretName};
use super::plan::{self, Lookup, Resolved, UnsetReason};
use super::store::StoreError;

/// Why there is no store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unavailable {
    /// Linux: no program owns the Secret Service's name, and none can be
    /// started for it.
    NoSecretService,
    /// Windows: no Hello PIN or biometric, or no key credential support.
    NoWindowsHello,
    /// The store answered with a failure Brindle can't use it past.
    StoreFailed(String),
    /// This platform has no store Brindle uses.
    Unsupported,
}

impl Unavailable {
    /// Whether the reason can pass while Brindle runs (a provider started
    /// after Brindle, Hello set up since, a failure that was passing), so
    /// the store is checked again on demand: by the next start that needs a
    /// secret, the Unlock action, the palette's Unlock Secrets and the
    /// settings' Secrets section.
    pub fn passes(&self) -> bool {
        match self {
            Self::NoSecretService | Self::NoWindowsHello | Self::StoreFailed(_) => true,
            Self::Unsupported => false,
        }
    }
}

/// How an unlock prompt ended without unlocking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnlockFailure {
    Dismissed,
    Failed(String),
}

/// The lock's state. `holds_secrets` is whether the store holds any
/// Brindle secret, as the last check without a prompt found it: while it
/// holds none, nothing warns that secrets are locked and Unlock isn't
/// offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockState {
    /// No unlock yet in this run, since the workstation locked, since a
    /// prompt was dismissed or failed, or since a read found the store
    /// locked. Starts read the store without a prompt, and go without
    /// their secrets while it stays locked.
    Locked { holds_secrets: bool },
    /// The person asked for an unlock, and its prompt shows.
    Unlocking { holds_secrets: bool },
    Unlocked { holds_secrets: bool },
    Unavailable(Unavailable),
    /// The store wasn't there for a reason that can pass, and the person
    /// asked for an unlock: a check without a prompt runs, and a store it
    /// finds holding a Brindle secret is then unlocked.
    Finding(Unavailable),
}

/// What a start's read without a prompt found ([`after_read`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadFound {
    /// The store was open.
    Open,
    /// The store was locked; and whether it holds any Brindle secret.
    Locked { holds_secrets: bool },
    /// There is no store.
    NoStore(Unavailable),
}

/// What happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockEvent {
    /// The person asked for an unlock: the window warning's Unlock, the
    /// palette's Unlock Secrets, the Secrets section's Unlock, or Save of
    /// the first secret in an empty store. The only event that prompts.
    UnlockAsked,
    UnlockSucceeded,
    UnlockFailed(UnlockFailure),
    /// The store isn't there, found when it was checked or when an unlock
    /// tried it.
    NoStore(Unavailable),
    /// A check without a prompt found the store, holding a Brindle secret
    /// or not.
    HoldsSecrets(bool),
    /// The settings' Secrets section opened, or a secret was set or
    /// deleted: check again, without a prompt, for the store and whether
    /// it holds a Brindle secret.
    RecheckAsked,
    /// A start's read without a prompt found this.
    Read(ReadFound),
    WorkstationLocked,
}

/// The window warning secrets put up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowWarning {
    /// Secrets are locked while the store holds a Brindle secret, after a
    /// start went without them (`None`) or an unlock didn't unlock: it
    /// offers Unlock.
    Locked(Option<UnlockFailure>),
    /// There is no store: it names why, and offers Unlock (which checks
    /// again) when the reason can pass.
    Unavailable(Unavailable),
}

impl WindowWarning {
    /// Whether the warning offers an Unlock action.
    #[cfg(test)]
    pub fn offers_unlock(&self) -> bool {
        match self {
            Self::Locked(_) => true,
            Self::Unavailable(why) => why.passes(),
        }
    }
}

/// What the shell does after a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Show the store's unlock prompt. Only an asked unlock yields it.
    Prompt,
    /// Cancel the prompt that shows, closing its dialog where the platform
    /// allows; its outcome no longer counts.
    CancelPrompt,
    /// Check, without a prompt, whether the store is there and whether it
    /// holds any Brindle secret.
    Check,
    Warn(WindowWarning),
    ClearWarning,
}

impl LockState {
    /// The state a run starts in, before its first check.
    pub const START: Self = Self::Locked { holds_secrets: false };

    /// Whether the command palette and the window warning offer Unlock
    /// Secrets: while locked with a Brindle secret in the store and no
    /// prompt showing, or while the store isn't there for a reason that
    /// can pass (it checks again).
    pub fn offers_unlock(&self) -> bool {
        match self {
            Self::Locked { holds_secrets } => *holds_secrets,
            Self::Unavailable(why) => why.passes(),
            Self::Unlocking { .. } | Self::Unlocked { .. } | Self::Finding(_) => false,
        }
    }
}

/// The warning for a store found locked: only while it holds a Brindle
/// secret, which an Unlock would give.
fn locked_warning(holds_secrets: bool, failure: Option<UnlockFailure>) -> Vec<Effect> {
    if holds_secrets { vec![Effect::Warn(WindowWarning::Locked(failure))] } else { vec![Effect::ClearWarning] }
}

/// The state after `event`, and what the shell does about it.
pub fn step(state: LockState, event: LockEvent) -> (LockState, Vec<Effect>) {
    use Effect::{CancelPrompt, Check, ClearWarning, Prompt, Warn};
    use LockState::{Finding, Locked, Unavailable as Missing, Unlocked, Unlocking};
    match (state, event) {
        (Locked { holds_secrets }, LockEvent::UnlockAsked) => (Unlocking { holds_secrets }, vec![Prompt]),
        // No prompt shows: an answer for one is stale (a prompt cancelled
        // by a workstation lock answers late).
        (state @ Locked { .. }, LockEvent::UnlockSucceeded | LockEvent::UnlockFailed(_) | LockEvent::WorkstationLocked) => {
            (state, Vec::new())
        }
        // Found at a check, before any start went without: no warning yet.
        (Locked { .. }, LockEvent::NoStore(why)) => (Missing(why), Vec::new()),
        // Every Brindle secret deleted: nothing to unlock, nothing to warn.
        (Locked { .. }, LockEvent::HoldsSecrets(holds_secrets)) => {
            let effects = if holds_secrets { Vec::new() } else { vec![ClearWarning] };
            (Locked { holds_secrets }, effects)
        }
        (state @ Locked { .. }, LockEvent::RecheckAsked) => (state, vec![Check]),
        (Locked { holds_secrets }, LockEvent::Read(ReadFound::Open)) => (Unlocked { holds_secrets }, vec![ClearWarning]),
        (Locked { .. }, LockEvent::Read(ReadFound::Locked { holds_secrets })) => {
            (Locked { holds_secrets }, locked_warning(holds_secrets, None))
        }
        (Locked { .. }, LockEvent::Read(ReadFound::NoStore(why))) => (Missing(why.clone()), vec![Warn(WindowWarning::Unavailable(why))]),

        // One prompt, however many ask.
        (state @ Unlocking { .. }, LockEvent::UnlockAsked | LockEvent::RecheckAsked | LockEvent::Read(_)) => (state, Vec::new()),
        (Unlocking { holds_secrets }, LockEvent::UnlockSucceeded) => (Unlocked { holds_secrets }, vec![ClearWarning]),
        (Unlocking { holds_secrets }, LockEvent::UnlockFailed(failure)) => {
            (Locked { holds_secrets }, locked_warning(holds_secrets, Some(failure)))
        }
        (Unlocking { .. }, LockEvent::NoStore(why)) => (Missing(why.clone()), vec![Warn(WindowWarning::Unavailable(why))]),
        (Unlocking { .. }, LockEvent::HoldsSecrets(holds_secrets)) => (Unlocking { holds_secrets }, Vec::new()),
        // No prompt survives a workstation lock: it is cancelled, and ends
        // as a dismissed one would.
        (Unlocking { holds_secrets }, LockEvent::WorkstationLocked) => {
            let mut effects = vec![CancelPrompt];
            effects.extend(locked_warning(holds_secrets, Some(UnlockFailure::Dismissed)));
            (Locked { holds_secrets }, effects)
        }

        (state @ Unlocked { .. }, LockEvent::UnlockAsked | LockEvent::UnlockSucceeded | LockEvent::UnlockFailed(_)) => {
            (state, Vec::new())
        }
        (Unlocked { .. }, LockEvent::NoStore(why)) => (Missing(why.clone()), vec![Warn(WindowWarning::Unavailable(why))]),
        (Unlocked { .. }, LockEvent::HoldsSecrets(holds_secrets)) => (Unlocked { holds_secrets }, Vec::new()),
        (state @ Unlocked { .. }, LockEvent::RecheckAsked) => (state, vec![Check]),
        (state @ Unlocked { .. }, LockEvent::Read(ReadFound::Open)) => (state, Vec::new()),
        // The provider locked the store itself, or Windows forgot its key.
        (Unlocked { .. }, LockEvent::Read(ReadFound::Locked { holds_secrets })) => {
            (Locked { holds_secrets }, locked_warning(holds_secrets, None))
        }
        (Unlocked { .. }, LockEvent::Read(ReadFound::NoStore(why))) => {
            (Missing(why.clone()), vec![Warn(WindowWarning::Unavailable(why))])
        }
        // The next start reads without a prompt, and goes without while
        // the store is locked.
        (Unlocked { holds_secrets }, LockEvent::WorkstationLocked) => (Locked { holds_secrets }, Vec::new()),

        // Checked first, without a prompt: the prompt comes only once a
        // store holding a Brindle secret is found.
        (Missing(why), LockEvent::UnlockAsked) if why.passes() => (Finding(why), vec![Check]),
        (Missing(why), LockEvent::RecheckAsked) if why.passes() => (Missing(why), vec![Check]),
        (
            state @ Missing(_),
            LockEvent::UnlockAsked
            | LockEvent::RecheckAsked
            | LockEvent::UnlockSucceeded
            | LockEvent::UnlockFailed(_)
            | LockEvent::WorkstationLocked,
        ) => (state, Vec::new()),
        (Missing(_), LockEvent::NoStore(why)) => (Missing(why), Vec::new()),
        (Missing(_), LockEvent::HoldsSecrets(holds_secrets)) => (Locked { holds_secrets }, vec![ClearWarning]),
        // It answered, so it is there after all; whether it holds a secret
        // comes with it.
        (Missing(_), LockEvent::Read(ReadFound::Open)) => (Unlocked { holds_secrets: false }, vec![ClearWarning]),
        (Missing(_), LockEvent::Read(ReadFound::Locked { holds_secrets })) => {
            (Locked { holds_secrets }, locked_warning(holds_secrets, None))
        }
        (Missing(_), LockEvent::Read(ReadFound::NoStore(why))) => {
            (Missing(why.clone()), vec![Warn(WindowWarning::Unavailable(why))])
        }

        // The check under way answers.
        (state @ Finding(_), LockEvent::UnlockAsked | LockEvent::RecheckAsked | LockEvent::UnlockSucceeded | LockEvent::UnlockFailed(_)) => {
            (state, Vec::new())
        }
        (Finding(_), LockEvent::HoldsSecrets(true)) => (Unlocking { holds_secrets: true }, vec![ClearWarning, Prompt]),
        (Finding(_), LockEvent::HoldsSecrets(false)) => (Locked { holds_secrets: false }, vec![ClearWarning]),
        (Finding(_), LockEvent::NoStore(why) | LockEvent::Read(ReadFound::NoStore(why))) => {
            (Missing(why.clone()), vec![Warn(WindowWarning::Unavailable(why))])
        }
        // Open already: nothing to prompt for.
        (Finding(_), LockEvent::Read(ReadFound::Open)) => (Unlocked { holds_secrets: false }, vec![ClearWarning]),
        // A start's read found it first: the check's answer is still to
        // come, and decides whether to prompt.
        (state @ Finding(_), LockEvent::Read(ReadFound::Locked { .. })) => (state, Vec::new()),
        // The ask ends with the lock; the check's answer then only finds
        // the store.
        (Finding(why), LockEvent::WorkstationLocked) => (Missing(why), Vec::new()),
    }
}

/// What an unlock's outcome is to the lock.
pub fn unlock_event(outcome: Result<(), StoreError>) -> LockEvent {
    match outcome {
        Ok(()) => LockEvent::UnlockSucceeded,
        Err(StoreError::Dismissed) => LockEvent::UnlockFailed(UnlockFailure::Dismissed),
        Err(StoreError::Unavailable(why)) => LockEvent::NoStore(why),
        Err(error @ (StoreError::Locked | StoreError::Undecryptable | StoreError::Failed(_))) => {
            LockEvent::UnlockFailed(UnlockFailure::Failed(error.to_string()))
        }
    }
}

/// `error`, from asking whether the store holds a Brindle secret, as why
/// there is no store to use.
fn unusable(error: StoreError) -> Unavailable {
    match error {
        StoreError::Unavailable(why) => why,
        error @ (StoreError::Dismissed | StoreError::Locked | StoreError::Undecryptable | StoreError::Failed(_)) => {
            Unavailable::StoreFailed(error.to_string())
        }
    }
}

/// What a check without a prompt found of a store that is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// Open already (a keyring unlocked at login, a key still held).
    pub open: bool,
    pub holds_secrets: bool,
}

/// What a check without a prompt is to the lock: whether the store is
/// there (`available`) and, when it is, whether it is open and holds a
/// Brindle secret (`look`). An open store is told first, so a check an
/// Unlock started finds nothing to prompt for.
pub fn check_events(available: Result<(), Unavailable>, look: impl FnOnce() -> Result<Found, StoreError>) -> Vec<LockEvent> {
    match available.map(|()| look()) {
        Err(why) => vec![LockEvent::NoStore(why)],
        Ok(Ok(Found { open, holds_secrets })) => {
            let open = open.then_some(LockEvent::Read(ReadFound::Open));
            open.into_iter().chain([LockEvent::HoldsSecrets(holds_secrets)]).collect()
        }
        Ok(Err(error)) => vec![LockEvent::NoStore(unusable(error))],
    }
}

/// How a start reads its secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadPlan {
    /// From the store, without a prompt.
    Read,
    /// Check first whether a store that wasn't there is now, then read.
    CheckFirst,
    /// Go without them at once: there can be no store.
    Without(Unavailable),
}

/// How a start that needs a secret reads it in `state`. Never with a
/// prompt: locked or not, it reads what can be read without one.
pub fn read_plan(state: &LockState) -> ReadPlan {
    match state {
        LockState::Locked { .. } | LockState::Unlocking { .. } | LockState::Unlocked { .. } => ReadPlan::Read,
        LockState::Unavailable(why) | LockState::Finding(why) if why.passes() => ReadPlan::CheckFirst,
        LockState::Unavailable(why) | LockState::Finding(why) => ReadPlan::Without(why.clone()),
    }
}

/// What a start's read gathered off the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    /// A check first found no store.
    NoStore(Unavailable),
    /// Each secret's lookup without a prompt; `holds`, whether the store
    /// holds any Brindle secret, asked when a check came first or a lookup
    /// found the store locked (`None` otherwise).
    Looked { looked_up: BTreeMap<SecretName, Lookup>, holds: Option<Result<bool, StoreError>>, checked: bool },
}

/// What a start gets from its `read`, and what the read tells the lock. A
/// read that found the store locked while it holds no Brindle secret is a
/// missing secret: no Unlock would give it.
pub fn after_read(wanted: &[(EnvVar, SecretName)], read: Read) -> (Resolved, Vec<LockEvent>) {
    let (looked_up, holds, checked) = match read {
        Read::NoStore(why) => {
            let resolved = plan::without(wanted, &UnsetReason::Unavailable(why.clone()));
            return (resolved, vec![LockEvent::Read(ReadFound::NoStore(why))]);
        }
        Read::Looked { looked_up, holds, checked } => (looked_up, holds, checked),
    };
    let holds = match holds.map(|holds| holds.map_err(unusable)) {
        Some(Err(why)) => {
            let resolved = plan::without(wanted, &UnsetReason::Unavailable(why.clone()));
            return (resolved, vec![LockEvent::Read(ReadFound::NoStore(why))]);
        }
        Some(Ok(holds)) => Some(holds),
        None => None,
    };
    let mut events: Vec<LockEvent> = holds.filter(|_| checked).map(LockEvent::HoldsSecrets).into_iter().collect();
    let no_store = looked_up.values().find_map(|lookup| match lookup {
        Lookup::NoStore(why) => Some(why.clone()),
        Lookup::Found(_) | Lookup::Missing | Lookup::Locked | Lookup::Unreadable(_) => None,
    });
    let open = looked_up.values().any(|lookup| matches!(lookup, Lookup::Found(_) | Lookup::Missing));
    // A lookup found it locked; when it wasn't asked, assume it holds one.
    let holds_secrets = holds.unwrap_or(true);
    let found = if let Some(why) = no_store {
        Some(ReadFound::NoStore(why))
    } else if plan::found_locked(&looked_up) {
        Some(ReadFound::Locked { holds_secrets })
    } else {
        open.then_some(ReadFound::Open)
    };
    events.extend(found.map(LockEvent::Read));
    let looked_up = if holds_secrets { looked_up } else { plan::locked_as_missing(looked_up) };
    (plan::resolve(wanted, &looked_up), events)
}

/// What a call waiting for the unlock (the settings' Save of a first
/// secret) is answered once the lock is `state` after `event`: open
/// (`Ok`), or why not; `None` while no prompt has answered yet.
pub fn waiter_answer(state: &LockState, event: &LockEvent) -> Option<Result<(), StoreError>> {
    match state {
        LockState::Unlocked { .. } => Some(Ok(())),
        LockState::Unlocking { .. } | LockState::Finding(_) => None,
        LockState::Unavailable(why) => Some(Err(StoreError::Unavailable(why.clone()))),
        LockState::Locked { .. } => Some(Err(match event {
            LockEvent::UnlockFailed(UnlockFailure::Dismissed) | LockEvent::WorkstationLocked => StoreError::Dismissed,
            LockEvent::UnlockFailed(UnlockFailure::Failed(why)) => StoreError::Failed(why.clone()),
            LockEvent::UnlockAsked
            | LockEvent::UnlockSucceeded
            | LockEvent::NoStore(_)
            | LockEvent::HoldsSecrets(_)
            | LockEvent::RecheckAsked
            | LockEvent::Read(_) => StoreError::Locked,
        })),
    }
}

/// How the settings' Set, Replace or Delete writes the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteRoute {
    /// The store is open: write it.
    Write,
    /// The store holds no Brindle secret and is locked: the first secret's
    /// Save asks for the unlock, then writes.
    UnlockFirst,
    /// Not while the store is like this, for this reason: no prompt.
    Refuse(StoreError),
}

/// How a settings write goes in `state`. Only the first secret in an
/// empty store asks for the unlock; while it holds one, the section's
/// Unlock does.
pub fn write_route(state: &LockState) -> WriteRoute {
    match state {
        LockState::Unlocked { .. } => WriteRoute::Write,
        LockState::Locked { holds_secrets: false } => WriteRoute::UnlockFirst,
        LockState::Locked { holds_secrets: true } | LockState::Unlocking { .. } => WriteRoute::Refuse(StoreError::Locked),
        LockState::Unavailable(why) | LockState::Finding(why) => WriteRoute::Refuse(StoreError::Unavailable(why.clone())),
    }
}

/// Whether a request from another process (`brindle secret set` or `rm`,
/// handed to this instance) is carried out in `state`: only while
/// unlocked, never with a prompt; else why not.
pub fn carries_out(state: &LockState) -> Result<(), StoreError> {
    match state {
        LockState::Unlocked { .. } => Ok(()),
        LockState::Locked { .. } | LockState::Unlocking { .. } => Err(StoreError::Locked),
        LockState::Unavailable(why) | LockState::Finding(why) => Err(StoreError::Unavailable(why.clone())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::names::SecretValue;

    fn run(mut state: LockState, events: Vec<LockEvent>) -> (LockState, Vec<Effect>) {
        let mut effects = Vec::new();
        for event in events {
            let (next, done) = step(state, event);
            state = next;
            effects.extend(done);
        }
        (state, effects)
    }

    const HELD: LockState = LockState::Locked { holds_secrets: true };
    const EMPTY: LockState = LockState::Locked { holds_secrets: false };

    fn every_state() -> Vec<LockState> {
        let mut states = Vec::new();
        for holds_secrets in [false, true] {
            states.extend([
                LockState::Locked { holds_secrets },
                LockState::Unlocking { holds_secrets },
                LockState::Unlocked { holds_secrets },
            ]);
        }
        for why in [Unavailable::NoSecretService, Unavailable::NoWindowsHello, Unavailable::StoreFailed("x".into()), Unavailable::Unsupported] {
            states.extend([LockState::Unavailable(why.clone()), LockState::Finding(why)]);
        }
        states
    }

    /// Every event but the person's ask.
    fn unasked_events() -> Vec<LockEvent> {
        let mut events = vec![
            LockEvent::UnlockSucceeded,
            LockEvent::UnlockFailed(UnlockFailure::Dismissed),
            LockEvent::UnlockFailed(UnlockFailure::Failed("x".into())),
            LockEvent::NoStore(Unavailable::NoSecretService),
            LockEvent::NoStore(Unavailable::Unsupported),
            LockEvent::RecheckAsked,
            LockEvent::Read(ReadFound::Open),
            LockEvent::Read(ReadFound::NoStore(Unavailable::NoSecretService)),
            LockEvent::WorkstationLocked,
        ];
        for holds in [false, true] {
            events.push(LockEvent::HoldsSecrets(holds));
            events.push(LockEvent::Read(ReadFound::Locked { holds_secrets: holds }));
        }
        events
    }

    /// The user's rule: no event sequence without `UnlockAsked` yields a
    /// prompt, from any state that sequence can start in without one. Every
    /// sequence of up to four unasked events is tried from every state an
    /// unasked run can reach (all but `Unlocking` and `Finding`, which
    /// only an ask enters).
    #[test]
    fn no_event_sequence_without_an_asked_unlock_prompts() {
        let starts: Vec<LockState> = every_state()
            .into_iter()
            .filter(|state| !matches!(state, LockState::Unlocking { .. } | LockState::Finding(_)))
            .collect();
        let events = unasked_events();
        let mut frontier: Vec<LockState> = starts;
        for _ in 0..4 {
            let mut next = Vec::new();
            for state in &frontier {
                for event in &events {
                    let (after, effects) = step(state.clone(), event.clone());
                    assert!(!effects.contains(&Effect::Prompt), "{state:?} + {event:?} prompted");
                    assert!(
                        !matches!(after, LockState::Unlocking { .. } | LockState::Finding(_)),
                        "{state:?} + {event:?} reached {after:?} without an ask"
                    );
                    if !next.contains(&after) {
                        next.push(after);
                    }
                }
            }
            frontier = next;
        }
        // And `Prompt` follows only `UnlockAsked`, or the check an ask
        // started finding a store that holds a secret.
        for state in every_state() {
            for event in unasked_events() {
                let prompted = step(state.clone(), event.clone()).1.contains(&Effect::Prompt);
                let after_ask = matches!(state, LockState::Finding(_)) && event == LockEvent::HoldsSecrets(true);
                assert_eq!(prompted, after_ask, "{state:?} + {event:?}");
            }
        }
    }

    /// With no Brindle secret in the store, a locked read warns of
    /// nothing and Unlock isn't offered.
    #[test]
    fn with_no_secrets_there_is_no_warning_and_no_unlock_offer() {
        assert!(!EMPTY.offers_unlock());
        let (state, effects) = step(EMPTY, LockEvent::Read(ReadFound::Locked { holds_secrets: false }));
        assert_eq!((state.clone(), effects), (EMPTY, vec![Effect::ClearWarning]));
        assert!(!state.offers_unlock());
        // A first secret's prompt dismissed: still no warning.
        let (state, effects) = run(EMPTY, vec![LockEvent::UnlockAsked, LockEvent::UnlockFailed(UnlockFailure::Dismissed)]);
        assert_eq!((state, effects), (EMPTY, vec![Effect::Prompt, Effect::ClearWarning]));
        // Every secret deleted while a warning showed: it goes.
        assert_eq!(step(HELD, LockEvent::HoldsSecrets(false)), (EMPTY, vec![Effect::ClearWarning]));
    }

    /// With secrets held, a start's locked read warns with Unlock, and
    /// the ask prompts once and clears it.
    #[test]
    fn a_locked_read_with_secrets_warns_and_unlock_prompts_once() {
        let (state, effects) = step(LockState::START, LockEvent::Read(ReadFound::Locked { holds_secrets: true }));
        assert_eq!((state.clone(), effects), (HELD, vec![Effect::Warn(WindowWarning::Locked(None))]));
        assert!(state.offers_unlock());
        assert!(WindowWarning::Locked(None).offers_unlock());
        let (state, effects) = run(state, vec![LockEvent::UnlockAsked, LockEvent::UnlockAsked]);
        assert_eq!((state.clone(), effects), (LockState::Unlocking { holds_secrets: true }, vec![Effect::Prompt]));
        assert!(!state.offers_unlock(), "not while the prompt shows");
        assert_eq!(
            step(state, LockEvent::UnlockSucceeded),
            (LockState::Unlocked { holds_secrets: true }, vec![Effect::ClearWarning])
        );
    }

    #[test]
    fn a_dismissed_unlock_warns_with_the_failure_and_stays_locked() {
        let (state, effects) = run(HELD, vec![LockEvent::UnlockAsked, LockEvent::UnlockFailed(UnlockFailure::Dismissed)]);
        assert_eq!(state, HELD);
        assert_eq!(effects, [Effect::Prompt, Effect::Warn(WindowWarning::Locked(Some(UnlockFailure::Dismissed)))]);
        assert!(state.offers_unlock());
        // Later reads go without, with no prompt.
        assert_eq!(read_plan(&state), ReadPlan::Read);
        let (_, effects) = step(state, LockEvent::Read(ReadFound::Locked { holds_secrets: true }));
        assert!(!effects.contains(&Effect::Prompt));
    }

    /// A workstation lock while the prompt shows cancels it, and ends
    /// Locked as if it was dismissed; its late answer changes nothing.
    #[test]
    fn a_workstation_lock_during_unlocking_cancels_the_prompt_and_ends_locked() {
        let (state, effects) = step(LockState::Unlocking { holds_secrets: true }, LockEvent::WorkstationLocked);
        assert_eq!(state, HELD);
        assert_eq!(effects, [Effect::CancelPrompt, Effect::Warn(WindowWarning::Locked(Some(UnlockFailure::Dismissed)))]);
        for late in [LockEvent::UnlockSucceeded, LockEvent::UnlockFailed(UnlockFailure::Dismissed)] {
            assert_eq!(step(HELD, late), (HELD, Vec::new()));
        }
        // A first secret's prompt: cancelled, with no warning.
        let (state, effects) = step(LockState::Unlocking { holds_secrets: false }, LockEvent::WorkstationLocked);
        assert_eq!((state, effects), (EMPTY, vec![Effect::CancelPrompt, Effect::ClearWarning]));
        // Unlocked: locked again, quietly.
        assert_eq!(step(LockState::Unlocked { holds_secrets: true }, LockEvent::WorkstationLocked), (HELD, Vec::new()));
        // Finding: the ask ends.
        let finding = LockState::Finding(Unavailable::NoSecretService);
        assert_eq!(step(finding, LockEvent::WorkstationLocked).0, LockState::Unavailable(Unavailable::NoSecretService));
    }

    /// A read finding the store open (the provider's collection unlocked
    /// at login) unlocks the lock, and one finding it locked again (the
    /// provider locked it itself) locks it, with no prompt either way.
    #[test]
    fn reads_follow_the_store_without_prompting() {
        let (state, effects) = step(HELD, LockEvent::Read(ReadFound::Open));
        assert_eq!((state.clone(), effects), (LockState::Unlocked { holds_secrets: true }, vec![Effect::ClearWarning]));
        let (state, effects) = step(state, LockEvent::Read(ReadFound::Locked { holds_secrets: true }));
        assert_eq!((state, effects), (HELD, vec![Effect::Warn(WindowWarning::Locked(None))]));
        // While the prompt shows, a read changes nothing.
        let unlocking = LockState::Unlocking { holds_secrets: true };
        assert_eq!(step(unlocking.clone(), LockEvent::Read(ReadFound::Open)), (unlocking, Vec::new()));
    }

    /// S1: a store missing for a reason that can pass is checked again on
    /// demand, without a prompt; Unlock prompts only once a check finds a
    /// store holding a Brindle secret.
    #[test]
    fn a_store_missing_for_a_passing_reason_is_checked_before_any_prompt() {
        for why in [Unavailable::NoSecretService, Unavailable::NoWindowsHello, Unavailable::StoreFailed("x".into())] {
            let missing = LockState::Unavailable(why.clone());
            assert!(missing.offers_unlock());
            assert_eq!(read_plan(&missing), ReadPlan::CheckFirst);
            let (finding, effects) = step(missing.clone(), LockEvent::UnlockAsked);
            assert_eq!((finding.clone(), effects), (LockState::Finding(why.clone()), vec![Effect::Check]));
            assert!(!finding.offers_unlock());
            assert_eq!(
                step(finding.clone(), LockEvent::HoldsSecrets(true)),
                (LockState::Unlocking { holds_secrets: true }, vec![Effect::ClearWarning, Effect::Prompt])
            );
            assert_eq!(step(finding.clone(), LockEvent::HoldsSecrets(false)), (EMPTY, vec![Effect::ClearWarning]));
            let (state, effects) = step(finding, LockEvent::NoStore(why.clone()));
            assert_eq!((state, effects), (missing.clone(), vec![Effect::Warn(WindowWarning::Unavailable(why.clone()))]));
            assert_eq!(step(missing.clone(), LockEvent::RecheckAsked), (missing.clone(), vec![Effect::Check]));
            assert_eq!(step(missing, LockEvent::HoldsSecrets(true)), (HELD, vec![Effect::ClearWarning]));
        }
    }

    #[test]
    fn a_platform_with_no_store_never_checks_or_offers_unlock() {
        let unsupported = LockState::Unavailable(Unavailable::Unsupported);
        assert!(!unsupported.offers_unlock());
        assert!(!WindowWarning::Unavailable(Unavailable::Unsupported).offers_unlock());
        assert_eq!(read_plan(&unsupported), ReadPlan::Without(Unavailable::Unsupported));
        assert_eq!(step(unsupported.clone(), LockEvent::UnlockAsked), (unsupported.clone(), Vec::new()));
        assert_eq!(step(unsupported.clone(), LockEvent::RecheckAsked), (unsupported.clone(), Vec::new()));
        let (state, effects) = step(unsupported, LockEvent::Read(ReadFound::NoStore(Unavailable::Unsupported)));
        assert_eq!(effects, [Effect::Warn(WindowWarning::Unavailable(Unavailable::Unsupported))]);
        assert_eq!(state, LockState::Unavailable(Unavailable::Unsupported));
    }

    #[test]
    fn a_missing_store_found_at_the_check_warns_only_once_a_start_goes_without() {
        assert_eq!(step(LockState::START, LockEvent::NoStore(Unavailable::NoSecretService)).1, Vec::new());
        assert_eq!(
            step(HELD, LockEvent::Read(ReadFound::NoStore(Unavailable::NoSecretService))).1,
            [Effect::Warn(WindowWarning::Unavailable(Unavailable::NoSecretService))]
        );
    }

    #[test]
    fn the_section_and_writes_ask_for_a_check() {
        for state in [HELD, LockState::Unlocked { holds_secrets: false }] {
            assert_eq!(step(state.clone(), LockEvent::RecheckAsked), (state, vec![Effect::Check]));
        }
        let unlocking = LockState::Unlocking { holds_secrets: false };
        assert_eq!(step(unlocking.clone(), LockEvent::HoldsSecrets(true)), (LockState::Unlocking { holds_secrets: true }, Vec::new()));
        assert_eq!(step(unlocking.clone(), LockEvent::RecheckAsked), (unlocking, Vec::new()));
    }

    #[test]
    fn the_palette_offers_unlock_only_while_locked_with_secrets_or_missing_for_a_passing_reason() {
        let offered: Vec<LockState> = every_state().into_iter().filter(LockState::offers_unlock).collect();
        assert_eq!(
            offered,
            [
                HELD,
                LockState::Unavailable(Unavailable::NoSecretService),
                LockState::Unavailable(Unavailable::NoWindowsHello),
                LockState::Unavailable(Unavailable::StoreFailed("x".into())),
            ]
        );
    }

    #[test]
    fn an_unlocks_outcome_and_a_check_read_as_their_events() {
        assert_eq!(unlock_event(Ok(())), LockEvent::UnlockSucceeded);
        assert_eq!(unlock_event(Err(StoreError::Dismissed)), LockEvent::UnlockFailed(UnlockFailure::Dismissed));
        assert_eq!(
            unlock_event(Err(StoreError::Unavailable(Unavailable::NoWindowsHello))),
            LockEvent::NoStore(Unavailable::NoWindowsHello)
        );
        assert!(matches!(unlock_event(Err(StoreError::Failed("x".into()))), LockEvent::UnlockFailed(UnlockFailure::Failed(_))));
        let found = |open, holds_secrets| move || Ok(Found { open, holds_secrets });
        assert_eq!(check_events(Ok(()), found(false, true)), [LockEvent::HoldsSecrets(true)]);
        assert_eq!(
            check_events(Ok(()), found(true, false)),
            [LockEvent::Read(ReadFound::Open), LockEvent::HoldsSecrets(false)]
        );
        assert_eq!(
            check_events(Err(Unavailable::NoSecretService), || unreachable!("no store: not asked")),
            [LockEvent::NoStore(Unavailable::NoSecretService)]
        );
        assert_eq!(
            check_events(Ok(()), || Err(StoreError::Unavailable(Unavailable::NoSecretService))),
            [LockEvent::NoStore(Unavailable::NoSecretService)]
        );
        assert!(matches!(
            check_events(Ok(()), || Err(StoreError::Failed("bus".into())))[..],
            [LockEvent::NoStore(Unavailable::StoreFailed(_))]
        ));
    }

    /// A check finding the store open moves the lock to unlocked, with no
    /// prompt: one an Unlock started (with the store missing before) too.
    #[test]
    fn a_check_that_finds_the_store_open_unlocks_without_a_prompt() {
        let open = check_events(Ok(()), || Ok(Found { open: true, holds_secrets: true }));
        for start in [HELD, LockState::Finding(Unavailable::NoSecretService), LockState::Unavailable(Unavailable::NoSecretService)] {
            let (state, effects) = run(start.clone(), open.clone());
            assert_eq!(state, LockState::Unlocked { holds_secrets: true }, "from {start:?}");
            assert!(!effects.contains(&Effect::Prompt), "from {start:?}: {effects:?}");
        }
    }

    fn wanted(pairs: &[(&str, &str)]) -> Vec<(EnvVar, SecretName)> {
        pairs.iter().map(|(var, name)| (EnvVar::parse(var).unwrap(), SecretName::parse(name).unwrap())).collect()
    }

    fn looked(pairs: &[(&str, Lookup)]) -> BTreeMap<SecretName, Lookup> {
        pairs.iter().map(|(name, lookup)| (SecretName::parse(name).unwrap(), lookup.clone())).collect()
    }

    fn reasons(resolved: &Resolved) -> Vec<UnsetReason> {
        resolved.unset.iter().map(|unset| unset.reason.clone()).collect()
    }

    /// A start's read: open, locked with secrets (the start goes without,
    /// saying secrets are locked), locked with none (the secret doesn't
    /// exist), or no store.
    #[test]
    fn a_reads_answer_and_event() {
        let want = wanted(&[("K", "openai")]);
        let found = Lookup::Found(SecretValue::new("sk-1".into()));
        let read = Read::Looked { looked_up: looked(&[("openai", found)]), holds: None, checked: false };
        let (resolved, events) = after_read(&want, read);
        assert_eq!((resolved.env.len(), events), (1, vec![LockEvent::Read(ReadFound::Open)]));

        let locked = |holds| Read::Looked { looked_up: looked(&[("openai", Lookup::Locked)]), holds, checked: false };
        let (resolved, events) = after_read(&want, locked(Some(Ok(true))));
        assert_eq!(reasons(&resolved), [UnsetReason::Locked]);
        assert_eq!(events, [LockEvent::Read(ReadFound::Locked { holds_secrets: true })]);
        let (resolved, events) = after_read(&want, locked(Some(Ok(false))));
        assert_eq!(reasons(&resolved), [UnsetReason::NotInStore], "no secret set: it doesn't exist");
        assert_eq!(events, [LockEvent::Read(ReadFound::Locked { holds_secrets: false })]);
        let (resolved, events) = after_read(&want, locked(Some(Err(StoreError::Unavailable(Unavailable::NoSecretService)))));
        assert_eq!(reasons(&resolved), [UnsetReason::Unavailable(Unavailable::NoSecretService)]);
        assert_eq!(events, [LockEvent::Read(ReadFound::NoStore(Unavailable::NoSecretService))]);

        let (resolved, events) = after_read(&want, Read::NoStore(Unavailable::NoSecretService));
        assert_eq!(reasons(&resolved), [UnsetReason::Unavailable(Unavailable::NoSecretService)]);
        assert_eq!(events, [LockEvent::Read(ReadFound::NoStore(Unavailable::NoSecretService))]);

        // A check came first: it tells what it found, then the read.
        let read = Read::Looked { looked_up: looked(&[("openai", Lookup::Missing)]), holds: Some(Ok(false)), checked: true };
        let (resolved, events) = after_read(&want, read);
        assert_eq!(reasons(&resolved), [UnsetReason::NotInStore]);
        assert_eq!(events, [LockEvent::HoldsSecrets(false), LockEvent::Read(ReadFound::Open)]);

        // Only unreadable answers tell nothing.
        let read = Read::Looked { looked_up: looked(&[("openai", Lookup::Unreadable("x".into()))]), holds: None, checked: false };
        assert_eq!(after_read(&want, read).1, Vec::new());
    }

    #[test]
    fn waiters_are_answered_once_the_prompt_has() {
        let ok = LockState::Unlocked { holds_secrets: false };
        assert_eq!(waiter_answer(&ok, &LockEvent::UnlockSucceeded), Some(Ok(())));
        assert_eq!(waiter_answer(&LockState::Unlocking { holds_secrets: false }, &LockEvent::UnlockAsked), None);
        assert_eq!(waiter_answer(&LockState::Finding(Unavailable::NoSecretService), &LockEvent::UnlockAsked), None);
        assert_eq!(
            waiter_answer(&EMPTY, &LockEvent::UnlockFailed(UnlockFailure::Dismissed)),
            Some(Err(StoreError::Dismissed))
        );
        assert_eq!(waiter_answer(&EMPTY, &LockEvent::WorkstationLocked), Some(Err(StoreError::Dismissed)));
        assert_eq!(
            waiter_answer(&EMPTY, &LockEvent::UnlockFailed(UnlockFailure::Failed("x".into()))),
            Some(Err(StoreError::Failed("x".into())))
        );
        assert_eq!(
            waiter_answer(&LockState::Unavailable(Unavailable::Unsupported), &LockEvent::NoStore(Unavailable::Unsupported)),
            Some(Err(StoreError::Unavailable(Unavailable::Unsupported)))
        );
    }

    /// Settings writes: only the first secret in an empty store asks for
    /// the unlock; with secrets held and locked they are refused, with no
    /// prompt. A request from another process is carried out only while
    /// unlocked.
    #[test]
    fn writes_ask_for_the_unlock_only_for_a_first_secret() {
        assert_eq!(write_route(&LockState::Unlocked { holds_secrets: true }), WriteRoute::Write);
        assert_eq!(write_route(&EMPTY), WriteRoute::UnlockFirst);
        assert_eq!(write_route(&HELD), WriteRoute::Refuse(StoreError::Locked));
        assert_eq!(write_route(&LockState::Unlocking { holds_secrets: false }), WriteRoute::Refuse(StoreError::Locked));
        assert_eq!(
            write_route(&LockState::Unavailable(Unavailable::NoSecretService)),
            WriteRoute::Refuse(StoreError::Unavailable(Unavailable::NoSecretService))
        );
        assert_eq!(carries_out(&LockState::Unlocked { holds_secrets: false }), Ok(()));
        for locked in [EMPTY, HELD, LockState::Unlocking { holds_secrets: true }] {
            assert_eq!(carries_out(&locked), Err(StoreError::Locked));
        }
        assert!(matches!(carries_out(&LockState::Unavailable(Unavailable::Unsupported)), Err(StoreError::Unavailable(_))));
    }
}
